//! Documents, windows, and workspaces.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OpenArguments {
    uri: String,
    target: Option<knot_protocol::DocumentDestination>,
    preview: bool,
    focus: bool,
    selection: Option<(u64, u64, crate::app::editor::Reveal)>,
}

impl HostArguments for OpenArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            uri: reader.text(2, "resource URI must be text")?,
            target: reader.destination(3)?,
            preview: reader
                .optional_boolean(4, "preview must be a boolean")?
                .unwrap_or(false),
            focus: reader
                .optional_boolean(5, "focus must be a boolean")?
                .unwrap_or(true),
            selection: match reader.optional_integer(6)? {
                None => None,
                Some(anchor) => Some((
                    anchor,
                    reader.integer(7)?,
                    decode_reveal(&reader.text(8, "reveal must be text")?)?,
                )),
            },
        })
    }
}

#[host_operation("openDocument")]
async fn open_document(
    context: HostContext,
    arguments: OpenArguments,
) -> Result<knot_protocol::DocumentPresentation, OpenError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let host = context.host.clone();
    let request = context.request;
    context.foreground(move |state, cx| {
        let destination = state.document_destination(&request, arguments.target, cx)?;
        product::operations::open_document(
            arguments.uri,
            destination,
            arguments.selection,
            arguments.preview,
            arguments.focus,
            product::operations::OperationCaller {
                host,
                key: ExtensionKey::new(request.extension, request.lifecycle),
                invocation: request.invocation,
            },
            move |result, _| {
                let _ = sender.send(result);
            },
            cx,
        )
    })??;
    let (document, target) = receiver.await.map_err(|_| AccessError::Cancelled)??;
    context.foreground(move |host, cx| {
        product::operations::validate_presentation(&target, cx)?;
        host.document_presentation(document, target, cx)
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LoadArguments {
    uri: String,
    target: Option<knot_protocol::DocumentDestination>,
}

impl HostArguments for LoadArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            uri: reader.text(2, "resource URI must be text")?,
            target: reader.destination(3)?,
        })
    }
}

#[host_operation("loadDocument")]
async fn load_document(
    context: HostContext,
    arguments: LoadArguments,
) -> Result<knot_protocol::DocumentInfo, OpenError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let host = context.host.clone();
    let request = context.request;
    context.foreground(move |state, cx| {
        let destination = state.document_destination(&request, arguments.target, cx)?;
        product::operations::load_document(
            arguments.uri,
            destination,
            product::operations::OperationCaller {
                host,
                key: ExtensionKey::new(request.extension, request.lifecycle),
                invocation: request.invocation,
            },
            move |result, _| {
                let _ = sender.send(result);
            },
            cx,
        )
    })??;
    let document = receiver.await.map_err(|_| AccessError::Cancelled)??;
    context.foreground(move |host, cx| host.document_info(document, cx))?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TerminalArguments {
    pub cwd: Option<String>,
    pub target: Option<knot_protocol::DocumentDestination>,
    pub location: product::operations::TerminalLocation,
    /// The program to run instead of the login shell.
    pub command: Option<String>,
    pub args: Vec<String>,
    /// `NAME=value` entries merged over the login-shell environment.
    pub env: Vec<String>,
    /// Names removed from the login-shell environment.
    pub unset: Vec<String>,
    pub name: Option<String>,
    pub key: Option<String>,
    pub append: bool,
    pub windows_verbatim_args: bool,
}

impl HostArguments for TerminalArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            cwd: reader.optional_text(2, "terminal directory must be text")?,
            target: reader.destination(3)?,
            location: match reader
                .optional_text(4, "terminal location must be text")?
                .as_deref()
            {
                None | Some("editor") => product::operations::TerminalLocation::Center,
                Some(view) => product::operations::TerminalLocation::Container(view.to_owned()),
            },
            command: reader.optional_text(5, "terminal command must be text")?,
            args: reader.text_list(6)?,
            env: reader.text_list(7)?,
            unset: reader.text_list(8)?,
            name: reader.optional_text(9, "terminal name must be text")?,
            key: reader.optional_text(10, "terminal key must be text")?,
            append: reader
                .optional_boolean(11, "terminal append must be a boolean")?
                .unwrap_or(false),
            windows_verbatim_args: reader
                .optional_boolean(12, "terminal windowsVerbatimArguments must be a boolean")?
                .unwrap_or(false),
        })
    }
}

#[host_operation("openTerminal")]
async fn open_terminal(
    context: HostContext,
    arguments: TerminalArguments,
) -> Result<knot_protocol::PresentationInfo, OpenError> {
    let request = context.request;
    let destination = context
        .foreground(|host, cx| host.document_destination(&request, arguments.target, cx))??;
    let directory = match arguments.cwd {
        Some(uri) => {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            context.foreground(move |_, cx| {
                product::operations::resolve_terminal_directory(
                    uri,
                    move |result| {
                        let _ = sender.send(result);
                    },
                    cx,
                )
            })??;
            Some(receiver.await.map_err(|_| AccessError::Cancelled)??)
        }
        None => None,
    };
    let command = match arguments.command {
        Some(program) => {
            let environment =
                process::caller_environment(&context, &arguments.env, &arguments.unset)
                    .await
                    .map_err(|error| match error {
                        process::ProcessError::Access(error) => OpenError::Access(error),
                        _ => OpenError::EntitlementNotDeclared,
                    })?;
            Some(crate::app::terminal::session::CommandSpec {
                program,
                args: arguments.args,
                environment,
                name: arguments.name,
                key: arguments.key,
                append: arguments.append,
                windows_verbatim_args: arguments.windows_verbatim_args,
            })
        }
        None => None,
    };
    let location = arguments.location;
    context.foreground(move |host, cx| {
        let target =
            product::operations::open_terminal(destination, directory, command, &location, cx)?;
        host.presentation_info(&target, cx)
            .ok_or(OpenError::from(AccessError::InvalidTarget))
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DocumentLookup {
    pub id: String,
}

impl HostArguments for DocumentLookup {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            id: reader.text(2, "document identity must be text")?,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WindowLookup {
    pub target: knot_protocol::WindowTarget,
}

impl HostArguments for WindowLookup {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            target: knot_protocol::WindowTarget {
                window: reader.text(2, "window target must be text")?,
            },
        })
    }
}

#[host_operation("listDocuments")]
pub(crate) async fn list_documents(
    context: HostContext,
    _: (),
) -> Result<Vec<knot_protocol::DocumentInfo>, AccessError> {
    context.foreground(|host, cx| host.application_snapshot(cx).documents)
}

#[host_operation("getDocument")]
pub(crate) async fn get_document(
    context: HostContext,
    arguments: DocumentLookup,
) -> Result<Option<knot_protocol::DocumentInfo>, AccessError> {
    context.foreground(|host, cx| {
        host.application_snapshot(cx)
            .documents
            .into_iter()
            .find(|document| document.id == arguments.id)
    })
}

#[host_operation("listWindows")]
pub(crate) async fn list_windows(
    context: HostContext,
    _: (),
) -> Result<Vec<knot_protocol::WindowInfo>, AccessError> {
    context.foreground(|host, cx| host.application_snapshot(cx).windows)
}

#[host_operation("getWindow")]
pub(crate) async fn get_window(
    context: HostContext,
    arguments: WindowLookup,
) -> Result<Option<knot_protocol::WindowInfo>, AccessError> {
    context.foreground(|host, cx| {
        host.application_snapshot(cx)
            .windows
            .into_iter()
            .find(|window| window.target == arguments.target)
    })
}

#[host_operation("getWorkspace")]
pub(crate) async fn get_workspace(
    context: HostContext,
    arguments: WindowLookup,
) -> Result<Option<knot_protocol::WorkspaceInfo>, AccessError> {
    context.foreground(|host, cx| {
        host.application_snapshot(cx)
            .windows
            .into_iter()
            .find(|window| window.target == arguments.target)
            .map(|window| window.workspace)
    })
}

#[host_operation("observeWorkbench")]
pub(crate) async fn observe_workbench(
    context: HostContext,
    _: (),
) -> Result<knot_protocol::WorkbenchObservation, AccessError> {
    let key = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| {
        host.refresh_application_observation(cx);
        host.application_observation.subscribe(key)
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WorkbenchSubscription {
    pub subscription: knot_protocol::WorkbenchSubscriptionId,
}

impl HostArguments for WorkbenchSubscription {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            subscription: knot_protocol::WorkbenchSubscriptionId::new(reader.integer(2)?),
        })
    }
}

#[host_operation("unobserveWorkbench")]
pub(crate) async fn unobserve_workbench(
    context: HostContext,
    arguments: WorkbenchSubscription,
) -> Result<(), AccessError> {
    let key = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, _| {
        // A subscription the host already released is as good as disposed.
        host.application_observation
            .unsubscribe(arguments.subscription, key);
        Ok(())
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DestinationArguments {
    pub target: Option<knot_protocol::DocumentDestination>,
}

impl HostArguments for DestinationArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            target: reader.destination(2)?,
        })
    }
}

#[host_operation("createUntitled")]
pub(crate) async fn create_untitled(
    context: HostContext,
    arguments: DestinationArguments,
) -> Result<knot_protocol::DocumentPresentation, OpenError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let destination = host.document_destination(&request, arguments.target, cx)?;
        let (document, target) = product::operations::create_untitled(destination, cx)?;
        host.document_presentation(document, target, cx)
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PresentArguments {
    pub id: String,
    pub target: Option<knot_protocol::DocumentDestination>,
}

impl HostArguments for PresentArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            id: reader.text(2, "document identity must be text")?,
            target: reader.destination(3)?,
        })
    }
}

#[host_operation("presentDocument")]
pub(crate) async fn present_document(
    context: HostContext,
    arguments: PresentArguments,
) -> Result<knot_protocol::DocumentPresentation, OpenError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let destination = host.document_destination(&request, arguments.target, cx)?;
        let (document, target) =
            product::operations::present_document(arguments.id, destination, cx)?;
        host.document_presentation(document, target, cx)
    })?
}

#[derive(Debug, HostError)]
pub(crate) enum WorkspaceError {
    #[error(transparent)]
    Resource(OpenError),
}

impl From<AccessError> for WorkspaceError {
    fn from(error: AccessError) -> Self {
        Self::Resource(error.into())
    }
}

impl From<OpenError> for WorkspaceError {
    fn from(error: OpenError) -> Self {
        Self::Resource(error)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WorkspaceArguments {
    pub roots: Vec<String>,
    pub target: Option<knot_protocol::WindowTarget>,
}

fn read_window(
    reader: &mut dyn ArgumentReader,
    index: usize,
) -> Result<Option<knot_protocol::WindowTarget>, DecodeError> {
    Ok(reader
        .optional_text(index, "window target must be text")?
        .map(|window| knot_protocol::WindowTarget { window }))
}

impl HostArguments for WorkspaceArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            roots: reader.text_list(2)?,
            target: read_window(reader, 3)?,
        })
    }
}

#[host_operation("replaceWorkspaceRoots")]
pub(crate) async fn replace_workspace_roots(
    context: HostContext,
    arguments: WorkspaceArguments,
) -> Result<knot_protocol::WorkspaceInfo, WorkspaceError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let request = context.request;
    let caller = product::operations::OperationCaller {
        host: context.host.clone(),
        key: ExtensionKey::new(request.extension, request.lifecycle),
        invocation: request.invocation,
    };
    context.foreground(|host, cx| {
        let target = match arguments.target {
            Some(target) => target,
            None => host.operation_window(&request, cx)?,
        };
        product::operations::replace_roots(
            arguments.roots,
            target,
            caller,
            move |result| {
                let _ = sender.send(result);
            },
            cx,
        )
    })??;
    let result = receiver.await.map_err(|_| AccessError::Cancelled)??;
    context.foreground(|_, _| result).map_err(Into::into)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FolderArguments {
    pub uri: String,
    pub target: Option<knot_protocol::WindowTarget>,
}

impl HostArguments for FolderArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            uri: reader.text(2, "resource URI must be text")?,
            target: read_window(reader, 3)?,
        })
    }
}

#[host_operation("openFolder")]
pub(crate) async fn open_folder(
    context: HostContext,
    arguments: FolderArguments,
) -> Result<knot_protocol::WorkspaceInfo, WorkspaceError> {
    replace_workspace_roots(
        context,
        WorkspaceArguments {
            roots: vec![arguments.uri],
            target: arguments.target,
        },
    )
    .await
}

#[derive(Debug, HostError)]
pub(crate) enum CloseError {
    #[error(transparent)]
    Access(AccessError),
    #[error(code = "OperationInProgress", message = "OperationInProgress")]
    OperationInProgress,
    #[error(code = "PersistenceFailed", message = "PersistenceFailed")]
    PersistenceFailed,
}

impl From<AccessError> for CloseError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ViewTargetArguments {
    pub target: knot_protocol::PresentationTarget,
}

impl HostArguments for ViewTargetArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        match reader.destination(2)? {
            Some(knot_protocol::DocumentDestination::View(target)) => Ok(Self { target }),
            _ => Err(DecodeError::Type("close requires an exact view target")),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CloseArguments {
    target: knot_protocol::PresentationTarget,
    discard: bool,
}

impl HostArguments for CloseArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let ViewTargetArguments { target } = ViewTargetArguments::decode(reader)?;
        Ok(Self {
            target,
            discard: reader
                .optional_boolean(3, "discard must be a boolean")?
                .unwrap_or(false),
        })
    }
}

#[host_operation("closePresentation")]
pub(crate) async fn close_presentation(
    context: HostContext,
    arguments: CloseArguments,
) -> Result<knot_protocol::PresentationCloseOutcome, CloseError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let caller = product::operations::OperationCaller {
        host: context.host.clone(),
        key: ExtensionKey::new(context.request.extension, context.request.lifecycle),
        invocation: context.request.invocation,
    };
    context.foreground(|host, cx| {
        // A composite instance's target stays its owner's name for it after
        // its tab moves.
        let target = host
            .current_composite_target(caller.key, &arguments.target, cx)
            .unwrap_or(arguments.target);
        product::operations::close_presentation(
            target,
            arguments.discard,
            caller,
            move |result| {
                let _ = sender.send(result);
            },
            cx,
        )
    })??;
    let result = receiver.await.map_err(|_| AccessError::Cancelled)??;
    context.foreground(|_, _| result).map_err(Into::into)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CompositeKindArguments {
    kind: String,
}

impl HostArguments for CompositeKindArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            kind: reader.text(2, "composite kind must be text")?,
        })
    }
}

/// Reserve a composite view kind for the calling lifecycle.
#[host_operation("registerComposite")]
pub(crate) async fn register_composite(
    context: HostContext,
    arguments: CompositeKindArguments,
) -> Result<(), SemanticError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, _| host.register_composite_kind(owner, arguments.kind))?
}

/// Release a kind and close the instances of it that are open.
#[host_operation("unregisterComposite")]
pub(crate) async fn unregister_composite(
    context: HostContext,
    arguments: CompositeKindArguments,
) -> Result<(), AccessError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| host.unregister_composite_kind(owner, &arguments.kind, cx))?;
    Ok(())
}

/// The tab of a composite view: title, icon as JSON, resource URI, toolbar as
/// JSON, scroll link as JSON or null, and tooltip.
fn decode_composite_tab(
    reader: &mut dyn ArgumentReader,
    first: usize,
) -> Result<composites::CompositeTabSpec, DecodeError> {
    let icon = reader
        .optional_text(first + 1, "composite icon must be text or null")?
        .map(|icon| {
            serde_json::from_str(&icon).map_err(|_| DecodeError::Type("composite icon is invalid"))
        })
        .transpose()?;
    Ok(composites::CompositeTabSpec {
        title: reader.text(first, "composite title must be text")?,
        icon,
        resource: reader.optional_text(first + 2, "composite resource must be text or null")?,
        toolbar: serde_json::from_str(&reader.text(first + 3, "composite toolbar must be text")?)
            .map_err(|_| DecodeError::Type("composite toolbar is invalid"))?,
        link: reader
            .optional_text(first + 4, "composite scroll link must be text or null")?
            .map(|link| {
                serde_json::from_str(&link)
                    .map_err(|_| DecodeError::Type("composite scroll link is invalid"))
            })
            .transpose()?,
        tooltip: reader.optional_text(first + 5, "composite tooltip must be text or null")?,
    })
}

/// A composite layout, sent as JSON.
pub(super) fn decode_composite_layout(
    json: &str,
    surface: Surface,
) -> Result<composites::LayoutWire, DecodeError> {
    let layout: composites::LayoutWire =
        serde_json::from_str(json).map_err(|_| DecodeError::Type("composite layout is invalid"))?;
    layout.check(surface).map_err(DecodeError::Range)?;
    Ok(layout)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OpenCompositeArguments {
    target: Option<knot_protocol::DocumentDestination>,
    opening: composites::CompositeOpening,
}

impl HostArguments for OpenCompositeArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            target: reader.destination(2)?,
            opening: composites::CompositeOpening {
                kind: reader.text(3, "composite kind must be text")?,
                tab: decode_composite_tab(reader, 4)?,
                layout: decode_composite_layout(
                    &reader.text(10, "composite layout must be text")?,
                    Surface::Tab,
                )?,
                preview: reader
                    .optional_boolean(11, "preview must be a boolean")?
                    .unwrap_or(false),
                focus: reader
                    .optional_boolean(12, "focus must be a boolean")?
                    .unwrap_or(true),
                beside: reader
                    .optional_boolean(13, "beside must be a boolean")?
                    .unwrap_or(false),
            },
        })
    }
}

/// Open a composite view of a kind the caller registered in the center of the
/// destination's window. The caller's lifecycle owns the tab.
#[host_operation("openComposite")]
pub(crate) async fn open_composite(
    context: HostContext,
    arguments: OpenCompositeArguments,
) -> Result<knot_protocol::PresentationInfo, OpenError> {
    let request = context.request;
    context.foreground(|host, cx| {
        let destination = host.document_destination(&request, arguments.target, cx)?;
        let owner = ExtensionKey::new(request.extension, request.lifecycle);
        let target = host.open_composite(owner, destination, arguments.opening, cx)?;
        host.presentation_info(&target, cx)
            .ok_or(OpenError::from(AccessError::InvalidTarget))
    })?
}

/// The tab of a composite view the caller opened as it is now, or nothing
/// once it is closed.
#[host_operation("compositeTarget")]
pub(crate) async fn composite_target(
    context: HostContext,
    arguments: ViewTargetArguments,
) -> Result<Option<knot_protocol::PresentationTarget>, OpenError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    Ok(context.foreground(|host, cx| {
        host.current_composite_target(owner, &arguments.target, cx)
            .ok()
    })?)
}

/// Make the preview tab of a composite view the caller opened regular.
#[host_operation("keepComposite")]
pub(crate) async fn keep_composite(
    context: HostContext,
    arguments: ViewTargetArguments,
) -> Result<(), OpenError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| host.keep_composite(owner, &arguments.target, cx))?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ActivateCompositeArguments {
    target: knot_protocol::PresentationTarget,
    focus: bool,
}

impl HostArguments for ActivateCompositeArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            target: ViewTargetArguments::decode(reader)?.target,
            focus: reader
                .optional_boolean(3, "focus must be a boolean")?
                .unwrap_or(true),
        })
    }
}

/// Show the tab of a composite view the caller opened.
#[host_operation("activateComposite")]
pub(crate) async fn activate_composite(
    context: HostContext,
    arguments: ActivateCompositeArguments,
) -> Result<(), OpenError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| {
        host.activate_composite(owner, &arguments.target, arguments.focus, cx)
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UpdateCompositeArguments {
    target: knot_protocol::PresentationTarget,
    tab: composites::CompositeTabSpec,
    layout: Option<composites::LayoutWire>,
}

impl HostArguments for UpdateCompositeArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let ViewTargetArguments { target } = ViewTargetArguments::decode(reader)?;
        Ok(Self {
            target,
            tab: decode_composite_tab(reader, 3)?,
            layout: reader
                .optional_text(9, "composite layout must be text or null")?
                .map(|json| decode_composite_layout(&json, Surface::Tab))
                .transpose()?,
        })
    }
}

/// Replace the title, icon, and resource of a composite view the caller
/// opened, and its layout when given.
#[host_operation("updateComposite")]
pub(crate) async fn update_composite(
    context: HostContext,
    arguments: UpdateCompositeArguments,
) -> Result<(), OpenError> {
    let owner = ExtensionKey::new(context.request.extension, context.request.lifecycle);
    context.foreground(|host, cx| {
        host.update_composite(
            owner,
            &arguments.target,
            arguments.tab,
            arguments.layout,
            cx,
        )
    })?
}

/// Failures of `workbench.replaceWindows`. A rejection leaves every window,
/// document, and capture as it was.
#[derive(Debug, HostError)]
pub(crate) enum ReplaceError {
    #[error(transparent)]
    Resource(OpenError),
    #[error(code = "OperationInProgress", message = "OperationInProgress")]
    OperationInProgress,
    #[error(code = "SessionConflict", message = "SessionConflict: {reason}")]
    Conflict { reason: String },
}

impl From<AccessError> for ReplaceError {
    fn from(error: AccessError) -> Self {
        Self::Resource(error.into())
    }
}

impl From<OpenError> for ReplaceError {
    fn from(error: OpenError) -> Self {
        Self::Resource(error)
    }
}

impl From<RecoveryError> for ReplaceError {
    fn from(error: RecoveryError) -> Self {
        match error {
            RecoveryError::Open(error) => Self::Resource(error),
            RecoveryError::CaptureNotFound | RecoveryError::Unavailable { .. } => {
                Self::Resource(OpenError::Access(AccessError::ContextUnavailable))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ReplaceWindowsArguments {
    request: product::sessions::ReplaceWindowsRequest,
}

impl HostArguments for ReplaceWindowsArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        let request = serde_json::to_value(reader.command_arguments(2)?)
            .ok()
            .and_then(|value| serde_json::from_value(value).ok())
            .ok_or(DecodeError::Type("invalid window replacement"))?;
        Ok(Self { request })
    }
}

impl HostSuccess for product::sessions::ReplaceWindowsResult {
    fn encode(self) -> Result<EncodedValue, DecodeError> {
        encode_json(self)
    }
}

#[host_operation("replaceWindows")]
async fn replace_windows(
    context: HostContext,
    arguments: ReplaceWindowsArguments,
) -> Result<product::sessions::ReplaceWindowsResult, ReplaceError> {
    let owner = context.recovery_owner()?;
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let request = context.request;
    let caller = product::operations::OperationCaller {
        host: context.host.clone(),
        key: ExtensionKey::new(request.extension, request.lifecycle),
        invocation: request.invocation,
    };
    context.foreground(|_, cx| {
        product::sessions::replace_windows(
            arguments.request,
            owner,
            Some(caller),
            move |result| {
                let _ = sender.send(result);
            },
            cx,
        )
    })??;
    receiver.await.map_err(|_| AccessError::Cancelled)?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OpenWindowArguments {
    pub roots: Vec<String>,
}

impl HostArguments for OpenWindowArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            roots: reader.text_list(2)?,
        })
    }
}

#[host_operation("openWindow")]
async fn open_window(
    context: HostContext,
    arguments: OpenWindowArguments,
) -> Result<knot_protocol::WindowInfo, WorkspaceError> {
    // The window's window observes the host, so it opens after this host update.
    let (sender, receiver) = tokio::sync::oneshot::channel();
    context.foreground(|_, cx| {
        cx.defer(move |cx| {
            let _ = sender.send(product::sessions::open_window(cx));
        })
    })?;
    let target = receiver.await.map_err(|_| AccessError::Cancelled)?;
    if !arguments.roots.is_empty() {
        let replaced = replace_workspace_roots(
            context.clone(),
            WorkspaceArguments {
                roots: arguments.roots,
                target: Some(target.clone()),
            },
        )
        .await;
        if let Err(error) = replaced {
            let _ = context.foreground(|_, cx| product::sessions::discard_window(&target, cx));
            return Err(error);
        }
    }
    let window = context.foreground(|host, cx| {
        host.application_snapshot(cx)
            .windows
            .into_iter()
            .find(|window| window.target == target)
    })?;
    Ok(window.ok_or(AccessError::InvalidTarget)?)
}

#[host_operation("captureLayout")]
async fn capture_layout(
    context: HostContext,
    arguments: WindowLookup,
) -> Result<knot_model::window_layout::WindowLayout, AccessError> {
    context.foreground(|_, cx| product::sessions::capture_layout(&arguments.target, cx))?
}

#[host_operation("focusWindow")]
async fn focus_window(context: HostContext, arguments: WindowLookup) -> Result<(), AccessError> {
    context.foreground(|_, cx| product::sessions::focus_window(&arguments.target, cx))?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WindowTitleUpdate {
    target: knot_protocol::WindowTarget,
    text: Option<String>,
}

impl HostArguments for WindowTitleUpdate {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            target: knot_protocol::WindowTarget {
                window: reader.text(2, "window target must be text")?,
            },
            text: reader.optional_text(3, "window title must be text or null")?,
        })
    }
}

#[host_operation("setWindowTitle")]
async fn set_window_title(
    context: HostContext,
    arguments: WindowTitleUpdate,
) -> Result<(), AccessError> {
    let (extension, lifecycle) = (context.request.extension, context.request.lifecycle);
    context.foreground(|_, cx| {
        product::sessions::set_window_title(
            &arguments.target,
            extension,
            lifecycle,
            arguments.text,
            cx,
        )
    })?
}

#[host_operation("setWindowAccent")]
async fn set_window_accent(
    context: HostContext,
    arguments: WindowTitleUpdate,
) -> Result<(), AccessError> {
    let (extension, lifecycle) = (context.request.extension, context.request.lifecycle);
    context.foreground(|_, cx| {
        product::sessions::set_window_accent(
            &arguments.target,
            extension,
            lifecycle,
            arguments.text,
            cx,
        )
    })?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DocumentIdArguments {
    pub(super) id: String,
}

impl HostArguments for DocumentIdArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            id: reader.text(2, "document identity must be text")?,
        })
    }
}

#[host_operation("reloadDocument")]
async fn reload_document(
    context: HostContext,
    arguments: DocumentIdArguments,
) -> Result<(), OpenError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    context.foreground(move |_, cx| {
        product::operations::reload_document(
            &arguments.id,
            move |result, _| {
                let _ = sender.send(result);
            },
            cx,
        )
    })??;
    receiver.await.map_err(|_| AccessError::Cancelled)?
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SaveDocumentArguments {
    id: String,
    uri: Option<String>,
}

impl HostArguments for SaveDocumentArguments {
    fn decode(reader: &mut dyn ArgumentReader) -> Result<Self, DecodeError> {
        Ok(Self {
            id: reader.text(2, "document identity must be text")?,
            uri: reader.optional_text(3, "resource URI must be text or null")?,
        })
    }
}

#[host_operation("saveDocument")]
async fn save_document(
    context: HostContext,
    arguments: SaveDocumentArguments,
) -> Result<(), OpenError> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    context.foreground(move |_, cx| {
        product::operations::save_document(
            &arguments.id,
            arguments.uri,
            move |result, _| {
                let _ = sender.send(result);
            },
            cx,
        )
    })??;
    receiver.await.map_err(|_| AccessError::Cancelled)??;
    Ok(())
}
