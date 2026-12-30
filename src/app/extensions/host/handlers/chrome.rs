//! Clipboard, status items, menus, notices, and decorations.

use super::*;

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct ClipboardArguments {
    pub(crate) text: String,
}

#[host_operation("writeClipboardText")]
pub(crate) async fn write_clipboard(
    context: HostContext,
    arguments: ClipboardArguments,
) -> Result<(), AccessError> {
    context
        .foreground(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(arguments.text)))
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = ExternalUrlArguments::check)]
pub(crate) struct ExternalUrlArguments {
    url: String,
}

impl ExternalUrlArguments {
    fn check(&self) -> Result<(), DecodeError> {
        let allowed = url::Url::parse(&self.url)
            .is_ok_and(|parsed| matches!(parsed.scheme(), "http" | "https" | "mailto"));
        if allowed {
            Ok(())
        } else {
            Err(DecodeError::invalid("must be an http, https, or mailto URL").within("url"))
        }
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

#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = StatusItemRegistration::check)]
pub(crate) struct StatusItemRegistration {
    id: String,
    options: StatusItem,
}

impl StatusItemRegistration {
    fn check(&self) -> Result<(), DecodeError> {
        check_not_empty("id", &self.id)
    }
}

#[host_operation("registerStatusItem")]
async fn register_status_item(
    context: HostContext,
    arguments: StatusItemRegistration,
) -> Result<u64, StatusItemError> {
    let owner = status_owner(&context);
    Ok(context.foreground(|_, cx| {
        cx.default_global::<ApplicationStatusBar>().0.register(
            owner,
            arguments.id,
            arguments.options,
        )
    })?)
}

/// A new value for a registration, or for one window's replacement of it,
/// where null clears the replacement.
#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = StatusItemUpdate::check)]
pub(crate) struct StatusItemUpdate {
    registration: u64,
    options: Option<StatusItem>,
    window: Option<String>,
}

impl StatusItemUpdate {
    fn check(&self) -> Result<(), DecodeError> {
        if self.options.is_none() && self.window.is_none() {
            return Err(DecodeError::invalid("is required without a window").within("options"));
        }
        Ok(())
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
                arguments.options.as_ref(),
            )
        });
        if unchanged {
            return Ok(());
        }
        if cx.default_global::<ApplicationStatusBar>().0.update(
            owner,
            arguments.registration,
            arguments.window,
            arguments.options,
        ) {
            Ok(())
        } else {
            Err(StatusItemError::RegistrationNotFound)
        }
    })?
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct StatusItemRegistrationId {
    registration: u64,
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
            .unregister(owner, arguments.registration)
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
#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct DecorationChanges {
    source: u64,
    decorations: BTreeMap<String, Option<ResourceDecoration>>,
}

#[host_operation("setDecorations")]
async fn set_decorations(
    context: HostContext,
    arguments: DecorationChanges,
) -> Result<(), DecorationError> {
    let owner = decoration_owner(&context);
    let providers = context.foreground(|_, cx| KnotWindow::filesystems(cx))?;
    let mut changes = Vec::with_capacity(arguments.decorations.len());
    for (uri, decoration) in arguments.decorations {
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

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct DecorationSourceId {
    source: u64,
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
            .clear(owner, arguments.source, &owners)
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
            .remove_source(owner, arguments.source, &owners)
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

#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = MenuItemRegistration::check)]
pub(crate) struct MenuItemRegistration {
    location: MenuLocation,
    item: MenuItem,
}

impl MenuItemRegistration {
    fn check(&self) -> Result<(), DecodeError> {
        self.item
            .check(self.location)
            .map_err(|error| error.within("item"))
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

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct MenuItemRegistrationId {
    registration: u64,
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
            .remove(owner, arguments.registration)
        {
            Ok(())
        } else {
            Err(MenuItemError::RegistrationNotFound)
        }
    })?
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct NoticeArguments {
    message: String,
    title: Option<String>,
    #[argument(default)]
    severity: notifications::Severity,
    auto_dismiss: Option<bool>,
    #[argument(default)]
    actions: Vec<notifications::NoticeAction>,
    target: Option<String>,
    #[argument(default)]
    system: bool,
}

/// Record a notice, which pops up without waiting for the user, and return its
/// ID.
#[host_operation("showNotice")]
pub(crate) async fn show_notice(
    context: HostContext,
    arguments: NoticeArguments,
) -> Result<u64, AccessError> {
    let request = context.request;
    context.foreground(move |host, cx| {
        if let Some(window) = &arguments.target
            && product::find_window(window, cx).is_none()
        {
            return Err(AccessError::InvalidTarget);
        }
        let source = host
            .lifecycle_label(ExtensionKey::new(request.extension, request.lifecycle))
            .unwrap_or_else(|| "Knot".to_owned());
        let spec = notifications::NoticeSpec {
            message: arguments.message,
            title: arguments.title,
            severity: arguments.severity,
            auto_dismiss: arguments.auto_dismiss,
            actions: arguments.actions,
            target: arguments.target,
            source,
            system: arguments
                .system
                .then(notifications::SystemDelivery::default),
        };
        Ok(notifications::raise(spec, cx))
    })?
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct MessageArguments {
    text: String,
    target: Option<String>,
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

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct NoticeIds {
    ids: Vec<Count>,
}

#[host_operation("markNotificationsRead")]
pub(crate) async fn mark_notifications_read(
    context: HostContext,
    arguments: NoticeIds,
) -> Result<(), AccessError> {
    context.foreground(move |_, cx| {
        let ids = arguments.ids.iter().map(|id| id.0).collect::<Vec<_>>();
        notifications::update(cx, |store| store.mark_read(&ids));
    })
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct NoticeId {
    id: Count,
}

#[host_operation("dismissNotification")]
pub(crate) async fn dismiss_notification(
    context: HostContext,
    arguments: NoticeId,
) -> Result<(), AccessError> {
    context.foreground(move |_, cx| {
        notifications::update(cx, |store| store.dismiss(arguments.id.0));
    })
}

#[host_operation("clearNotifications")]
pub(crate) async fn clear_notifications(context: HostContext, (): ()) -> Result<(), AccessError> {
    context.foreground(|_, cx| {
        notifications::update(cx, |store| store.clear());
    })
}
