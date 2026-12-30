//! Themes, colors, and icons.

use super::*;
use crate::app::theme::{Appearance, ColorDefault};
use knot_model::themes::SyntaxStyle;
use knot_protocol::arguments::Entries;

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

/// A [`ThemeDefinition`] as an author gives it.
#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = ThemeArguments::check)]
struct ThemeArguments {
    name: String,
    appearance: Appearance,
    #[argument(default)]
    colors: Entries<String>,
    #[argument(default)]
    syntax: Entries<SyntaxStyle>,
    #[argument(default)]
    chrome: Entries<f32>,
}

impl ThemeArguments {
    fn definition(&self) -> ThemeDefinition {
        let Self {
            name,
            appearance,
            colors,
            syntax,
            chrome,
        } = self.clone();
        ThemeDefinition {
            name,
            appearance,
            colors: colors.0,
            syntax: syntax.0,
            chrome: chrome.0,
        }
    }

    fn check(&self) -> Result<(), DecodeError> {
        self.definition().check()
    }
}

#[host_operation("registerTheme")]
async fn register_theme(
    context: HostContext,
    arguments: ThemeArguments,
) -> Result<u64, ThemeError> {
    let definition = arguments.definition();
    if let Some(capture) = definition.unknown_capture() {
        return Err(ThemeError::UnknownCapture {
            capture: capture.into(),
        });
    }
    let owner = theme_owner(&context);
    Ok(context.foreground(|_, cx| {
        cx.default_global::<ApplicationThemes>()
            .0
            .register(owner, definition)
    })?)
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct ThemeRegistrationArguments {
    registration: u64,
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

/// The name of an icon.
#[derive(Clone, Debug, PartialEq)]
struct IconName(String);

impl ArgumentValue for IconName {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        let name = String::decode(reader)?;
        check_icon_name(&name)?;
        Ok(Self(name))
    }

    fn typescript(types: &mut NamedTypes) -> String {
        String::typescript(types)
    }
}

fn check_icon_name(name: &str) -> Result<(), DecodeError> {
    if knot_model::icons::is_icon_name(name) {
        Ok(())
    } else {
        Err(DecodeError::invalid(
            "must use only letters, digits, and . - _",
        ))
    }
}

/// An icon's definition, written as an [`IconSpec`].
#[derive(Clone, Debug, PartialEq)]
struct IconArgument(IconDefinition);

impl ArgumentValue for IconArgument {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        let spec = <IconSpec as ArgumentValue>::decode(reader)?;
        if spec.lucide_name().is_some_and(|name| !glyph_exists(name)) {
            return Err(DecodeError::invalid("must be a Lucide icon").within("lucide"));
        }
        spec.definition().map(Self)
    }

    fn typescript(types: &mut NamedTypes) -> String {
        <IconSpec as ArgumentValue>::typescript(types)
    }
}

/// A name and the definition it gets.
#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct NamedIcon {
    name: IconName,
    definition: IconArgument,
}

/// A pack's name and the icons it defines.
#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = IconPackArguments::check)]
pub(crate) struct IconPackArguments {
    name: String,
    icons: Entries<IconArgument>,
}

impl IconPackArguments {
    fn check(&self) -> Result<(), DecodeError> {
        check_not_empty("name", &self.name)?;
        self.icons.0.keys().try_for_each(|name| {
            check_icon_name(name).map_err(|error| error.within(name).within("icons"))
        })
    }
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct IconRegistrationArguments {
    registration: u64,
}

#[host_operation("defineIcon")]
async fn define_icon(context: HostContext, arguments: NamedIcon) -> Result<(), IconError> {
    let owner = icon_owner(&context);
    context.foreground(|_, cx| {
        let NamedIcon {
            name: IconName(name),
            definition: IconArgument(definition),
        } = arguments;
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
            &arguments.name.0,
            arguments.definition.0,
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
            arguments
                .icons
                .0
                .into_iter()
                .map(|(name, icon)| (name, icon.0))
                .collect(),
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
#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = IconAssociationArguments::check)]
pub(crate) struct IconAssociationArguments {
    #[argument(default)]
    files: BTreeMap<String, IconName>,
    #[argument(default)]
    extensions: BTreeMap<String, IconName>,
    #[argument(default)]
    folders: BTreeMap<String, IconName>,
}

impl IconAssociationArguments {
    fn check(&self) -> Result<(), DecodeError> {
        for (field, claims) in [
            ("files", &self.files),
            ("extensions", &self.extensions),
            ("folders", &self.folders),
        ] {
            if claims.contains_key("") {
                return Err(DecodeError::invalid("must not have an empty pattern").within(field));
            }
        }
        Ok(())
    }
}

impl From<IconAssociationArguments> for IconAssociation {
    fn from(arguments: IconAssociationArguments) -> Self {
        let claims = |claims: BTreeMap<String, IconName>| {
            claims
                .into_iter()
                .map(|(pattern, icon)| (pattern, icon.0))
                .collect()
        };
        Self {
            files: claims(arguments.files),
            extensions: claims(arguments.extensions),
            folders: claims(arguments.folders),
        }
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
            .associate(owner, arguments.into());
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

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct ThemeName {
    name: String,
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
#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = DefinedColor::check)]
pub(crate) struct DefinedColor {
    key: String,
    description: String,
    defaults: ColorDefaults,
}

/// A color's default for each appearance.
#[derive(Clone, Debug, PartialEq, HostArguments)]
struct ColorDefaults {
    dark: ColorDefault,
    light: ColorDefault,
}

impl DefinedColor {
    fn check(&self) -> Result<(), DecodeError> {
        check_not_empty("key", &self.key)
    }
}

#[host_operation("defineColor")]
async fn define_color(context: HostContext, arguments: DefinedColor) -> Result<(), ThemeError> {
    let owner = theme_owner(&context);
    context.foreground(|_, cx| {
        let DefinedColor {
            key,
            description,
            defaults,
        } = arguments;
        let definition = ColorDefinition {
            key: key.clone(),
            description,
            dark: defaults.dark,
            light: defaults.light,
        };
        cx.default_global::<ApplicationThemes>()
            .0
            .define_color(owner, definition)
            .map_err(|_| ThemeError::DuplicateColor { key })
    })?
}
