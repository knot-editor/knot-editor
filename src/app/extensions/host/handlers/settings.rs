//! Settings.

use super::*;

/// Failures of a settings operation.
#[derive(Debug, HostError)]
pub(crate) enum SettingError {
    #[error(transparent)]
    Access(AccessError),
    #[error(code = "DuplicateSetting", message = "{key} is already defined")]
    Duplicate { key: String },
    #[error(
        code = "SettingTypeMismatch",
        message = "{key} requires a value of type {expected}"
    )]
    TypeMismatch { key: String, expected: String },
    #[error(code = "UndefinedSetting", message = "{key} is not a defined setting")]
    Undefined { key: String },
    #[error(code = "InvalidSettingPath", message = "invalid path glob: {message}")]
    InvalidPath { message: String },
}

impl From<AccessError> for SettingError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

impl SettingError {
    fn from_settings(error: SettingsError, key: &str) -> Self {
        match error {
            SettingsError::DuplicateSetting => Self::Duplicate { key: key.into() },
            SettingsError::UndefinedSetting => Self::Undefined { key: key.into() },
            SettingsError::TypeMismatch { expected } => Self::TypeMismatch {
                key: key.into(),
                expected: expected.name().into(),
            },
            SettingsError::InvalidPath(message) => Self::InvalidPath { message },
        }
    }
}

/// A JSON value from JavaScript; see [`knot_model::settings::restore_integers`].
pub(super) fn setting_value(value: knot_protocol::CommandArgumentValue) -> serde_json::Value {
    knot_model::settings::restore_integers(serde_json::to_value(value).expect("validated JSON"))
}

pub(super) fn settings_scope(
    reader: &mut dyn ArgumentReader,
    index: usize,
) -> Result<SettingsScope, DecodeError> {
    Ok(SettingsScope {
        language: reader.optional_text(index, "scope language must be text")?,
        view: reader.optional_text(index + 1, "scope view must be text")?,
        document: reader.optional_text(index + 2, "scope document must be text")?,
        path: reader.optional_text(index + 3, "scope path must be text")?,
        resource: None,
    })
}

#[derive(Clone, Debug, PartialEq)]
struct SettingDefinitionArguments(SettingDefinition);

impl HostArguments for SettingDefinitionArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self(SettingDefinition {
            key: reader.text(2, "setting key must be text")?,
            value_type: SettingType::parse(&reader.text(3, "setting type must be text")?).ok_or(
                DecodeError::Type(
                    "setting type must be boolean, integer, number, string, strings, integers, or integerOrString",
                ),
            )?,
            default: setting_value(reader.command_arguments(4)?),
            description: reader.text(5, "setting description must be text")?,
        }))
    }
}

#[host_operation("defineSetting")]
async fn define_setting(
    context: HostContext,
    arguments: SettingDefinitionArguments,
) -> Result<(), SettingError> {
    let arguments = arguments.0;
    let request = context.request;
    context.foreground(|host, cx| {
        let key = arguments.key.clone();
        let owner = SettingOwner::Extension {
            extension: request.extension,
            lifecycle: request.lifecycle,
        };
        let value_type = arguments.value_type;
        let dropped = cx
            .default_global::<ApplicationSettings>()
            .0
            .define(owner, arguments)
            .map_err(|error| SettingError::from_settings(error, &key))?;
        for scope in dropped {
            host.report_setting_warning(
                format!(
                    "Setting {key}: dropped the value for {} because it is not of type {}",
                    scope.describe(),
                    value_type.name()
                ),
                cx,
            );
        }
        Ok(())
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SettingWrites {
    values: Vec<(String, serde_json::Value)>,
    scope: SettingsScope,
}

impl HostArguments for SettingWrites {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let serde_json::Value::Object(values) = setting_value(reader.command_arguments(2)?) else {
            return Err(DecodeError::Type("setting values must be an object"));
        };
        Ok(Self {
            values: values.into_iter().collect(),
            scope: settings_scope(reader, 3)?,
        })
    }
}

/// Write every value or none: a mismatching value rejects the whole call.
#[host_operation("setSettings")]
async fn set_settings(context: HostContext, arguments: SettingWrites) -> Result<(), SettingError> {
    context.foreground(|host, cx| {
        let settings = &mut cx.default_global::<ApplicationSettings>().0;
        let keys = settings
            .set_all(arguments.values, &arguments.scope)
            .map_err(|(key, error)| SettingError::from_settings(error, &key))?;
        for key in keys {
            host.setting_changed(&key);
        }
        crate::app::application_observation::changed(cx);
        // Native views read settings while laying out.
        cx.refresh_windows();
        Ok(())
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SettingLookup {
    key: String,
    scope: SettingsScope,
}

impl HostArguments for SettingLookup {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            key: reader.text(2, "setting key must be text")?,
            scope: settings_scope(reader, 3)?,
        })
    }
}

pub(crate) struct SettingValue(Option<serde_json::Value>);

impl HostSuccess for SettingValue {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self.0.unwrap_or(serde_json::Value::Null))
    }
}

#[host_operation("getSetting")]
async fn get_setting(
    context: HostContext,
    arguments: SettingLookup,
) -> Result<SettingValue, AccessError> {
    context.foreground(|_, cx| {
        let mut scope = arguments.scope;
        scope.resource = scope
            .document
            .as_deref()
            .and_then(|document| document.parse().ok())
            .and_then(|document| crate::app::settings::document_resource(document, cx))
            .or_else(|| {
                let url = url::Url::from_file_path(scope.path.as_deref()?).ok()?;
                crate::app::resource::ResourceUri::parse(url.as_str()).ok()
            });
        SettingValue(
            cx.try_global::<ApplicationSettings>()
                .and_then(|settings| settings.0.get(&arguments.key, &scope))
                .cloned(),
        )
    })
}

#[host_operation("resetSetting")]
async fn reset_setting(context: HostContext, arguments: SettingLookup) -> Result<(), AccessError> {
    context.foreground(|host, cx| {
        if cx.has_global::<ApplicationSettings>()
            && cx
                .global_mut::<ApplicationSettings>()
                .0
                .reset(&arguments.key, &arguments.scope)
        {
            host.setting_changed(&arguments.key);
            crate::app::application_observation::changed(cx);
            cx.refresh_windows();
        }
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SettingKey {
    key: String,
}

impl HostArguments for SettingKey {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            key: reader.text(2, "setting key must be text")?,
        })
    }
}

#[host_operation("observeSetting")]
async fn observe_setting(
    context: HostContext,
    arguments: SettingKey,
) -> Result<SettingsSubscriptionId, AccessError> {
    let key = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, _| host.observe_setting(arguments.key, key))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SettingSubscription {
    subscription: SettingsSubscriptionId,
}

impl HostArguments for SettingSubscription {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            subscription: SettingsSubscriptionId::new(reader.integer(2)?),
        })
    }
}

#[host_operation("unobserveSetting")]
async fn unobserve_setting(
    context: HostContext,
    arguments: SettingSubscription,
) -> Result<(), AccessError> {
    let key = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, _| {
        // A subscription the host already released is as good as disposed.
        host.unobserve_setting(arguments.subscription, key);
        Ok(())
    })?
}
