//! Session replacement: one revalidated foreground commit that closes a set of
//! windows and opens their replacements with restored layouts.
//!
//! Admission claims the protected-closure slot, so a replacement never
//! interleaves with closure prompts, quit, or another replacement. Staging
//! validates roots, reads destination resources, and loads retained captures
//! off the foreground without creating documents. The commit then revalidates
//! every released window, the exact set of presented source documents, and the
//! retained revision of each document whose final view is removed. Any mismatch
//! rejects with nothing changed; otherwise every destination window is created
//! and every released window closed in one turn, so observers see only the
//! committed result.

use super::super::extensions::host::handlers::{AccessError, OpenError, ReplaceError};
use super::*;
use crate::app::documents::DocumentDirty;
use crate::app::recovery::{RestoreOutcome, RestoredResource, StagedRestore};
use crate::app::window_layout::{PlannedTab, WindowLayout};
use crate::app::workbench::ArrangedTab;
use knot_protocol::WindowTarget;
use knot_protocol::declarations::HostError as _;

/// One document presented in a window leaving its current window, with the
/// capture that retains its text when its final view is removed.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub(crate) struct SuspendedDocument {
    pub(crate) document: String,
    pub(crate) capture: Option<String>,
}

/// One document reference of a destination window.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub(crate) struct SessionEntry {
    pub(crate) uri: Option<String>,
    pub(crate) document: Option<String>,
    pub(crate) capture: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub(crate) struct DestinationWindow {
    pub(crate) roots: Vec<String>,
    pub(crate) entries: Vec<SessionEntry>,
    #[serde(default, deserialize_with = "index")]
    pub(crate) selected: Option<usize>,
    /// A captured [`WindowLayout`]; decoded at admission and ignored when its
    /// version or shape is unsupported.
    #[serde(default)]
    pub(crate) layout: Option<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub(crate) struct ReplaceWindowsRequest {
    pub(crate) suspend: Vec<SuspendedDocument>,
    pub(crate) windows: Vec<DestinationWindow>,
    #[serde(default)]
    pub(crate) release: Vec<String>,
    #[serde(default, deserialize_with = "index")]
    pub(crate) focus: Option<usize>,
    /// Native startup restoration drops roots that no longer exist instead of
    /// rejecting every window.
    #[serde(skip)]
    pub(crate) drop_missing_roots: bool,
}

/// Transported JSON numbers are doubles; the facade validates them as
/// nonnegative safe integers.
fn index<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<usize>, D::Error> {
    use serde::Deserialize;
    Ok(Option::<f64>::deserialize(deserializer)?.map(|value| value as usize))
}

/// How one destination entry was resolved.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum EntryOutcome {
    /// A live document already held the identity or resource and was presented.
    Live { document: String },
    /// The entry's capture was restored as a new live document.
    Restored {
        document: String,
        resource: &'static str,
    },
    /// The entry's file was opened.
    Opened { document: String },
    /// The clean file or untitled document no longer exists; nothing was presented.
    Missing,
    /// Staging this entry failed; it was skipped and the rest committed.
    Failed { code: &'static str, message: String },
}

/// Whether a destination window's layout was restored.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum LayoutOutcome {
    Applied,
    /// An unsupported version or invalid shape; the entries were arranged as
    /// if no layout had been given.
    Ignored,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct ReplacedWindow {
    pub(crate) window: WindowTarget,
    pub(crate) entries: Vec<EntryOutcome>,
    /// `None` when the window had no layout.
    pub(crate) layout: Option<LayoutOutcome>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct ReplaceWindowsResult {
    pub(crate) windows: Vec<ReplacedWindow>,
    /// Whether every restored dirty document reached durable automatic
    /// protection before resolution.
    pub(crate) protected: bool,
}

/// An entry's staged content, read before the commit.
enum Staged {
    /// A live document matched at staging; the commit checks it again.
    Live,
    Restore(StagedRestore),
    Open(OpenResource),
    Missing,
    Failed(OpenError, String),
}

struct CapturedWindow {
    window: Entity<KnotWindow>,
}

impl CapturedWindow {
    fn is_live(&self, cx: &App) -> bool {
        cx.global::<ApplicationWindows>()
            .is_open(self.window.entity_id())
    }

    fn target(&self) -> WindowTarget {
        WindowTarget {
            window: window_id(self.window.entity_id()),
        }
    }
}

fn capture(window: &str, cx: &mut App) -> Result<CapturedWindow, AccessError> {
    let window = operations::capture_window(
        &WindowTarget {
            window: window.to_owned(),
        },
        cx,
    )?;
    Ok(CapturedWindow { window })
}

fn parse_uri(uri: &str) -> Result<super::super::resource::ResourceUri, OpenError> {
    super::super::resource::ResourceUri::parse(uri).map_err(|_| OpenError::InvalidUri)
}

/// Replace the document presentations of the given windows in one commit.
pub(crate) fn replace_windows(
    request: ReplaceWindowsRequest,
    owner: String,
    caller: Option<operations::OperationCaller>,
    completion: impl FnOnce(Result<ReplaceWindowsResult, ReplaceError>) + 'static,
    cx: &mut App,
) -> Result<(), ReplaceError> {
    if KnotWindow::protected_closure_is_active(cx) {
        return Err(ReplaceError::OperationInProgress);
    }
    let mut roots = Vec::new();
    for window in &request.windows {
        roots.push(
            window
                .roots
                .iter()
                .map(|uri| parse_uri(uri))
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    let mut named = HashSet::new();
    let mut released = Vec::new();
    for target in &request.release {
        if !named.insert(target.clone()) {
            return Err(AccessError::InvalidTarget.into());
        }
        released.push(capture(target, cx)?);
    }
    let layouts = request
        .windows
        .iter()
        .map(|window| window.layout.as_ref().map(WindowLayout::decode))
        .collect::<Vec<_>>();
    if request
        .focus
        .is_some_and(|focus| focus >= request.windows.len())
    {
        return Err(AccessError::InvalidTarget.into());
    }
    KnotWindow::set_protected_closure_active(true, cx);
    let providers = KnotWindow::filesystems(cx);
    let live = live_entries(&request, cx);
    cx.spawn(async move |cx| {
        let staged = stage(&request, roots, live, &owner, providers, cx).await;
        let committed = cx.update(|cx| {
            KnotWindow::set_protected_closure_active(false, cx);
            let (roots, entries) = staged?;
            commit(
                &request,
                &owner,
                caller.as_ref(),
                layouts,
                released,
                roots,
                entries,
                cx,
            )
        });
        let (result, restored) = match committed {
            Ok(committed) => committed,
            Err(error) => return completion(Err(error)),
        };
        // Restored dirty documents are durably protected before resolution so
        // the caller may release the captures they came from.
        let protected = if restored {
            cx.update(|cx| crate::app::recovery::drain(cx))
                .await
                .is_ok()
        } else {
            true
        };
        completion(Ok(ReplaceWindowsResult {
            protected,
            ..result
        }));
    })
    .detach();
    Ok(())
}

/// The live document an entry refers to, by identity or resource.
fn live_document(entry: &SessionEntry, cx: &App) -> Option<DocumentId> {
    let documents = KnotWindow::documents(cx);
    let documents = documents.read(cx);
    entry
        .document
        .as_deref()
        .and_then(|id| uuid::Uuid::parse_str(id).ok())
        .and_then(|id| {
            documents
                .document_by_identity(id)
                .map(|document| document.id())
        })
        .or_else(|| {
            entry
                .uri
                .as_deref()
                .and_then(|uri| parse_uri(uri).ok())
                .and_then(|uri| documents.document_for_resource(&uri))
        })
}

fn live_entries(request: &ReplaceWindowsRequest, cx: &App) -> Vec<Vec<bool>> {
    request
        .windows
        .iter()
        .map(|window| {
            window
                .entries
                .iter()
                .map(|entry| live_document(entry, cx).is_some())
                .collect()
        })
        .collect()
}

type StagedWindows = (
    Vec<Vec<super::super::resource::ResourceUri>>,
    Vec<Vec<Staged>>,
);

async fn stage(
    request: &ReplaceWindowsRequest,
    roots: Vec<Vec<super::super::resource::ResourceUri>>,
    live: Vec<Vec<bool>>,
    owner: &str,
    providers: Arc<FileSystemProviderRegistry>,
    cx: &mut AsyncApp,
) -> Result<StagedWindows, ReplaceError> {
    let mut validated = Vec::new();
    for window in roots {
        let mut directories = Vec::new();
        for uri in window {
            match super::super::open::load_resource_kind(
                providers.clone(),
                uri,
                Some(ResourceKind::Directory),
            )
            .await
            {
                Ok(OpenResource::Directory(uri)) => directories.push(uri),
                _ if request.drop_missing_roots => {}
                Ok(_) => return Err(OpenError::ResourceWrongKind.into()),
                Err(error) => return Err(operations::resource_error(error).into()),
            }
        }
        validated.push(directories);
    }
    let mut staged = Vec::new();
    for (window, live) in request.windows.iter().zip(live) {
        let mut entries = Vec::new();
        for (entry, live) in window.entries.iter().zip(live) {
            entries.push(if live {
                Staged::Live
            } else {
                stage_entry(entry, owner, providers.clone(), cx).await
            });
        }
        staged.push(entries);
    }
    Ok((validated, staged))
}

async fn stage_entry(
    entry: &SessionEntry,
    owner: &str,
    providers: Arc<FileSystemProviderRegistry>,
    cx: &mut AsyncApp,
) -> Staged {
    use crate::app::recovery::RestoreError;
    if let Some(capture) = &entry.capture {
        let restore = cx.update(|cx| {
            crate::app::recovery::stage_retained(
                owner.to_owned(),
                capture.clone(),
                providers.clone(),
                cx,
            )
        });
        return match restore.await {
            Ok(staged) => Staged::Restore(staged),
            Err(RestoreError::Unavailable) => Staged::Failed(
                OpenError::DocumentNotFound,
                "the retained capture is no longer available".into(),
            ),
            Err(RestoreError::Resource(error)) => {
                let message = error.to_string();
                Staged::Failed(operations::resource_error(error), message)
            }
            Err(RestoreError::Store(message)) => {
                Staged::Failed(OpenError::ProviderFailure, message)
            }
        };
    }
    let Some(uri) = &entry.uri else {
        return Staged::Missing;
    };
    let uri = match parse_uri(uri) {
        Ok(uri) => uri,
        Err(error) => return Staged::Failed(error, format!("invalid URI {uri}")),
    };
    match super::super::open::load_resource_kind(providers, uri, Some(ResourceKind::File)).await {
        Ok(OpenResource::Missing(_)) => Staged::Missing,
        Ok(resource) => Staged::Open(resource),
        Err(error) => {
            let message = error.to_string();
            Staged::Failed(operations::resource_error(error), message)
        }
    }
}

fn source_documents(sources: &[&CapturedWindow], cx: &App) -> Vec<DocumentId> {
    let mut documents = Vec::new();
    for window in sources {
        for pane in window.window.read(cx).workbench.read(cx).panes() {
            for tab in pane.tabs() {
                if let Some(document) = tab.document_id()
                    && !documents.contains(&document)
                {
                    documents.push(document);
                }
            }
        }
    }
    documents
}

fn source_view_count(sources: &[&CapturedWindow], document: DocumentId, cx: &App) -> usize {
    sources
        .iter()
        .map(|window| {
            window
                .window
                .read(cx)
                .workbench
                .read(cx)
                .view_count(document)
        })
        .sum()
}

/// Whether a document's text would be lost if it stopped being live.
fn needs_capture(document: &super::super::documents::Document, cx: &App) -> bool {
    document.is_dirty(cx)
        || (matches!(document.state(), DocumentState::Untitled { .. })
            && !document.model().read(cx).text().is_empty())
}

fn conflict(reason: &str) -> ReplaceError {
    ReplaceError::Conflict {
        reason: reason.to_owned(),
    }
}

#[allow(clippy::too_many_arguments)]
fn commit(
    request: &ReplaceWindowsRequest,
    owner: &str,
    caller: Option<&operations::OperationCaller>,
    layouts: Vec<Option<Option<WindowLayout>>>,
    released: Vec<CapturedWindow>,
    roots: Vec<Vec<super::super::resource::ResourceUri>>,
    staged: Vec<Vec<Staged>>,
    cx: &mut App,
) -> Result<(ReplaceWindowsResult, bool), ReplaceError> {
    if caller.is_some_and(|caller| !caller.is_live(cx)) {
        return Err(AccessError::Cancelled.into());
    }
    let sources = released.iter().collect::<Vec<_>>();
    if sources.iter().any(|window| !window.is_live(cx)) {
        return Err(AccessError::InvalidTarget.into());
    }
    let documents = KnotWindow::documents(cx);
    let presented = source_documents(&sources, cx);
    let identities = presented
        .iter()
        .filter_map(|document| documents.read(cx).get(*document))
        .map(|document| document.identity().to_string())
        .collect::<HashSet<_>>();
    let suspended = request
        .suspend
        .iter()
        .map(|document| document.document.clone())
        .collect::<HashSet<_>>();
    if identities != suspended || suspended.len() != request.suspend.len() {
        return Err(conflict("the windows' documents changed"));
    }
    // Entries that present a live document keep it live, so it never needs a
    // capture even when its source views are removed.
    let kept = request
        .windows
        .iter()
        .flat_map(|window| &window.entries)
        .filter_map(|entry| live_document(entry, cx))
        .collect::<HashSet<_>>();
    let workbenches = cx.global::<ApplicationWindows>();
    for document in &presented {
        let total = workbenches.view_count(*document, cx);
        if kept.contains(document) || source_view_count(&sources, *document, cx) < total {
            continue;
        }
        let Some(state) = documents.read(cx).get(*document) else {
            continue;
        };
        if !needs_capture(state, cx) {
            continue;
        }
        let identity = state.identity();
        let revision = state.model().read(cx).revision();
        let retained = request
            .suspend
            .iter()
            .find(|suspended| suspended.document == identity.to_string())
            .and_then(|suspended| suspended.capture.as_deref())
            .is_some_and(|capture| {
                crate::app::recovery::captures_revision(owner, capture, identity, revision, cx)
            });
        if !retained {
            return Err(conflict("a document changed after it was retained"));
        }
    }

    // Every destination window is created before anything changes, so a
    // failed creation leaves the source windows intact.
    let mut destinations = Vec::new();
    for layout in &layouts {
        let geometry = layout
            .as_ref()
            .and_then(|layout| layout.as_ref())
            .and_then(|layout| layout.geometry.as_ref());
        match launch::open_blank_window(geometry, cx) {
            Ok(window) => destinations.push(CapturedWindow { window }),
            Err(_) => {
                for window in destinations {
                    window.window.update(cx, |window, cx| {
                        let _ = window.close_window(cx);
                    });
                }
                return Err(AccessError::InvalidTarget.into());
            }
        }
    }

    // Released windows close as any window does, stopping their terminals.
    for window in &released {
        let terminals = window.window.update(cx, |window, cx| {
            window.next_open_generation();
            window
                .workbench
                .update(cx, |workbench, _| workbench.remove_document_tabs());
            window
                .workbench
                .read(cx)
                .tab_snapshots()
                .into_iter()
                .filter_map(|tab| match tab.surface {
                    TabSurfaceId::Terminal(id) => Some(id),
                    _ => None,
                })
                .collect::<Vec<_>>()
        });
        KnotWindow::close_terminal_ids(terminals, cx);
        window.window.update(cx, |window, cx| {
            let _ = window.close_window(cx);
        });
    }

    let mut restored = false;
    let mut outcomes = Vec::new();
    for (((window, (destination, roots)), staged), layout) in destinations
        .iter()
        .zip(request.windows.iter().zip(roots))
        .zip(staged)
        .zip(layouts)
    {
        let mut entries = Vec::new();
        let mut resolved = Vec::new();
        for (entry, staged) in destination.entries.iter().zip(staged) {
            let (outcome, document) = resolve(entry, staged, &mut restored, cx);
            entries.push(outcome);
            resolved.push(document);
        }
        let outcome = window.window.update(cx, |window, cx| {
            window.replace_workspace_roots(roots, cx);
            let outcome = match &layout {
                Some(Some(layout)) => {
                    window.apply_layout(layout, &destination.entries, &resolved, cx);
                    Some(LayoutOutcome::Applied)
                }
                Some(None) => Some(LayoutOutcome::Ignored),
                None => None,
            };
            // Entries the layout does not place still present in the center,
            // so restored text is never hidden.
            let mut tabs = Vec::new();
            for document in resolved {
                tabs.push(document.map(|document| window.present_document(document, cx)));
            }
            if outcome != Some(LayoutOutcome::Applied) {
                let selected = destination
                    .selected
                    .and_then(|index| tabs.get(index).copied().flatten())
                    .or_else(|| tabs.iter().flatten().next().copied());
                if let Some((pane, tab)) = selected {
                    window
                        .workbench
                        .update(cx, |workbench, _| workbench.activate_tab(pane, tab));
                }
            }
            cx.notify();
            outcome
        });
        outcomes.push(ReplacedWindow {
            window: window.target(),
            entries,
            layout: outcome,
        });
    }

    let workbenches = cx.global::<ApplicationWindows>();
    let unpresented = presented
        .into_iter()
        .filter(|document| workbenches.view_count(*document, cx) == 0)
        .collect::<Vec<_>>();
    documents.update(cx, |documents, cx| {
        for document in unpresented {
            documents.remove(document, cx);
        }
    });

    for (index, window) in destinations.iter().enumerate() {
        let focused = request.focus == Some(index);
        if focused {
            window.window.update(cx, |window, cx| {
                window.activate_window(cx);
                window.focus_active_surface(cx);
            });
        }
    }
    Ok((
        ReplaceWindowsResult {
            windows: outcomes,
            protected: true,
        },
        restored,
    ))
}

/// Resolve one staged entry into its outcome and the document to present.
fn resolve(
    entry: &SessionEntry,
    staged: Staged,
    restored: &mut bool,
    cx: &mut App,
) -> (EntryOutcome, Option<DocumentId>) {
    let identity = |document: DocumentId, cx: &App| {
        KnotWindow::documents(cx)
            .read(cx)
            .get(document)
            .map(|document| document.identity().to_string())
            .unwrap_or_default()
    };
    // One source of truth per file: a live document always wins over staged
    // content, including documents restored by hot exit or open elsewhere.
    if let Some(document) = live_document(entry, cx) {
        let outcome = EntryOutcome::Live {
            document: identity(document, cx),
        };
        return (outcome, Some(document));
    }
    match staged {
        Staged::Live => (
            EntryOutcome::Failed {
                code: "DocumentNotFound",
                message: "the document closed while the window was opening".into(),
            },
            None,
        ),
        Staged::Restore(staged) => match crate::app::recovery::commit_staged(staged, cx) {
            Ok(RestoreOutcome::Restored { document, resource }) => {
                *restored = true;
                let resource = match resource {
                    RestoredResource::Untitled => "untitled",
                    RestoredResource::Unchanged => "unchanged",
                    RestoredResource::Missing => "missing",
                    RestoredResource::Changed => "changed",
                };
                (
                    EntryOutcome::Restored {
                        document: identity(document, cx),
                        resource,
                    },
                    Some(document),
                )
            }
            Ok(
                RestoreOutcome::AlreadyOpen { document }
                | RestoreOutcome::Preserved {
                    owner: document, ..
                },
            ) => (
                EntryOutcome::Live {
                    document: identity(document, cx),
                },
                Some(document),
            ),
            Err(error) => (
                EntryOutcome::Failed {
                    code: "RecoveryUnavailable",
                    message: error.to_string(),
                },
                None,
            ),
        },
        Staged::Open(OpenResource::File { uri, text, version }) => {
            let documents = KnotWindow::documents(cx);
            let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
            let document = documents.update(cx, |documents, cx| {
                documents.create_persisted(resource_title(&uri), model, uri, 0, version, cx)
            });
            (
                EntryOutcome::Opened {
                    document: identity(document, cx),
                },
                Some(document),
            )
        }
        Staged::Open(_) | Staged::Missing => (EntryOutcome::Missing, None),
        Staged::Failed(error, message) => (
            EntryOutcome::Failed {
                code: error.code(),
                message,
            },
            None,
        ),
    }
}

impl KnotWindow {
    /// Capture the window's layout with the geometry of `native_window`, the
    /// window it is shown in.
    pub(crate) fn capture_layout(&self, window: Option<&Window>, cx: &App) -> WindowLayout {
        WindowLayout::capture(
            self.workbench.read(cx),
            window.map(|window| window_geometry(window, cx)),
            Self::documents(cx).read(cx),
            &|id| Self::terminal_facts(id, cx),
            cx,
        )
    }

    /// Capture `window`'s layout with its window's geometry.
    pub(crate) fn capture_attached_layout(window: &Entity<Self>, cx: &mut App) -> WindowLayout {
        let geometry = native_window(window.entity_id(), cx).and_then(|window| {
            window
                .update(cx, |_, native_window, cx| {
                    window_geometry(native_window, cx)
                })
                .ok()
        });
        let window = window.read(cx);
        WindowLayout::capture(
            window.workbench.read(cx),
            geometry,
            Self::documents(cx).read(cx),
            &|id| Self::terminal_facts(id, cx),
            cx,
        )
    }

    /// Arrange this fresh window from a layout. Document tabs resolve to the
    /// window's entry with the same document identity, else the same URI;
    /// each tab kind is then recreated by its own step. A recorded explicit
    /// language applies unless the live document already has one. Never
    /// publishes the tool-only default.
    pub(super) fn apply_layout(
        &mut self,
        layout: &WindowLayout,
        entries: &[SessionEntry],
        resolved: &[Option<DocumentId>],
        cx: &mut Context<Self>,
    ) {
        let normalized = |uri: &str| parse_uri(uri).ok().map(|uri| uri.to_string());
        let resolve = |document: Option<&str>, uri: Option<&str>| {
            let candidates = entries.iter().zip(resolved);
            document
                .and_then(|document| {
                    candidates
                        .clone()
                        .find(|(entry, _)| entry.document.as_deref() == Some(document))
                        .and_then(|(_, resolved)| *resolved)
                })
                .or_else(|| {
                    let uri = normalized(uri?)?;
                    candidates
                        .clone()
                        .find(|(entry, _)| {
                            entry.uri.as_deref().and_then(normalized).as_ref() == Some(&uri)
                        })
                        .and_then(|(_, resolved)| *resolved)
                })
        };
        let plan = {
            let workbench = self.workbench.read(cx);
            layout.plan(resolve, |tool| {
                let id = workbench.tool_by_stable_id(tool)?;
                Some((id, workbench.tool(id)?.kind()))
            })
        };
        let documents = Self::documents(cx);
        let mut languages_changed = false;
        let arrangement = {
            plan.map(&mut |tab| match tab {
                PlannedTab::Document {
                    document,
                    view,
                    language,
                } => {
                    let (model, uri) = {
                        let live = documents
                            .read(cx)
                            .get(document)
                            .expect("resolved documents are live");
                        (live.model().clone(), live.resource_uri().cloned())
                    };
                    if let Some(language) = language
                        && !model.read(cx).language_is_explicit()
                    {
                        crate::app::languages::set_document_language(
                            &model,
                            uri.as_ref(),
                            Some(language),
                            cx,
                        );
                        languages_changed = true;
                    }
                    ArrangedTab::Document {
                        document,
                        model,
                        view,
                    }
                }
                PlannedTab::Terminal { directory, name } => {
                    let (id, view) = match directory.filter(|directory| directory.is_dir()) {
                        Some(directory) => self.create_terminal_in(Some(directory), cx),
                        None => self.create_terminal(cx),
                    };
                    if let Some(name) = name {
                        Self::set_terminal_name(id, name, cx);
                    }
                    ArrangedTab::Terminal(id, Some(view))
                }
            })
        };
        self.workbench
            .update(cx, |workbench, cx| workbench.arrange(arrangement, cx));
        if languages_changed {
            crate::app::application_observation::changed(cx);
        }
    }

    /// Present a document in this window's center, reusing an existing tab.
    pub(super) fn present_document(
        &mut self,
        document: DocumentId,
        cx: &mut Context<Self>,
    ) -> (PaneId, TabId) {
        let existing = self.workbench.read(cx).panes().iter().find_map(|pane| {
            pane.tabs()
                .iter()
                .find(|tab| tab.document_id() == Some(document))
                .map(|tab| (pane.id(), tab.id()))
        });
        if let Some(existing) = existing {
            return existing;
        }
        let model = Self::documents(cx)
            .read(cx)
            .get(document)
            .expect("presented documents are live")
            .model()
            .clone();
        self.workbench.update(cx, |workbench, cx| {
            workbench.open_document_in_center(document, model, cx)
        })
    }
}

/// Restore the recorded windows at startup: a replacement with no
/// sources whose entries are the layouts' document tabs. Documents resolve live
/// by identity first, so restored recovery documents are presented, then by
/// opening their file; untitled documents nobody recovered are pruned.
pub(crate) fn restore_windows(
    record: crate::app::window_record::WindowRecord,
    completion: impl FnOnce(Result<ReplaceWindowsResult, ReplaceError>) + 'static,
    cx: &mut App,
) -> Result<(), ReplaceError> {
    let windows = record
        .windows
        .into_iter()
        .map(|window| DestinationWindow {
            entries: window
                .layout
                .documents()
                .into_iter()
                .map(|(document, uri)| SessionEntry {
                    uri,
                    document,
                    capture: None,
                })
                .collect(),
            roots: window.roots,
            selected: None,
            layout: Some(serde_json::to_value(window.layout).expect("layouts serialize")),
        })
        .collect::<Vec<_>>();
    let focus = record.active.filter(|active| *active < windows.len());
    replace_windows(
        ReplaceWindowsRequest {
            suspend: Vec::new(),
            windows,
            release: Vec::new(),
            focus,
            drop_missing_roots: true,
        },
        String::new(),
        None,
        completion,
        cx,
    )
}

/// Open a blank window, as New Blank Window does.
pub(crate) fn open_window(cx: &mut App) -> WindowTarget {
    let window = launch::open_product_window_with(None, None, cx);
    WindowTarget {
        window: window_id(window.entity_id()),
    }
}

/// Remove a window from `open_window` whose roots could not be applied.
pub(crate) fn discard_window(target: &WindowTarget, cx: &mut App) {
    if let Ok(window) = operations::capture_window(target, cx) {
        window.update(cx, |window, cx| {
            let _ = window.close_window(cx);
        });
    }
}

/// Capture a window's layout.
pub(crate) fn capture_layout(
    target: &WindowTarget,
    cx: &mut App,
) -> Result<WindowLayout, AccessError> {
    let window = operations::capture_window(target, cx)?;
    Ok(KnotWindow::capture_attached_layout(&window, cx))
}

/// Activate a window and focus its active surface.
pub(crate) fn focus_window(target: &WindowTarget, cx: &mut App) -> Result<(), AccessError> {
    let window = operations::capture_window(target, cx)?;
    window.update(cx, |window, cx| {
        window.activate_window(cx);
        window.focus_active_surface(cx);
    });
    Ok(())
}

/// Set or clear the title prefix `lifecycle` shows in `target`.
pub(crate) fn set_window_title(
    target: &WindowTarget,
    extension: knot_protocol::ExtensionId,
    lifecycle: knot_protocol::ExtensionLifecycleId,
    text: Option<String>,
    cx: &mut App,
) -> Result<(), AccessError> {
    operations::capture_window(target, cx)?;
    // The window observes the titles and only redraws, so extensions that
    // observe the window hear nothing.
    cx.default_global::<crate::app::window_titles::ApplicationWindowTitles>()
        .0
        .set(extension, lifecycle, &target.window, text);
    Ok(())
}

/// Set or clear the toolbar accent color key `lifecycle` gives `target`.
pub(crate) fn set_window_accent(
    target: &WindowTarget,
    extension: knot_protocol::ExtensionId,
    lifecycle: knot_protocol::ExtensionLifecycleId,
    key: Option<String>,
    cx: &mut App,
) -> Result<(), AccessError> {
    operations::capture_window(target, cx)?;
    cx.default_global::<crate::app::window_titles::ApplicationWindowTitles>()
        .0
        .set_accent(extension, lifecycle, &target.window, key);
    Ok(())
}

/// The bounds, state, and display of `window`, as a layout records them.
fn window_geometry(window: &Window, cx: &App) -> crate::app::window_layout::WindowGeometry {
    use crate::app::window_layout::{WindowGeometry, WindowState};
    let (state, bounds) = match window.window_bounds() {
        WindowBounds::Windowed(bounds) => (WindowState::Windowed, bounds),
        WindowBounds::Maximized(bounds) => (WindowState::Maximized, bounds),
        WindowBounds::Fullscreen(bounds) => (WindowState::Fullscreen, bounds),
    };
    WindowGeometry {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
        state,
        display: window
            .display(cx)
            .and_then(|display| display.uuid().ok())
            .map(|uuid| uuid.to_string()),
    }
}
