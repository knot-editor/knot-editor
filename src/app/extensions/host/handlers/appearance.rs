//! Themes, colors, and icons.

use super::*;

/// Failures of a theme operation.
#[derive(Debug, HostError)]
pub(crate) enum ThemeError {
    #[error(transparent)]
    Access(AccessError),
    #[error(
        code = "UnknownCapture",
        message = "{capture} is not a highlight capture name or prefix"
    )]
    UnknownCapture { capture: String },
    #[error(code = "DuplicateColor", message = "{key} is already defined")]
    DuplicateColor { key: String },
    #[error(
        code = "ThemeRegistrationNotFound",
        message = "ThemeRegistrationNotFound"
    )]
    RegistrationNotFound,
}

impl From<AccessError> for ThemeError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

fn theme_owner(context: &HostContext) -> ThemeOwner {
    ThemeOwner {
        extension: context.request.extension,
        lifecycle: context.request.lifecycle,
    }
}

#[derive(Clone, Debug, PartialEq)]
struct ThemeDefinitionArguments(ThemeDefinition);

impl HostArguments for ThemeDefinitionArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let definition: ThemeDefinition =
            serde_json::from_value(setting_value(reader.command_arguments(2)?))
                .map_err(|_| DecodeError::Type("invalid theme definition"))?;
        match definition.invalid_value() {
            Some(message) => Err(DecodeError::Type(message)),
            None => Ok(Self(definition)),
        }
    }
}

#[host_operation("registerTheme")]
async fn register_theme(
    context: HostContext,
    arguments: ThemeDefinitionArguments,
) -> Result<u64, ThemeError> {
    let arguments = arguments.0;
    if let Some(capture) = arguments.unknown_capture() {
        return Err(ThemeError::UnknownCapture {
            capture: capture.into(),
        });
    }
    let owner = theme_owner(&context);
    Ok(context.foreground(|_, cx| {
        cx.default_global::<ApplicationThemes>()
            .0
            .register(owner, arguments)
    })?)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ThemeRegistrationArguments {
    registration: u64,
}

impl HostArguments for ThemeRegistrationArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            registration: reader.integer(2)?,
        })
    }
}

#[host_operation("unregisterTheme")]
async fn unregister_theme(
    context: HostContext,
    arguments: ThemeRegistrationArguments,
) -> Result<(), ThemeError> {
    let owner = theme_owner(&context);
    context.foreground(|_, cx| {
        if cx
            .default_global::<ApplicationThemes>()
            .0
            .unregister(owner, arguments.registration)
        {
            Ok(())
        } else {
            Err(ThemeError::RegistrationNotFound)
        }
    })?
}

/// Failures of an icon operation.
#[derive(Debug, HostError)]
pub(crate) enum IconError {
    #[error(transparent)]
    Access(AccessError),
    #[error(code = "DuplicateIcon", message = "{name} already has a default icon")]
    DuplicateIcon { name: String },
    #[error(
        code = "IconRegistrationNotFound",
        message = "IconRegistrationNotFound"
    )]
    RegistrationNotFound,
}

impl From<AccessError> for IconError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

fn icon_owner(context: &HostContext) -> IconOwner {
    IconOwner {
        extension: context.request.extension,
        lifecycle: context.request.lifecycle,
    }
}

fn icon_name(name: String) -> Result<String, DecodeError> {
    if knot_model::icons::is_icon_name(&name) {
        Ok(name)
    } else {
        Err(DecodeError::Type(
            "icon name must use letters, digits, and . - _",
        ))
    }
}

fn icon_definition(
    value: knot_protocol::CommandArgumentValue,
) -> Result<IconDefinition, DecodeError> {
    let spec: IconSpec = serde_json::from_value(setting_value(value))
        .map_err(|_| DecodeError::Type("invalid icon definition"))?;
    if spec.lucide_name().is_some_and(|name| !glyph_exists(name)) {
        return Err(DecodeError::Type("unknown Lucide icon"));
    }
    spec.definition().map_err(DecodeError::Type)
}

/// A name and the definition it gets.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NamedIcon {
    name: String,
    definition: IconDefinition,
}

impl HostArguments for NamedIcon {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            name: icon_name(reader.text(2, "icon name must be text")?)?,
            definition: icon_definition(reader.command_arguments(3)?)?,
        })
    }
}

/// A pack's name and the icons it defines.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct IconPackArguments {
    name: String,
    icons: BTreeMap<String, IconDefinition>,
}

impl HostArguments for IconPackArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let name = reader.text(2, "icon pack name must be text")?;
        if name.is_empty() {
            return Err(DecodeError::Type("icon pack name must be nonempty"));
        }
        let knot_protocol::CommandArgumentValue::Object(entries) = reader.command_arguments(3)?
        else {
            return Err(DecodeError::Type("icon pack icons must be an object"));
        };
        let icons = entries
            .into_iter()
            .map(|(icon, value)| Ok((icon_name(icon)?, icon_definition(value)?)))
            .collect::<Result<_, DecodeError>>()?;
        Ok(Self { name, icons })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct IconRegistrationArguments {
    registration: u64,
}

impl HostArguments for IconRegistrationArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            registration: reader.integer(2)?,
        })
    }
}

#[host_operation("defineIcon")]
async fn define_icon(context: HostContext, arguments: NamedIcon) -> Result<(), IconError> {
    let owner = icon_owner(&context);
    context.foreground(|_, cx| {
        let NamedIcon { name, definition } = arguments;
        cx.default_global::<ApplicationIcons>()
            .0
            .define(owner, &name, definition)
            .map_err(|_| IconError::DuplicateIcon { name })?;
        refresh_icons(cx);
        Ok(())
    })?
}

#[host_operation("registerIconOverride")]
async fn register_icon_override(
    context: HostContext,
    arguments: NamedIcon,
) -> Result<u64, IconError> {
    let owner = icon_owner(&context);
    Ok(context.foreground(|_, cx| {
        let id = cx.default_global::<ApplicationIcons>().0.register_override(
            owner,
            &arguments.name,
            arguments.definition,
        );
        refresh_icons(cx);
        id
    })?)
}

#[host_operation("unregisterIconOverride")]
async fn unregister_icon_override(
    context: HostContext,
    arguments: IconRegistrationArguments,
) -> Result<(), IconError> {
    let owner = icon_owner(&context);
    context.foreground(|_, cx| {
        if cx
            .default_global::<ApplicationIcons>()
            .0
            .unregister_override(owner, arguments.registration)
        {
            refresh_icons(cx);
            Ok(())
        } else {
            Err(IconError::RegistrationNotFound)
        }
    })?
}

#[host_operation("registerIconPack")]
async fn register_icon_pack(
    context: HostContext,
    arguments: IconPackArguments,
) -> Result<u64, IconError> {
    let owner = icon_owner(&context);
    Ok(context.foreground(|_, cx| {
        let id = cx.default_global::<ApplicationIcons>().0.register_pack(
            owner,
            &arguments.name,
            arguments.icons,
        );
        refresh_icons(cx);
        id
    })?)
}

#[host_operation("unregisterIconPack")]
async fn unregister_icon_pack(
    context: HostContext,
    arguments: IconRegistrationArguments,
) -> Result<(), IconError> {
    let owner = icon_owner(&context);
    context.foreground(|_, cx| {
        if cx
            .default_global::<ApplicationIcons>()
            .0
            .unregister_pack(owner, arguments.registration)
        {
            refresh_icons(cx);
            Ok(())
        } else {
            Err(IconError::RegistrationNotFound)
        }
    })?
}

/// Pattern-to-name maps for files, extensions, and folders.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct IconAssociationArguments(IconAssociation);

impl HostArguments for IconAssociationArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let mut claims = |index| {
            let knot_protocol::CommandArgumentValue::Object(entries) =
                reader.command_arguments(index)?
            else {
                return Err(DecodeError::Type("icon associations must be objects"));
            };
            entries
                .into_iter()
                .map(|(pattern, value)| {
                    let knot_protocol::CommandArgumentValue::String(icon) = value else {
                        return Err(DecodeError::Type("associated icon names must be text"));
                    };
                    if pattern.is_empty() {
                        return Err(DecodeError::Type("association patterns must be nonempty"));
                    }
                    Ok((pattern, icon_name(icon)?))
                })
                .collect::<Result<_, DecodeError>>()
        };
        Ok(Self(IconAssociation {
            files: claims(2)?,
            extensions: claims(3)?,
            folders: claims(4)?,
        }))
    }
}

#[host_operation("registerIconAssociation")]
async fn register_icon_association(
    context: HostContext,
    arguments: IconAssociationArguments,
) -> Result<u64, IconError> {
    let owner = icon_owner(&context);
    Ok(context.foreground(|_, cx| {
        let id = cx
            .default_global::<ApplicationIcons>()
            .0
            .associate(owner, arguments.0);
        refresh_icons(cx);
        id
    })?)
}

#[host_operation("unregisterIconAssociation")]
async fn unregister_icon_association(
    context: HostContext,
    arguments: IconRegistrationArguments,
) -> Result<(), IconError> {
    let owner = icon_owner(&context);
    context.foreground(|_, cx| {
        if cx
            .default_global::<ApplicationIcons>()
            .0
            .unassociate(owner, arguments.registration)
        {
            refresh_icons(cx);
            Ok(())
        } else {
            Err(IconError::RegistrationNotFound)
        }
    })?
}

#[host_operation("listIconPacks")]
async fn list_icon_packs(context: HostContext, _: ()) -> Result<Vec<String>, AccessError> {
    context.foreground(|_, cx| {
        cx.try_global::<ApplicationIcons>()
            .map(|icons| icons.0.pack_names())
            .unwrap_or_default()
    })
}

#[host_operation("listThemes")]
async fn list_themes(context: HostContext, _: ()) -> Result<Vec<ThemeInfo>, AccessError> {
    context.foreground(|_, cx| {
        cx.try_global::<ApplicationThemes>()
            .map(|themes| themes.0.list())
            .unwrap_or_default()
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ThemeName {
    name: String,
}

impl HostArguments for ThemeName {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            name: reader.text(2, "theme name must be text")?,
        })
    }
}

#[host_operation("getTheme")]
async fn get_theme(
    context: HostContext,
    arguments: ThemeName,
) -> Result<Option<ThemeDefinition>, AccessError> {
    context.foreground(|_, cx| {
        cx.try_global::<ApplicationThemes>()
            .and_then(|themes| themes.0.get(&arguments.name).cloned())
    })
}

/// The color a package defines.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DefinedColor(ColorDefinition);

impl HostArguments for DefinedColor {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let key = reader.text(2, "color key must be text")?;
        let description = reader.text(3, "color description must be text")?;
        let mut default = |index| {
            reader
                .text(index, "color default must be text")
                .and_then(|text| {
                    crate::app::themes::color_default(&text).ok_or(DecodeError::Type(
                        "color default must be #rrggbb, #rrggbbaa, or a color key",
                    ))
                })
        };
        let dark = default(4)?;
        let light = default(5)?;
        if key.is_empty() {
            return Err(DecodeError::Type("color key must be nonempty text"));
        }
        Ok(Self(ColorDefinition {
            key,
            description,
            dark,
            light,
        }))
    }
}

#[host_operation("defineColor")]
async fn define_color(context: HostContext, arguments: DefinedColor) -> Result<(), ThemeError> {
    let owner = theme_owner(&context);
    context.foreground(|_, cx| {
        let key = arguments.0.key.clone();
        cx.default_global::<ApplicationThemes>()
            .0
            .define_color(owner, arguments.0)
            .map_err(|_| ThemeError::DuplicateColor { key })
    })?
}
