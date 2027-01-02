//! Fixtures of the host operations the engine tests request. They have the wire
//! names of the application's handlers, and take every argument the facade sends,
//! because an unknown one is an error.
//!
//! `mutates` must match the real handler: the host does not cancel a dropped
//! provider call that is awaiting a mutation of its own provider.
//!
//! Some arguments are looser than the real ones: a plain string or any JSON in
//! place of an application type, and no `check` rules. Only the tests in `knot`
//! cover those.

use knot_protocol::declarations::{
    DeclaredRequest, DeclaredResponse, Handler, HostArguments, HostError, HostSuccess, Responder,
    TransportError, host_operation,
};
use knot_protocol::{
    BufferHandle, BufferSubscriptionId, ByteRange, Command, CommandInvocationId,
    CommandInvokeDispatch, CommandName, CommandOutcome, CommandRegistrationId, DocumentInfo,
    EditorContribution, KeybindingArguments, ProviderRegistrationId, TextEdit, TextSnapshot,
    TreeAction, TreeProviderRegistrationId, ViewNodeTarget, WorkbenchObservation,
    WorkbenchSubscriptionId,
};
use std::collections::BTreeMap;

/// The request `H` receives for `arguments`.
pub(super) fn operation<H: Handler>(arguments: H::Arguments) -> DeclaredRequest {
    DeclaredRequest::new::<H>(arguments)
}

/// The response of `H` for `value`.
pub(super) fn success<H: Handler>(value: H::Success) -> DeclaredResponse {
    Responder::<H>::new().respond(Ok(value))
}

pub(super) fn keybindings_applied(error: Option<String>) -> DeclaredResponse {
    Responder::<mutate_keybindings>::new().respond(match error {
        Some(message) => Err(KeymapError::Invalid { message }),
        None => Ok(()),
    })
}

pub(super) fn clipboard_operation(text: &str) -> DeclaredRequest {
    operation::<write_clipboard>(ClipboardArguments { text: text.into() })
}

pub(super) fn clipboard_written() -> DeclaredResponse {
    success::<write_clipboard>(())
}

#[derive(HostError)]
pub(super) enum ClipboardError {
    #[error(code = "ProbeFailed", message = "{message}")]
    ProbeFailed { message: String },
}

#[host_operation("readClipboardText")]
pub(super) async fn read_clipboard(_: (), _: ()) -> Result<String, ClipboardError> {
    Ok(String::new())
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct ClipboardArguments {
    pub text: String,
}

#[host_operation("writeClipboardText")]
pub(super) async fn write_clipboard(_: (), _: ClipboardArguments) -> Result<(), TransportError> {
    Ok(())
}

#[derive(HostError)]
pub(super) enum KeymapError {
    #[error(code = "UnsupportedOperation", message = "{message}")]
    Invalid { message: String },
}

#[host_operation("mutateKeybindings")]
pub(super) async fn mutate_keybindings(_: (), _: KeybindingArguments) -> Result<(), KeymapError> {
    Ok(())
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct RegisterCommandArguments {
    pub name: CommandName,
    pub title: Option<String>,
    pub description: Option<String>,
    #[argument(default = true)]
    pub palette: bool,
    #[argument(default)]
    pub keywords: Vec<String>,
    pub icon: Option<String>,
    #[argument(default)]
    pub when: Vec<String>,
    #[argument(default)]
    pub opens: bool,
}

/// The registration of a command by its name alone.
impl From<&str> for RegisterCommandArguments {
    fn from(name: &str) -> Self {
        Self {
            name: name.into(),
            title: None,
            description: None,
            palette: true,
            keywords: Vec::new(),
            icon: None,
            when: Vec::new(),
            opens: false,
        }
    }
}

#[host_operation("registerCommand")]
pub(super) async fn register_command(
    _: (),
    _: RegisterCommandArguments,
) -> Result<CommandRegistrationId, TransportError> {
    Err(TransportError::UnsupportedOperation)
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct CommandRegistrationArguments {
    pub registration: CommandRegistrationId,
}

#[host_operation("unregisterCommand")]
pub(super) async fn unregister_command(
    _: (),
    _: CommandRegistrationArguments,
) -> Result<(), TransportError> {
    Ok(())
}

#[host_operation("invokeCommand")]
pub(super) async fn invoke_command(
    _: (),
    _: Command,
) -> Result<CommandInvokeDispatch, TransportError> {
    Err(TransportError::UnsupportedOperation)
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct InlineArguments {
    pub invocation: CommandInvocationId,
    pub outcome: CommandOutcome,
}

#[host_operation("completeInlineCommand")]
pub(super) async fn complete_inline_command(
    _: (),
    _: InlineArguments,
) -> Result<(), TransportError> {
    Ok(())
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct ContextArguments {
    pub target: Option<CommandInvocationId>,
}

#[host_operation("activeBuffer")]
pub(super) async fn active_buffer(
    _: (),
    _: ContextArguments,
) -> Result<Option<BufferHandle>, TransportError> {
    Ok(None)
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct BufferArguments {
    pub buffer: BufferHandle,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct SnapshotArguments {
    pub buffer: BufferHandle,
    pub range: Option<ByteRange>,
}

#[host_operation("snapshot")]
pub(super) async fn snapshot(_: (), _: SnapshotArguments) -> Result<TextSnapshot, TransportError> {
    Err(TransportError::UnsupportedOperation)
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct EditArguments {
    pub buffer: BufferHandle,
    pub edits: Vec<TextEdit>,
    pub if_revision: u64,
}

#[host_operation("applyEdits")]
pub(super) async fn apply_edits(_: (), _: EditArguments) -> Result<u64, TransportError> {
    Err(TransportError::UnsupportedOperation)
}

#[host_operation("subscribeBufferChanges")]
pub(super) async fn subscribe_buffer_changes(
    _: (),
    _: BufferArguments,
) -> Result<BufferSubscriptionId, TransportError> {
    Err(TransportError::UnsupportedOperation)
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct SubscriptionArguments {
    pub subscription: BufferSubscriptionId,
}

#[host_operation("unsubscribeBufferChanges")]
pub(super) async fn unsubscribe_buffer_changes(
    _: (),
    _: SubscriptionArguments,
) -> Result<(), TransportError> {
    Ok(())
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct ContributionArguments {
    pub buffer: BufferHandle,
    pub items: Vec<EditorContribution>,
    pub if_revision: u64,
}

#[host_operation("replaceEditorContributions")]
pub(super) async fn replace_editor_contributions(
    _: (),
    _: ContributionArguments,
) -> Result<(), TransportError> {
    Ok(())
}

#[host_operation("disposeEditorContributions")]
pub(super) async fn dispose_editor_contributions(
    _: (),
    _: BufferArguments,
) -> Result<(), TransportError> {
    Ok(())
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct ViewArguments {
    pub id: String,
    pub title: String,
    pub content: Option<ViewContent>,
    pub placement: Option<serde_json::Value>,
    #[argument(default)]
    pub actions: Vec<TreeAction>,
    pub new_tab: Option<String>,
    pub drop: Option<String>,
    pub drop_files: Option<String>,
    pub open_selection: Option<String>,
    #[argument(default)]
    pub embedded: bool,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(tag = "kind")]
pub(super) enum ViewContent {
    Tree(TreeLook),
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct TreeLook {
    pub density: Option<String>,
    #[argument(default)]
    pub columns: Vec<TreeColumn>,
    pub selection: Option<String>,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct TreeColumn {
    pub width: f32,
}

#[host_operation("registerView")]
pub(super) async fn register_tree_provider(
    _: (),
    _: ViewArguments,
) -> Result<TreeProviderRegistrationId, TransportError> {
    Err(TransportError::UnsupportedOperation)
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct TreeInvalidationArguments {
    #[argument(mutates = Tree)]
    pub registration: TreeProviderRegistrationId,
    pub parent_id: Option<String>,
    pub window: Option<String>,
    pub key: Option<String>,
}

#[host_operation("invalidateView")]
pub(super) async fn invalidate_tree_provider(
    _: (),
    _: TreeInvalidationArguments,
) -> Result<(), TransportError> {
    Ok(())
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct TreeRegistrationArguments {
    #[argument(mutates = Tree)]
    pub registration: TreeProviderRegistrationId,
}

#[host_operation("watchTreeSelection")]
pub(super) async fn watch_tree_selection(
    _: (),
    _: TreeRegistrationArguments,
) -> Result<(), TransportError> {
    Ok(())
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, HostSuccess)]
pub(super) struct TreeSelectionChange {
    pub window: String,
    pub instance: String,
    pub key: Option<String>,
    pub lead: Option<String>,
    pub ids: Vec<String>,
}

#[host_operation("acknowledgeTreeSelection")]
pub(super) async fn acknowledge_tree_selection(
    _: (),
    _: TreeRegistrationArguments,
) -> Result<Vec<TreeSelectionChange>, TransportError> {
    Ok(Vec::new())
}

#[host_operation("unregisterView")]
pub(super) async fn unregister_tree_provider(
    _: (),
    _: TreeRegistrationArguments,
) -> Result<(), TransportError> {
    Ok(())
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct ServeArguments {
    pub owner: String,
    pub name: String,
    /// The schema as JSON text.
    pub schema: String,
    pub options: Option<serde_json::Value>,
}

#[host_operation("serveContract")]
pub(super) async fn serve_contract(
    _: (),
    _: ServeArguments,
) -> Result<ProviderRegistrationId, TransportError> {
    Err(TransportError::UnsupportedOperation)
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct ProviderRegistrationArguments {
    #[argument(mutates = Named)]
    pub registration: ProviderRegistrationId,
}

#[host_operation("unregisterProvider")]
pub(super) async fn unregister_provider(
    _: (),
    _: ProviderRegistrationArguments,
) -> Result<(), TransportError> {
    Ok(())
}

#[host_operation("listDocuments")]
pub(super) async fn list_documents(_: (), _: ()) -> Result<Vec<DocumentInfo>, TransportError> {
    Ok(Vec::new())
}

#[host_operation("observeWorkbench")]
pub(super) async fn observe_workbench(
    _: (),
    _: (),
) -> Result<WorkbenchObservation, TransportError> {
    Err(TransportError::UnsupportedOperation)
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct WorkbenchSubscription {
    pub subscription: WorkbenchSubscriptionId,
}

#[host_operation("unobserveWorkbench")]
pub(super) async fn unobserve_workbench(
    _: (),
    _: WorkbenchSubscription,
) -> Result<(), TransportError> {
    Ok(())
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct EditorViewArguments {
    pub target: ViewNodeTarget,
}

#[host_operation("openEditor")]
pub(super) async fn open_editor(_: (), _: EditorViewArguments) -> Result<u64, TransportError> {
    Err(TransportError::UnsupportedOperation)
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct EditorArguments {
    pub authority: u64,
}

#[host_operation("watchEditorSelection")]
pub(super) async fn watch_editor_selection(
    _: (),
    _: EditorArguments,
) -> Result<(), TransportError> {
    Ok(())
}

#[derive(serde::Serialize, HostSuccess)]
pub(super) struct AcknowledgedSelection(pub Option<EditorSelection>);

#[derive(serde::Serialize)]
pub(super) struct EditorSelection {
    pub anchor: usize,
    pub caret: usize,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
pub(super) struct SelectionArguments {
    pub authority: u64,
    pub lines: Option<u64>,
}

#[host_operation("acknowledgeEditorSelection")]
pub(super) async fn acknowledge_editor_selection(
    _: (),
    _: SelectionArguments,
) -> Result<AcknowledgedSelection, TransportError> {
    Ok(AcknowledgedSelection(None))
}

#[host_operation("watchEditorBars")]
pub(super) async fn watch_editor_bars(_: (), _: EditorArguments) -> Result<(), TransportError> {
    Ok(())
}

#[derive(serde::Serialize)]
pub(super) struct EditedBar {
    pub id: String,
    pub fields: BTreeMap<String, String>,
}

#[host_operation("acknowledgeEditorBars")]
pub(super) async fn acknowledge_editor_bars(
    _: (),
    _: EditorArguments,
) -> Result<Vec<EditedBar>, TransportError> {
    Ok(Vec::new())
}
