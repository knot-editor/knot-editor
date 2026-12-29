//! Trees, views, composites, and modals.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TreeArguments {
    pub id: String,
    pub title: String,
    pub content: ViewContentKind,
    pub actions: Vec<TreeAction>,
    pub location: crate::app::workbench::Slot,
    pub order: Option<u64>,
    pub visible: bool,
    /// A container's command that opens a tab in it.
    pub new_tab: Option<String>,
    /// A tree's command that runs when a row is dropped onto another.
    pub drop: Option<String>,
    /// Whether composites host the view instead of a tool window.
    pub embedded: bool,
    /// Whether the view shows in the empty center instead of a tool window.
    pub empty_center: bool,
    /// How much room a tree's rows take.
    pub density: crate::app::tree_view::TreeDensity,
    /// The widths of a tree's columns for its rows' cells.
    pub columns: Vec<f32>,
    /// Whether a tree's row menus end with the `resource` menu items.
    pub resource_menu: bool,
}
impl HostArguments for TreeArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let placement = reader.text(4, "view placement must be text")?;
        let empty_center = placement == "emptyCenter";
        let location = match placement.as_str() {
            "leftTop" | "emptyCenter" => crate::app::workbench::Slot::LeftTop,
            "leftBottom" => crate::app::workbench::Slot::LeftBottom,
            "rightTop" => crate::app::workbench::Slot::RightTop,
            "rightBottom" => crate::app::workbench::Slot::RightBottom,
            "bottomLeft" => crate::app::workbench::Slot::BottomLeft,
            "bottomRight" => crate::app::workbench::Slot::BottomRight,
            _ => return Err(DecodeError::Type("invalid view placement")),
        };
        let content = match reader.text(7, "view content kind must be text")?.as_str() {
            "tree" => ViewContentKind::Tree,
            "layout" => ViewContentKind::Layout,
            "container" => ViewContentKind::Container,
            _ => return Err(DecodeError::Type("invalid view content kind")),
        };
        let actions = serde_json::to_value(reader.command_arguments(8)?)
            .ok()
            .and_then(|value| serde_json::from_value::<Vec<TreeAction>>(value).ok())
            .ok_or(DecodeError::Type("invalid view actions"))?;
        Ok(Self {
            id: reader.text(2, "view id must be text")?,
            title: reader.text(3, "view title must be text")?,
            content,
            actions,
            location,
            order: reader.optional_integer(5)?,
            visible: reader.integer(6)? != 0,
            new_tab: reader.optional_text(9, "view new tab command must be text or null")?,
            drop: reader.optional_text(10, "view drop command must be text or null")?,
            embedded: reader.integer(11)? != 0,
            empty_center,
            density: match reader.text(12, "tree density must be text")?.as_str() {
                "standard" => crate::app::tree_view::TreeDensity::Standard,
                "comfortable" => crate::app::tree_view::TreeDensity::Comfortable,
                _ => return Err(DecodeError::Type("invalid tree density")),
            },
            resource_menu: reader.integer(13)? != 0,
            columns: serde_json::to_value(reader.command_arguments(14)?)
                .ok()
                .and_then(|value| serde_json::from_value(value).ok())
                .ok_or(DecodeError::Type("invalid tree columns"))?,
        })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TreeRegistrationArguments {
    pub registration: TreeProviderRegistrationId,
}
impl HostArguments for TreeRegistrationArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            registration: TreeProviderRegistrationId::new(reader.integer(2)?),
        })
    }
    fn provider_mutation(&self) -> Option<ProviderIdentity> {
        Some(ProviderIdentity::Tree(self.registration))
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TreeInvalidationArguments {
    pub registration: TreeProviderRegistrationId,
    pub parent_id: Option<String>,
    pub window: Option<String>,
    /// The layout member whose tree is meant.
    pub key: Option<String>,
}
impl HostArguments for TreeInvalidationArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            registration: TreeProviderRegistrationId::new(reader.integer(2)?),
            parent_id: reader.optional_text(3, "UnsupportedOperation")?,
            window: reader.optional_text(4, "window target must be text")?,
            key: reader.optional_text(5, "member key must be text")?,
        })
    }
    fn provider_mutation(&self) -> Option<ProviderIdentity> {
        Some(ProviderIdentity::Tree(self.registration))
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TreeRevealArguments {
    pub registration: TreeProviderRegistrationId,
    pub id_path: Vec<String>,
    pub window: Option<String>,
    /// The layout member whose tree is meant.
    pub key: Option<String>,
}
impl HostArguments for TreeRevealArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            registration: TreeProviderRegistrationId::new(reader.integer(2)?),
            id_path: reader.text_list(3)?,
            window: reader.optional_text(4, "window target must be text")?,
            key: reader.optional_text(5, "member key must be text")?,
        })
    }
    fn provider_mutation(&self) -> Option<ProviderIdentity> {
        Some(ProviderIdentity::Tree(self.registration))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ViewBadgeArguments {
    pub registration: TreeProviderRegistrationId,
    pub badge: Option<crate::app::workbench::ToolBadge>,
}
impl HostArguments for ViewBadgeArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        use crate::app::workbench::ToolBadge;
        let badge = match reader
            .optional_text(3, "view badge must be text or null")?
            .as_deref()
        {
            None => None,
            Some("info") => Some(ToolBadge::Info),
            Some("warning") => Some(ToolBadge::Warning),
            Some("error") => Some(ToolBadge::Error),
            Some(_) => return Err(DecodeError::Type("invalid view badge")),
        };
        Ok(Self {
            registration: TreeProviderRegistrationId::new(reader.integer(2)?),
            badge,
        })
    }
    fn provider_mutation(&self) -> Option<ProviderIdentity> {
        Some(ProviderIdentity::Tree(self.registration))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ViewActionsArguments {
    pub registration: TreeProviderRegistrationId,
    pub actions: Vec<TreeAction>,
}
impl HostArguments for ViewActionsArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let actions = serde_json::to_value(reader.command_arguments(3)?)
            .ok()
            .and_then(|value| serde_json::from_value::<Vec<TreeAction>>(value).ok())
            .ok_or(DecodeError::Type("invalid view actions"))?;
        Ok(Self {
            registration: TreeProviderRegistrationId::new(reader.integer(2)?),
            actions,
        })
    }
    fn provider_mutation(&self) -> Option<ProviderIdentity> {
        Some(ProviderIdentity::Tree(self.registration))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ViewOperationArguments {
    pub registration: TreeProviderRegistrationId,
    pub window: Option<String>,
}
impl HostArguments for ViewOperationArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            registration: TreeProviderRegistrationId::new(reader.integer(2)?),
            window: reader.optional_text(3, "window target must be text")?,
        })
    }
    fn provider_mutation(&self) -> Option<ProviderIdentity> {
        Some(ProviderIdentity::Tree(self.registration))
    }
}

/// Failures of an inline edit of a tree row.
#[derive(Debug, HostError)]
pub(crate) enum TreeEditError {
    #[error(transparent)]
    Semantic(SemanticError),
    #[error(transparent)]
    Transient(TransientError),
    #[error(code = "TreeItemNotFound", message = "TreeItemNotFound")]
    ItemNotFound,
}

impl From<SemanticError> for TreeEditError {
    fn from(error: SemanticError) -> Self {
        Self::Semantic(error)
    }
}

impl From<TransientError> for TreeEditError {
    fn from(error: TransientError) -> Self {
        Self::Transient(error)
    }
}

impl From<AccessError> for TreeEditError {
    fn from(error: AccessError) -> Self {
        Self::Semantic(error.into())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TreeEditArguments {
    pub registration: TreeProviderRegistrationId,
    /// Whether the edit makes a new row rather than renaming one.
    pub new_row: bool,
    /// The row to rename, or the parent of the new row.
    pub id: String,
    pub value: String,
    /// UTF-16 code unit range of `value` to select; all when omitted.
    pub selection: Option<[usize; 2]>,
    pub icon: Option<knot_protocol::IconRef>,
    /// The callback session that validates each value, if any.
    pub session: Option<u64>,
    pub window: Option<String>,
}

impl HostArguments for TreeEditArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let selection = serde_json::to_value(reader.command_arguments(6)?)
            .ok()
            .and_then(|value| serde_json::from_value::<Option<[f64; 2]>>(value).ok())
            .ok_or(DecodeError::Type("edit selection must be two offsets"))?
            .map(|[start, end]| [start as usize, end as usize]);
        let icon = serde_json::to_value(reader.command_arguments(7)?)
            .ok()
            .and_then(|value| serde_json::from_value::<Option<knot_protocol::IconRef>>(value).ok())
            .ok_or(DecodeError::Type("invalid edit icon"))?;
        Ok(Self {
            registration: TreeProviderRegistrationId::new(reader.integer(2)?),
            new_row: reader.integer(3)? != 0,
            id: reader.text(4, "tree item ID must be text")?,
            value: reader
                .optional_text(5, "edit value must be text or null")?
                .unwrap_or_default(),
            selection,
            icon,
            session: reader.optional_integer(8)?,
            window: reader.optional_text(9, "window target must be text")?,
        })
    }
}

/// Edit a row's label or a new row inline, with a callback that validates
/// each value, and settle with the edit's outcome.
#[host_operation("editTreeItem")]
pub(crate) async fn edit_tree_item(
    context: HostContext,
    arguments: TreeEditArguments,
) -> Result<InputResult, TreeEditError> {
    let request = context.request;
    let session = arguments.session;
    let (edit, tree) =
        context.foreground(|host, cx| host.begin_tree_edit(&request, arguments, cx))??;
    let outcome = match session {
        Some(session) => {
            let answered = field_answers(edit.changes, move |context, value, feedback| {
                let Some(tree) = tree.upgrade() else { return };
                let _ = context.foreground(|_, cx| {
                    tree.update(cx, |tree, cx| {
                        tree.set_edit_feedback(Some(value), feedback.message, cx)
                    })
                });
            });
            follow_surface(&context, session, edit.completion, answered, None).await?
        }
        None => edit
            .completion
            .await
            .map_err(|_| TransientError::Cancelled)?,
    };
    match outcome {
        TransientOutcome::Input(value, highlighted) => {
            Ok(InputResult::Accepted { value, highlighted })
        }
        TransientOutcome::Dismissed => Ok(InputResult::Dismissed),
        _ => Err(TransientError::Cancelled.into()),
    }
}

#[host_operation("registerView")]
pub(crate) async fn register_tree_provider(
    context: HostContext,
    arguments: TreeArguments,
) -> Result<TreeProviderRegistrationId, SemanticError> {
    let request = context.request;
    context.foreground(|host, cx| host.register_view(&request, arguments, cx))?
}

/// What `updateView` replaces in a layout view.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UpdateViewArguments {
    pub registration: TreeProviderRegistrationId,
    pub layout: Option<composites::LayoutWire>,
    pub toolbar: Option<Vec<crate::app::view_layout::ToolbarButton>>,
    pub window: Option<String>,
}
impl HostArguments for UpdateViewArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            registration: TreeProviderRegistrationId::new(reader.integer(2)?),
            layout: reader
                .optional_text(3, "view layout must be text or null")?
                .map(|json| decode_composite_layout(&json, Surface::Tab))
                .transpose()?,
            toolbar: reader
                .optional_text(4, "view toolbar must be text or null")?
                .map(|json| {
                    serde_json::from_str(&json)
                        .map_err(|_| DecodeError::Type("view toolbar is invalid"))
                })
                .transpose()?,
            window: reader.optional_text(5, "window target must be text")?,
        })
    }
    fn provider_mutation(&self) -> Option<ProviderIdentity> {
        Some(ProviderIdentity::Tree(self.registration))
    }
}

#[derive(Debug, HostError)]
pub(crate) enum LayoutViewError {
    #[error(transparent)]
    Semantic(SemanticError),
    #[error(transparent)]
    Open(OpenError),
}
impl From<AccessError> for LayoutViewError {
    fn from(error: AccessError) -> Self {
        Self::Semantic(error.into())
    }
}
impl From<SemanticError> for LayoutViewError {
    fn from(error: SemanticError) -> Self {
        Self::Semantic(error)
    }
}
impl From<OpenError> for LayoutViewError {
    fn from(error: OpenError) -> Self {
        Self::Open(error)
    }
}

/// Replace the layout and toolbar of a layout view in every window, or in one.
#[host_operation("updateView")]
pub(crate) async fn update_view(
    context: HostContext,
    arguments: UpdateViewArguments,
) -> Result<(), LayoutViewError> {
    let request = context.request;
    context.foreground(|host, cx| host.update_layout_view(&request, arguments, cx))?
}

#[host_operation("invalidateView")]
pub(crate) async fn invalidate_tree_provider(
    context: HostContext,
    arguments: TreeInvalidationArguments,
) -> Result<(), SemanticError> {
    let request = context.request;
    context.foreground(|host, cx| {
        host.semantics
            .invalidate_tree_provider(&request, arguments, cx)
    })?
}

#[host_operation("revealViewItem")]
pub(crate) async fn reveal_tree_item(
    context: HostContext,
    arguments: TreeRevealArguments,
) -> Result<(), SemanticError> {
    let request = context.request;
    context.foreground(|host, cx| host.semantics.reveal_tree_item(&request, arguments, cx))?
}

#[host_operation("unregisterView")]
pub(crate) async fn unregister_tree_provider(
    context: HostContext,
    arguments: TreeRegistrationArguments,
) -> Result<(), SemanticError> {
    let request = context.request;
    context.foreground(|host, cx| host.unregister_view(&request, arguments, cx))?
}

#[host_operation("setViewBadge")]
pub(crate) async fn set_view_badge(
    context: HostContext,
    arguments: ViewBadgeArguments,
) -> Result<(), SemanticError> {
    let request = context.request;
    context.foreground(|host, cx| host.set_view_badge(&request, arguments, cx))?
}

/// Start notifications for changes of a tree's selection.
#[host_operation("watchTreeSelection")]
pub(crate) async fn watch_tree_selection(
    context: HostContext,
    arguments: TreeRegistrationArguments,
) -> Result<(), SemanticError> {
    let request = context.request;
    context.foreground(|host, _| {
        host.semantics
            .watch_tree_selection(&request, arguments.registration)
    })?
}

/// The selection changes a notification carries.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct AcknowledgedTreeSelection(
    pub Vec<crate::app::extensions::semantics::TreeSelection>,
);
impl HostSuccess for AcknowledgedTreeSelection {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// A selection notification's listener turn began: takes the latest change of
/// each instance.
#[host_operation("acknowledgeTreeSelection")]
pub(crate) async fn acknowledge_tree_selection(
    context: HostContext,
    arguments: TreeRegistrationArguments,
) -> Result<AcknowledgedTreeSelection, AccessError> {
    let request = context.request;
    context.foreground(|host, _| {
        AcknowledgedTreeSelection(
            host.semantics
                .acknowledge_tree_selection(&request, arguments.registration),
        )
    })
}

/// Start notifications for a tool window being shown and hidden, beginning
/// with one for the windows that show it now.
#[host_operation("watchViewShown")]
pub(crate) async fn watch_view_shown(
    context: HostContext,
    arguments: TreeRegistrationArguments,
) -> Result<(), SemanticError> {
    let request = context.request;
    context.foreground(|host, _| {
        if host
            .semantics
            .watch_view_shown(&request, arguments.registration)?
        {
            let owner = ExtensionKey::new(request.extension, request.lifecycle);
            host.notify_view_shown(owner, arguments.registration);
        }
        Ok(())
    })?
}

/// Whether each open window shows a tool window.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct AcknowledgedViewShown(pub Vec<crate::app::extensions::semantics::ViewShown>);
impl HostSuccess for AcknowledgedViewShown {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// A shown notification's listener turn began: takes the state of every
/// window.
#[host_operation("acknowledgeViewShown")]
pub(crate) async fn acknowledge_view_shown(
    context: HostContext,
    arguments: TreeRegistrationArguments,
) -> Result<AcknowledgedViewShown, AccessError> {
    let request = context.request;
    context.foreground(|host, cx| {
        AcknowledgedViewShown(host.semantics.acknowledge_view_shown(
            &request,
            arguments.registration,
            cx,
        ))
    })
}

#[host_operation("setViewActions")]
pub(crate) async fn set_view_actions(
    context: HostContext,
    arguments: ViewActionsArguments,
) -> Result<(), SemanticError> {
    let request = context.request;
    context.foreground(|host, cx| {
        host.semantics
            .set_view_actions(&request, arguments.registration, arguments.actions, cx)
    })?
}

#[host_operation("showView")]
pub(crate) async fn show_view(
    context: HostContext,
    arguments: ViewOperationArguments,
) -> Result<(), SemanticError> {
    let request = context.request;
    context.foreground(|host, cx| {
        host.present_view(
            &request,
            arguments.registration,
            arguments.window.as_deref(),
            ViewPresentation::Show,
            None,
            cx,
        )
    })?
}

#[host_operation("hideView")]
pub(crate) async fn hide_view(
    context: HostContext,
    arguments: ViewOperationArguments,
) -> Result<(), SemanticError> {
    let request = context.request;
    context.foreground(|host, cx| {
        host.present_view(
            &request,
            arguments.registration,
            arguments.window.as_deref(),
            ViewPresentation::Hide,
            None,
            cx,
        )
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FocusViewArguments {
    pub view: ViewOperationArguments,
    /// The key of the layout member to focus, instead of the view's own focus.
    pub member: Option<String>,
}
impl HostArguments for FocusViewArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            view: ViewOperationArguments::decode(reader)?,
            member: reader.optional_text(4, "layout member key must be text")?,
        })
    }
    fn provider_mutation(&self) -> Option<ProviderIdentity> {
        self.view.provider_mutation()
    }
}

#[host_operation("focusView")]
pub(crate) async fn focus_view(
    context: HostContext,
    arguments: FocusViewArguments,
) -> Result<(), SemanticError> {
    let request = context.request;
    context.foreground(|host, cx| {
        host.present_view(
            &request,
            arguments.view.registration,
            arguments.view.window.as_deref(),
            ViewPresentation::Focus,
            arguments.member.as_deref(),
            cx,
        )
    })?
}

#[host_operation("toggleView")]
pub(crate) async fn toggle_view(
    context: HostContext,
    arguments: ViewOperationArguments,
) -> Result<(), SemanticError> {
    let request = context.request;
    context.foreground(|host, cx| {
        host.present_view(
            &request,
            arguments.registration,
            arguments.window.as_deref(),
            ViewPresentation::Toggle,
            None,
            cx,
        )
    })?
}

/// Failures of a package's modal operations.
#[derive(Debug, HostError)]
pub(crate) enum ModalError {
    #[error(transparent)]
    Open(OpenError),
    /// The window shows a modal already.
    #[error(code = "OperationInProgress", message = "OperationInProgress")]
    OperationInProgress,
}

impl From<OpenError> for ModalError {
    fn from(error: OpenError) -> Self {
        Self::Open(error)
    }
}

impl From<AccessError> for ModalError {
    fn from(error: AccessError) -> Self {
        Self::Open(error.into())
    }
}

impl From<product::operations::ModalFailure> for ModalError {
    fn from(failure: product::operations::ModalFailure) -> Self {
        match failure {
            product::operations::ModalFailure::InProgress => Self::OperationInProgress,
            product::operations::ModalFailure::Target => AccessError::InvalidTarget.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OpenModalArguments {
    window: knot_protocol::WindowTarget,
    options: modals::ModalOptions,
    layout: composites::LayoutWire,
}
impl HostArguments for OpenModalArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            window: knot_protocol::WindowTarget {
                window: reader.text(2, "window target must be text")?,
            },
            options: serde_json::from_str(&reader.text(3, "modal options must be text")?)
                .map_err(|_| DecodeError::Type("modal options are invalid"))?,
            layout: decode_composite_layout(
                &reader.text(4, "modal layout must be text")?,
                Surface::Modal,
            )?,
        })
    }
}

/// Open the caller's modal in a window; returns its handle.
#[host_operation("openModal")]
pub(crate) async fn open_modal(
    context: HostContext,
    arguments: OpenModalArguments,
) -> Result<u64, ModalError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| {
        host.open_modal(
            owner,
            &arguments.window,
            arguments.options,
            arguments.layout,
            cx,
        )
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UpdateModalArguments {
    modal: u64,
    changes: modals::ModalChanges,
    layout: Option<composites::LayoutWire>,
}
impl HostArguments for UpdateModalArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            modal: reader.integer(2)?,
            changes: serde_json::from_str(&reader.text(3, "modal changes must be text")?)
                .map_err(|_| DecodeError::Type("modal changes are invalid"))?,
            layout: reader
                .optional_text(4, "modal layout must be text or null")?
                .map(|layout| decode_composite_layout(&layout, Surface::Modal))
                .transpose()?,
        })
    }
}

/// Replace what the caller's open modal shows.
#[host_operation("updateModal")]
pub(crate) async fn update_modal(
    context: HostContext,
    arguments: UpdateModalArguments,
) -> Result<(), ModalError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| {
        host.update_modal(
            owner,
            arguments.modal,
            arguments.changes,
            arguments.layout,
            cx,
        )
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ModalArguments {
    modal: u64,
}
impl HostArguments for ModalArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            modal: reader.integer(2)?,
        })
    }
}

/// Close the caller's open modal; closing one already closed does nothing.
#[host_operation("closeModal")]
pub(crate) async fn close_modal(
    context: HostContext,
    arguments: ModalArguments,
) -> Result<(), ModalError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(
        |host, cx| match host.close_modal(owner, arguments.modal, cx) {
            Err(ModalError::Open(OpenError::Access(AccessError::InvalidTarget))) => Ok(()),
            other => other,
        },
    )?
}

/// Why Knot closed a modal; none when it did not.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct ModalClosedReason(pub Option<&'static str>);
impl HostSuccess for ModalClosedReason {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

/// A modal notification's listener turn began: returns why Knot closed it.
#[host_operation("acknowledgeModal")]
pub(crate) async fn acknowledge_modal(
    context: HostContext,
    arguments: ModalArguments,
) -> Result<ModalClosedReason, AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, _| ModalClosedReason(host.acknowledge_modal(owner, arguments.modal)))
}
