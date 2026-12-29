//! Clipboard, status items, menus, notices, and decorations.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ClipboardArguments {
    pub(super) text: String,
}

impl HostArguments for ClipboardArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            text: reader.text(2, "clipboard text must be text")?,
        })
    }
}

#[host_operation("writeClipboardText")]
pub(super) async fn write_clipboard(
    context: HostContext,
    arguments: ClipboardArguments,
) -> Result<(), AccessError> {
    context
        .foreground(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(arguments.text)))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ExternalUrlArguments {
    url: String,
}

impl HostArguments for ExternalUrlArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let url = reader.text(2, "url must be text")?;
        let allowed = url::Url::parse(&url)
            .is_ok_and(|parsed| matches!(parsed.scheme(), "http" | "https" | "mailto"));
        if !allowed {
            return Err(DecodeError::Type(
                "url must be an http, https, or mailto URL",
            ));
        }
        Ok(Self { url })
    }
}

/// Open an `http:`, `https:`, or `mailto:` URL in the system browser or mail
/// client.
#[host_operation("openExternal")]
async fn open_external(
    context: HostContext,
    arguments: ExternalUrlArguments,
) -> Result<(), AccessError> {
    context.foreground(|_, cx| crate::app::link_open::open_external(&arguments.url, cx))
}

/// The application clipboard's text, or `None` when it holds none.
#[host_operation("readClipboardText")]
async fn read_clipboard(context: HostContext, _: ()) -> Result<Option<String>, AccessError> {
    context.foreground(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
}

/// Failures of a status item operation.
#[derive(Debug, HostError)]
pub(crate) enum StatusItemError {
    #[error(transparent)]
    Access(AccessError),
    #[error(
        code = "StatusItemRegistrationNotFound",
        message = "StatusItemRegistrationNotFound"
    )]
    RegistrationNotFound,
}

impl From<AccessError> for StatusItemError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

fn status_owner(context: &HostContext) -> StatusOwner {
    StatusOwner {
        extension: context.request.extension,
        lifecycle: context.request.lifecycle,
    }
}

fn status_item(value: knot_protocol::CommandArgumentValue) -> Result<StatusItem, DecodeError> {
    serde_json::from_value(setting_value(value))
        .map_err(|_| DecodeError::Type("invalid status item"))
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StatusItemRegistration {
    id: String,
    item: StatusItem,
}

impl HostArguments for StatusItemRegistration {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            id: reader.text(2, "status item id must be text")?,
            item: status_item(reader.command_arguments(3)?)?,
        })
    }
}

#[host_operation("registerStatusItem")]
async fn register_status_item(
    context: HostContext,
    arguments: StatusItemRegistration,
) -> Result<u64, StatusItemError> {
    let owner = status_owner(&context);
    Ok(context.foreground(|_, cx| {
        cx.default_global::<ApplicationStatusBar>()
            .0
            .register(owner, arguments.id, arguments.item)
    })?)
}

/// A new value for a registration, or for one window's replacement of it,
/// where null clears the replacement.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StatusItemUpdate {
    registration: u64,
    item: Option<StatusItem>,
    window: Option<String>,
}

impl HostArguments for StatusItemUpdate {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let item = match reader.command_arguments(3)? {
            knot_protocol::CommandArgumentValue::Null => None,
            value => Some(status_item(value)?),
        };
        Ok(Self {
            registration: reader.integer(2)?,
            item,
            window: reader.optional_text(4, "window target must be text or null")?,
        })
    }
}

#[host_operation("updateStatusItem")]
async fn update_status_item(
    context: HostContext,
    arguments: StatusItemUpdate,
) -> Result<(), StatusItemError> {
    let owner = status_owner(&context);
    context.foreground(|_, cx| {
        // An equal value changes nothing, so it must not notify the windows
        // that observe the bar and redraw them.
        let unchanged = cx.try_global::<ApplicationStatusBar>().is_some_and(|bar| {
            bar.0.holds(
                owner,
                arguments.registration,
                arguments.window.as_deref(),
                arguments.item.as_ref(),
            )
        });
        if unchanged {
            return Ok(());
        }
        if cx.default_global::<ApplicationStatusBar>().0.update(
            owner,
            arguments.registration,
            arguments.window,
            arguments.item,
        ) {
            Ok(())
        } else {
            Err(StatusItemError::RegistrationNotFound)
        }
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StatusItemRegistrationId(u64);

impl HostArguments for StatusItemRegistrationId {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self(reader.integer(2)?))
    }
}

#[host_operation("unregisterStatusItem")]
async fn unregister_status_item(
    context: HostContext,
    arguments: StatusItemRegistrationId,
) -> Result<(), StatusItemError> {
    let owner = status_owner(&context);
    context.foreground(|_, cx| {
        if cx
            .default_global::<ApplicationStatusBar>()
            .0
            .unregister(owner, arguments.0)
        {
            Ok(())
        } else {
            Err(StatusItemError::RegistrationNotFound)
        }
    })?
}

/// Failures of a resource decoration operation.
#[derive(Debug, HostError)]
pub(crate) enum DecorationError {
    #[error(transparent)]
    Open(OpenError),
    #[error(
        code = "DecorationSourceNotFound",
        message = "DecorationSourceNotFound"
    )]
    SourceNotFound,
}

impl From<AccessError> for DecorationError {
    fn from(error: AccessError) -> Self {
        Self::Open(error.into())
    }
}

impl From<OpenError> for DecorationError {
    fn from(error: OpenError) -> Self {
        Self::Open(error)
    }
}

fn decoration_owner(context: &HostContext) -> DecorationOwner {
    DecorationOwner {
        extension: context.request.extension,
        lifecycle: context.request.lifecycle,
    }
}

#[host_operation("createDecorationSource")]
async fn create_decoration_source(context: HostContext, _: ()) -> Result<u64, DecorationError> {
    let owner = decoration_owner(&context);
    Ok(context.foreground(|_, cx| {
        cx.default_global::<ApplicationResourceDecorations>()
            .0
            .create_source(owner)
    })?)
}

/// The changes one `set` makes to a source: URIs mapped to a decoration, or
/// to null to remove it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DecorationChanges {
    source: u64,
    changes: Vec<(String, Option<Decoration>)>,
}

impl HostArguments for DecorationChanges {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let source = reader.integer(2)?;
        let serde_json::Value::Object(entries) = setting_value(reader.command_arguments(3)?) else {
            return Err(DecodeError::Type("decorations must be an object"));
        };
        let changes = entries
            .into_iter()
            .map(|(uri, value)| {
                let decoration = match value {
                    serde_json::Value::Null => None,
                    value => {
                        let decoration: Decoration = serde_json::from_value(value)
                            .map_err(|_| DecodeError::Type("invalid decoration"))?;
                        if !decoration.is_valid() {
                            return Err(DecodeError::Type("invalid decoration badge"));
                        }
                        Some(decoration)
                    }
                };
                Ok((uri, decoration))
            })
            .collect::<Result<_, DecodeError>>()?;
        Ok(Self { source, changes })
    }
}

#[host_operation("setDecorations")]
async fn set_decorations(
    context: HostContext,
    arguments: DecorationChanges,
) -> Result<(), DecorationError> {
    let owner = decoration_owner(&context);
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let mut changes = Vec::with_capacity(arguments.changes.len());
    for (uri, decoration) in arguments.changes {
        let uri = knot_model::files::normalize(&providers, &uri)
            .await
            .map_err(|error| product::operations::resource_error(error.into()))?;
        changes.push((uri, decoration));
    }
    context.foreground(|_, cx| {
        let owners = crate::app::folder_config::owner_scope(cx);
        match cx.default_global::<ApplicationResourceDecorations>().0.set(
            owner,
            arguments.source,
            changes,
            &owners,
        ) {
            Some(true) => {
                crate::app::resource_decorations::refresh(cx);
                Ok(())
            }
            Some(false) => Ok(()),
            None => Err(DecorationError::SourceNotFound),
        }
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DecorationSourceId(u64);

impl HostArguments for DecorationSourceId {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self(reader.integer(2)?))
    }
}

#[host_operation("clearDecorations")]
async fn clear_decorations(
    context: HostContext,
    arguments: DecorationSourceId,
) -> Result<(), DecorationError> {
    let owner = decoration_owner(&context);
    context.foreground(|_, cx| {
        let owners = crate::app::folder_config::owner_scope(cx);
        match cx
            .default_global::<ApplicationResourceDecorations>()
            .0
            .clear(owner, arguments.0, &owners)
        {
            Some(true) => {
                crate::app::resource_decorations::refresh(cx);
                Ok(())
            }
            Some(false) => Ok(()),
            None => Err(DecorationError::SourceNotFound),
        }
    })?
}

#[host_operation("removeDecorationSource")]
async fn remove_decoration_source(
    context: HostContext,
    arguments: DecorationSourceId,
) -> Result<(), DecorationError> {
    let owner = decoration_owner(&context);
    context.foreground(|_, cx| {
        let owners = crate::app::folder_config::owner_scope(cx);
        if cx
            .default_global::<ApplicationResourceDecorations>()
            .0
            .remove_source(owner, arguments.0, &owners)
        {
            crate::app::resource_decorations::refresh(cx);
            Ok(())
        } else {
            Err(DecorationError::SourceNotFound)
        }
    })?
}

/// Failures of a menu item operation.
#[derive(Debug, HostError)]
pub(crate) enum MenuItemError {
    #[error(transparent)]
    Access(AccessError),
    #[error(
        code = "MenuItemRegistrationNotFound",
        message = "MenuItemRegistrationNotFound"
    )]
    RegistrationNotFound,
}

impl From<AccessError> for MenuItemError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

fn menu_owner(context: &HostContext) -> MenuOwner {
    MenuOwner {
        extension: context.request.extension,
        lifecycle: context.request.lifecycle,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MenuItemRegistration {
    location: MenuLocation,
    item: MenuItem,
}

impl HostArguments for MenuItemRegistration {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let location = MenuLocation::parse(&reader.text(2, "menu location must be text")?)
            .ok_or(DecodeError::Type("unknown menu location"))?;
        let item: MenuItem = serde_json::from_value(setting_value(reader.command_arguments(3)?))
            .map_err(|_| DecodeError::Type("invalid menu item"))?;
        item.validate(location)
            .map_err(|_| DecodeError::Type("invalid menu item"))?;
        Ok(Self { location, item })
    }
}

#[host_operation("addMenuItem")]
async fn add_menu_item(
    context: HostContext,
    arguments: MenuItemRegistration,
) -> Result<u64, MenuItemError> {
    let owner = menu_owner(&context);
    Ok(context.foreground(|_, cx| {
        cx.default_global::<ApplicationMenus>()
            .0
            .add(owner, arguments.location, arguments.item)
            .expect("the arguments were validated when decoded")
    })?)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MenuItemRegistrationId(u64);

impl HostArguments for MenuItemRegistrationId {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self(reader.integer(2)?))
    }
}

#[host_operation("removeMenuItem")]
async fn remove_menu_item(
    context: HostContext,
    arguments: MenuItemRegistrationId,
) -> Result<(), MenuItemError> {
    let owner = menu_owner(&context);
    context.foreground(|_, cx| {
        if cx
            .default_global::<ApplicationMenus>()
            .0
            .remove(owner, arguments.0)
        {
            Ok(())
        } else {
            Err(MenuItemError::RegistrationNotFound)
        }
    })?
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NoticeActionValue {
    title: String,
    command: crate::app::status_bar::StatusCommand,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NoticeValue {
    message: String,
    title: Option<String>,
    severity: String,
    auto_dismiss: Option<bool>,
    actions: Vec<NoticeActionValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NoticeArguments {
    notice: NoticeValue,
    target: Option<String>,
}

impl HostArguments for NoticeArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let notice = serde_json::from_value(setting_value(reader.command_arguments(2)?))
            .map_err(|_| DecodeError::Type("invalid notice"))?;
        Ok(Self {
            notice,
            target: reader.optional_text(3, "window target must be text")?,
        })
    }
}

/// Record a notice, which pops up without waiting for the user, and return its
/// ID.
#[host_operation("showNotice")]
pub(crate) async fn show_notice(
    context: HostContext,
    arguments: NoticeArguments,
) -> Result<u64, AccessError> {
    let request = context.request;
    let NoticeArguments { notice, target } = arguments;
    let severity =
        notifications::Severity::parse(&notice.severity).ok_or(AccessError::InvalidTarget)?;
    context.foreground(move |host, cx| {
        if let Some(window) = &target
            && product::find_window(window, cx).is_none()
        {
            return Err(AccessError::InvalidTarget);
        }
        let source = host
            .lifecycle_label(ExtensionKey::new(request.extension, request.lifecycle))
            .unwrap_or_else(|| "Knot".to_owned());
        let spec = notifications::NoticeSpec {
            message: notice.message,
            title: notice.title,
            severity,
            auto_dismiss: notice.auto_dismiss,
            actions: notice
                .actions
                .into_iter()
                .map(|action| notifications::NoticeAction {
                    title: action.title,
                    command: action.command,
                })
                .collect(),
            target,
            source,
        };
        Ok(notifications::raise(spec, cx))
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MessageArguments {
    text: String,
    target: Option<String>,
}

impl HostArguments for MessageArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            text: reader.text(2, "message must be text")?,
            target: reader.optional_text(3, "window target must be text")?,
        })
    }
}

/// Show a transient message in the target window, or the active one.
#[host_operation("showMessage")]
pub(crate) async fn show_message(
    context: HostContext,
    arguments: MessageArguments,
) -> Result<(), AccessError> {
    let MessageArguments { text, target } = arguments;
    context.foreground(move |_, cx| {
        let window = match &target {
            Some(id) => product::find_window(id, cx),
            None => product::windows_by_activation(cx).into_iter().next(),
        }
        .ok_or(AccessError::InvalidTarget)?;
        window.update(cx, |window, cx| window.show_message(text, cx));
        Ok(())
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NoticeIds(Vec<u64>);

impl HostArguments for NoticeIds {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        serde_json::from_value(setting_value(reader.command_arguments(2)?))
            .map(Self)
            .map_err(|_| DecodeError::Type("notice IDs must be integers"))
    }
}

#[host_operation("markNotificationsRead")]
pub(crate) async fn mark_notifications_read(
    context: HostContext,
    arguments: NoticeIds,
) -> Result<(), AccessError> {
    context.foreground(move |_, cx| {
        notifications::update(cx, |store| store.mark_read(&arguments.0));
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NoticeId(u64);

impl HostArguments for NoticeId {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self(reader.integer(2)?))
    }
}

#[host_operation("dismissNotification")]
pub(crate) async fn dismiss_notification(
    context: HostContext,
    arguments: NoticeId,
) -> Result<(), AccessError> {
    context.foreground(move |_, cx| {
        notifications::update(cx, |store| store.dismiss(arguments.0));
    })
}

#[host_operation("clearNotifications")]
pub(crate) async fn clear_notifications(context: HostContext, (): ()) -> Result<(), AccessError> {
    context.foreground(|_, cx| {
        notifications::update(cx, |store| store.clear());
    })
}
