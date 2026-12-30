//! Trees, views, composites, and modals.

use super::*;

/// A view a package registers.
#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = ViewArguments::check)]
pub(crate) struct ViewArguments {
    pub id: String,
    pub title: String,
    /// A view without content is a container: a tool window for tabs opened
    /// into it.
    pub content: Option<ViewContent>,
    #[argument(default)]
    pub placement: ViewPlacement,
    #[argument(default)]
    pub actions: Vec<TreeAction>,
    /// A container's command that opens a tab in it.
    pub new_tab: Option<String>,
    /// A tree's command that runs when a row is dropped onto another.
    pub drop: Option<String>,
    /// Whether composites host the view instead of a tool window.
    #[argument(default)]
    pub embedded: bool,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(tag = "kind")]
pub(crate) enum ViewContent {
    Tree(TreeLook),
    Layout,
}

/// How a view's trees show their rows.
#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct TreeLook {
    #[argument(default)]
    pub density: crate::app::tree_view::TreeDensity,
    /// The columns for the rows' cells.
    #[argument(default)]
    pub columns: Vec<TreeColumn>,
    /// Whether row menus end with the `resource` menu items.
    #[argument(default = true)]
    pub resource_menu: bool,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = TreeColumn::check)]
pub(crate) struct TreeColumn {
    pub width: f32,
}

impl TreeColumn {
    fn check(&self) -> Result<(), DecodeError> {
        if self.width <= 0. {
            return Err(DecodeError::out_of_range("must be positive").within("width"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, HostArguments)]
#[argument(check = ViewPlacement::check)]
pub(crate) struct ViewPlacement {
    #[argument(default)]
    pub location: ViewLocation,
    pub order: Option<u64>,
    /// Whether the view starts shown, as it does unless told.
    pub visible: Option<bool>,
}

impl ViewPlacement {
    fn check(&self) -> Result<(), DecodeError> {
        if self.location == ViewLocation::EmptyCenter {
            for (field, given) in [
                ("order", self.order.is_some()),
                ("visible", self.visible.is_some()),
            ] {
                if given {
                    return Err(DecodeError::invalid("is not for the emptyCenter").within(field));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, HostArguments)]
pub(crate) enum ViewLocation {
    #[default]
    LeftTop,
    LeftBottom,
    RightTop,
    RightBottom,
    BottomLeft,
    BottomRight,
    /// In the empty center instead of a tool window.
    EmptyCenter,
}

impl ViewLocation {
    /// The slot of a tool window here; the default one for the empty center,
    /// which has none.
    pub(crate) fn slot(self) -> crate::app::workbench::Slot {
        use crate::app::workbench::Slot;
        match self {
            Self::LeftTop | Self::EmptyCenter => Slot::LeftTop,
            Self::LeftBottom => Slot::LeftBottom,
            Self::RightTop => Slot::RightTop,
            Self::RightBottom => Slot::RightBottom,
            Self::BottomLeft => Slot::BottomLeft,
            Self::BottomRight => Slot::BottomRight,
        }
    }
}

impl ViewArguments {
    fn check(&self) -> Result<(), DecodeError> {
        let wrong = |field: &str, problem: &str| Err(DecodeError::invalid(problem).within(field));
        if self.id.is_empty()
            || self.id.starts_with("knot.")
            || self.id.contains(char::is_whitespace)
            || ["editor", "terminal"].contains(&self.id.as_str())
        {
            return wrong("id", "must be a namespaced name that is not reserved");
        }
        let is_tree = matches!(self.content, Some(ViewContent::Tree(_)));
        if self.new_tab.is_some() && self.content.is_some() {
            return wrong("newTab", "is only for a container");
        }
        if self.drop.is_some() && !is_tree {
            return wrong("drop", "is only for a tree");
        }
        if self.embedded && !is_tree {
            return wrong("embedded", "is only for a tree");
        }
        if self.placement.location == ViewLocation::EmptyCenter
            && self.content != Some(ViewContent::Layout)
        {
            return wrong("placement.location", "is the emptyCenter only for a layout");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct TreeRegistrationArguments {
    #[argument(mutates = Tree)]
    pub registration: TreeProviderRegistrationId,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct TreeInvalidationArguments {
    #[argument(mutates = Tree)]
    pub registration: TreeProviderRegistrationId,
    pub parent_id: Option<String>,
    pub window: Option<String>,
    /// The layout member whose tree is meant.
    pub key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct TreeRevealArguments {
    #[argument(mutates = Tree)]
    pub registration: TreeProviderRegistrationId,
    pub id_path: Vec<String>,
    pub window: Option<String>,
    /// The layout member whose tree is meant.
    pub key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct ViewBadgeArguments {
    #[argument(mutates = Tree)]
    pub registration: TreeProviderRegistrationId,
    pub badge: Option<crate::app::workbench::ToolBadge>,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct ViewActionsArguments {
    #[argument(mutates = Tree)]
    pub registration: TreeProviderRegistrationId,
    #[argument(default)]
    pub actions: Vec<TreeAction>,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct ViewOperationArguments {
    #[argument(mutates = Tree)]
    pub registration: TreeProviderRegistrationId,
    pub window: Option<String>,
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

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct TreeEditArguments {
    pub registration: TreeProviderRegistrationId,
    /// Whether the edit makes a new row rather than renaming one.
    pub new_row: bool,
    /// The row to rename, or the parent of the new row.
    pub id: String,
    #[argument(default)]
    pub value: String,
    /// UTF-16 code unit range of `value` to select; all when omitted.
    pub selection: Option<[Count; 2]>,
    pub icon: Option<knot_protocol::IconRef>,
    /// The callback session that validates each value, if any.
    pub session: Option<u64>,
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
    arguments: ViewArguments,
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

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(crate) struct FocusViewArguments {
    #[argument(mutates = Tree)]
    pub registration: TreeProviderRegistrationId,
    pub window: Option<String>,
    /// The key of the layout member to focus, instead of the view's own focus.
    pub member: Option<String>,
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
            arguments.registration,
            arguments.window.as_deref(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use knot_protocol::arguments::decode_test_value;
    use serde_json::json;

    #[test]
    fn a_view_has_only_the_fields_of_its_content() {
        let problem = |fields: serde_json::Value| {
            let mut value = json!({ "id": "a.view", "title": "A" });
            for (name, field) in fields.as_object().unwrap() {
                value[name] = field.clone();
            }
            match decode_test_value::<ViewArguments>(&value) {
                Ok(_) => String::new(),
                Err(DecodeError::Field(error)) => error.to_string(),
                Err(error) => panic!("a field error: {error:?}"),
            }
        };
        let tree = json!({ "kind": "tree" });
        let layout = json!({ "kind": "layout" });
        let center = json!({ "location": "emptyCenter" });
        for (fields, expected) in [
            (json!({ "newTab": "a.open" }), ""),
            (
                json!({ "content": tree, "drop": "a.drop", "embedded": true }),
                "",
            ),
            (json!({ "content": layout, "placement": center }), ""),
            (
                json!({ "id": "knot.view" }),
                "id must be a namespaced name that is not reserved",
            ),
            (
                json!({ "id": "a view" }),
                "id must be a namespaced name that is not reserved",
            ),
            (
                json!({ "id": "editor" }),
                "id must be a namespaced name that is not reserved",
            ),
            (
                json!({ "content": tree, "newTab": "a.open" }),
                "newTab is only for a container",
            ),
            (
                json!({ "content": layout, "drop": "a.drop" }),
                "drop is only for a tree",
            ),
            (
                json!({ "content": layout, "embedded": true }),
                "embedded is only for a tree",
            ),
            (
                json!({ "content": { "kind": "container" } }),
                r#"content.kind must be "tree" or "layout""#,
            ),
            (
                json!({ "content": { "kind": "tree", "columns": [{ "width": 0 }] } }),
                "content.columns[0].width must be positive",
            ),
            (
                json!({ "content": tree, "placement": center }),
                "placement.location is the emptyCenter only for a layout",
            ),
            (
                json!({ "content": layout, "placement": { "location": "emptyCenter", "order": 1 } }),
                "placement.order is not for the emptyCenter",
            ),
            (
                json!({ "actions": [{ "label": "A", "command": "a", "order": 0.5 }] }),
                "actions[0].order must be an integer",
            ),
        ] {
            assert_eq!(problem(fields), expected);
        }
    }
}
