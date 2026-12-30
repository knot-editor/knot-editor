//! Declared application capabilities and their foreground access context.
//!
//! A `host_operation` attribute pairs the async function's owned context,
//! arguments, semantic success and error types, and automatically links its
//! descriptor. Implement `HostArguments` using recognized fields from
//! `ArgumentReader`; implement `HostSuccess` for the result representation. Reuse
//! shared payloads and compose local errors with `HostError`'s transparent form.
//! Every public failure variant declares an explicit stable code and diagnostic
//! message; named fields become structured details.
//!
//! Access models only through short foreground closures returning owned values.
//! Retain captured authority across native awaits and revalidate it before commit.
//! Keep V8 conversion in the host adapters and update the checked TypeScript
//! facade/declarations when exposing or changing a public capability.
use super::*;
use crate::app::extensions::storage::{OwnerStorage, StorageError};
use gpui::WeakEntity;

use super::composites::Surface;
use crate::app::commands::catalog::CommandMetadata;
use crate::app::commands::extension::CommandError;
use crate::app::commands::keymaps::{
    ApplicationKeymapPresets, KeymapPreset, KeymapPresetInfo, PresetOwner,
};
use crate::app::composite_view::ScrollLink;
pub(crate) use crate::app::extensions::buffers::BufferError;
use crate::app::extensions::semantics::{SemanticError, ViewPresentation};
use crate::app::icons::{ApplicationIcons, glyph_exists, refresh_icons};
use crate::app::languages::{
    LanguageDefinition, LanguageQueries,
    editing::{BracketPair, CommentTokens, EditingDefinition},
};
use crate::app::menus::{ApplicationMenus, MenuItem, MenuLocation, MenuOwner};
use crate::app::picker::{PickerHighlight, PickerRequest};
use crate::app::product::PickerScope;
use crate::app::resource_decorations::{
    ApplicationResourceDecorations, Decoration, DecorationOwner,
};
use crate::app::settings::{
    ApplicationSettings, SettingDefinition, SettingOwner, SettingType, SettingsError, SettingsScope,
};
use crate::app::status_bar::{ApplicationStatusBar, StatusItem, StatusOwner};
use crate::app::syntax::{SyntaxLanguageError, SyntaxQuery};
use crate::app::theme::ColorDefinition;
use crate::app::themes::{ApplicationThemes, ThemeDefinition, ThemeInfo, ThemeOwner};
use crate::app::transient::{InputSpec, PromptText, TransientOutcome, TransientOwner};
use crate::app::view_layout::ToolbarButton;
use knot_model::commands::condition::Condition;
use knot_model::icons::{IconAssociation, IconDefinition, IconOwner, IconSpec};
pub(crate) use knot_protocol::KeybindingArguments;
use knot_protocol::LanguageInfo;
use knot_protocol::SettingsSubscriptionId;
use knot_protocol::arguments::{
    ArgumentValue, Change, Count, NamedTypes, ValueReader, check_not_empty,
};
use knot_protocol::{
    BufferHandle, BufferSubscriptionId, ByteRange, DiffHunk, DiffResult, EditorContribution,
    FindResult, LineRange, ReplaceResult, TextEdit, TextSnapshot, WordKind, WordSegment,
};
use knot_protocol::{
    Command, CommandInvokeDispatch, CommandName, CommandOutcome, CommandRegistrationId,
};
use knot_protocol::{
    ConfirmationResult, FolderPickerResult, InputResult, PickerItem, PickerResult, PickerRow,
    PickerSection, PickerTab, TreeAction, TreeProviderRegistrationId,
};

mod appearance;
mod buffers;
mod chrome;
mod commands;
mod contracts;
mod documents;
mod editor;
mod files;
mod languages;
mod process;
mod settings;
mod storage;
pub(crate) mod text_search;
mod transient;
mod views;
mod web;
pub(crate) use buffers::*;
pub(crate) use commands::*;
pub(crate) use contracts::*;
pub(crate) use documents::*;
pub(crate) use editor::*;
pub(crate) use files::*;
use knot_protocol::declarations::{
    ArgumentReader, DecodeError, EncodedValue, HostArguments, HostError, HostSuccess, encode_json,
    host_operation,
};
pub(crate) use settings::*;
pub(crate) use storage::*;
pub(crate) use transient::*;
pub(crate) use views::*;

#[derive(Clone)]
pub(crate) struct HostContext {
    host: WeakEntity<ProductExtensionHost>,
    application: gpui::AsyncApp,
    request: knot_protocol::RequestContext,
}

impl HostContext {
    pub(crate) fn new(
        request: knot_protocol::RequestContext,
        cx: &mut Context<ProductExtensionHost>,
    ) -> Self {
        Self {
            host: cx.entity().downgrade(),
            application: cx.to_async(),
            request,
        }
    }

    fn foreground<R: 'static>(
        &self,
        access: impl FnOnce(&mut ProductExtensionHost, &mut Context<ProductExtensionHost>) -> R,
    ) -> Result<R, AccessError> {
        self.host
            .update(&mut self.application.clone(), |host, cx| {
                if !host.operation_is_live(
                    ExtensionKey::new(self.request.extension, self.request.lifecycle),
                    self.request.invocation,
                ) {
                    return Err(AccessError::Cancelled);
                }
                let result = access(host, cx);
                host.drain_command_events(cx);
                Ok(result)
            })
            .map_err(|_| AccessError::Cancelled)?
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, HostError)]
pub(crate) enum AccessError {
    #[error(code = "Cancelled", message = "Cancelled")]
    Cancelled,
    #[error(code = "InvalidTarget", message = "InvalidTarget")]
    InvalidTarget,
    #[error(code = "ContextUnavailable", message = "ContextUnavailable")]
    ContextUnavailable,
    /// Raised by the JavaScript ownership objects themselves; native handlers
    /// never construct it, but it is part of the declared public codes.
    #[allow(dead_code)]
    #[error(code = "OwnershipDisposed", message = "OwnershipDisposed")]
    OwnershipDisposed,
}

/// Failures of an extension transient interaction.
#[derive(Clone, Copy, Debug, Eq, PartialEq, HostError)]
pub(crate) enum TransientError {
    #[error(code = "OperationInProgress", message = "OperationInProgress")]
    OperationInProgress,
    #[error(code = "ContextUnavailable", message = "ContextUnavailable")]
    ContextUnavailable,
    #[error(code = "InvalidTarget", message = "InvalidTarget")]
    InvalidTarget,
    #[error(code = "Cancelled", message = "Cancelled")]
    Cancelled,
}

impl From<AccessError> for TransientError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::Cancelled | AccessError::OwnershipDisposed => Self::Cancelled,
            AccessError::InvalidTarget => Self::InvalidTarget,
            AccessError::ContextUnavailable => Self::ContextUnavailable,
        }
    }
}

/// Failures of the `workspaces.pickFolder` interaction and its path validation.
#[derive(Debug, HostError)]
pub(crate) enum FolderPickerError {
    #[error(transparent)]
    Transient(TransientError),
    #[error(transparent)]
    Workspace(WorkspaceError),
    #[error(
        code = "ProviderFailure",
        message = "the folder dialog failed: {message}"
    )]
    Dialog { message: String },
}

impl From<TransientError> for FolderPickerError {
    fn from(error: TransientError) -> Self {
        Self::Transient(error)
    }
}

impl From<AccessError> for FolderPickerError {
    fn from(error: AccessError) -> Self {
        Self::Transient(error.into())
    }
}

impl From<WorkspaceError> for FolderPickerError {
    fn from(error: WorkspaceError) -> Self {
        Self::Workspace(error)
    }
}

impl From<OpenError> for FolderPickerError {
    fn from(error: OpenError) -> Self {
        Self::Workspace(error.into())
    }
}

#[derive(Debug, HostError)]
pub(crate) enum OpenError {
    #[error(transparent)]
    Access(AccessError),
    #[error(code = "InvalidUri", message = "InvalidUri")]
    InvalidUri,
    /// Running a command needs the `process` entitlement.
    #[error(code = "EntitlementNotDeclared", message = "EntitlementNotDeclared")]
    EntitlementNotDeclared,
    #[error(code = "InvalidUtf8", message = "InvalidUtf8")]
    InvalidUtf8,
    #[error(code = "ResourceNotFound", message = "ResourceNotFound")]
    ResourceNotFound,
    #[error(code = "ResourceWrongKind", message = "ResourceWrongKind")]
    ResourceWrongKind,
    #[error(code = "ResourceAlreadyExists", message = "ResourceAlreadyExists")]
    ResourceAlreadyExists,
    #[error(code = "ProviderFailure", message = "ProviderFailure")]
    ProviderFailure,
    #[error(code = "BufferClosed", message = "BufferClosed")]
    BufferClosed,
    #[error(code = "DocumentNotFound", message = "DocumentNotFound")]
    DocumentNotFound,
    /// The change would drop the final view of a document with unsaved
    /// changes.
    #[error(code = "DocumentUnsaved", message = "DocumentUnsaved")]
    DocumentUnsaved,
    /// The layout names a web view its package ended, or another package's.
    #[error(code = "WebViewClosed", message = "WebViewClosed")]
    WebViewClosed,
    /// The layout would show a web view that another layout shows, or show
    /// one twice.
    #[error(code = "WebViewInUse", message = "WebViewInUse")]
    WebViewInUse,
}

impl From<AccessError> for OpenError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

#[cfg(test)]
mod tests {
    use super::chrome::{ClipboardArguments, write_clipboard};
    use super::*;
    use crate::test_support::settle;
    use gpui::TestAppContext;
    use knot_protocol::RequestId;

    #[test]
    fn setting_values_restore_integers_from_javascript_doubles() {
        use knot_protocol::CommandArgumentValue as Js;
        let value = Js::Object(
            [
                ("integer".into(), Js::Number(4.0)),
                ("fraction".into(), Js::Number(4.5)),
                ("unsafe".into(), Js::Number(1e17)),
                ("list".into(), Js::Array(vec![Js::Number(-2.0)])),
            ]
            .into(),
        );
        let value = setting_value(value);
        assert!(value["integer"].is_i64());
        assert!(value["list"][0].is_i64());
        assert!(value["fraction"].is_f64());
        assert!(value["unsafe"].is_f64());
    }

    #[gpui::test]
    async fn immediate_handler_commits_and_rejects_a_disposed_context(cx: &mut TestAppContext) {
        let key = ExtensionKey::new(ExtensionId::new(702), ExtensionLifecycleId::new(1));
        let (host, context) = cx.update(|cx| {
            let commands = cx.new(crate::app::commands::dispatch::ProductCommandDispatcher::new);
            cx.set_global(ApplicationProductCommands(commands));
            let host = install(cx);
            let context = host.update(cx, |host, cx| {
                host.load(key, ExtensionConfig::default()).unwrap();
                HostContext::new(
                    knot_protocol::RequestContext {
                        extension: key.extension,
                        lifecycle: key.lifecycle,
                        id: RequestId::new(1),
                        invocation: None,
                    },
                    cx,
                )
            });
            (host, context)
        });
        write_clipboard(
            context.clone(),
            ClipboardArguments {
                text: "application".into(),
            },
        )
        .await
        .unwrap();
        cx.update(|cx| {
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().unwrap(),
                "application"
            );
            host.update(cx, |host, cx| host.unload(key, cx).unwrap());
        });
        let result = write_clipboard(
            context,
            ClipboardArguments {
                text: "late".into(),
            },
        )
        .await;
        assert!(matches!(result, Err(AccessError::Cancelled)));
        cx.update(|cx| {
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().unwrap(),
                "application"
            )
        });
    }
    fn storage_context(
        root: &std::path::Path,
        cx: &mut TestAppContext,
    ) -> (Entity<ProductExtensionHost>, HostContext, ExtensionKey) {
        let key = ExtensionKey::new(ExtensionId::new(703), ExtensionLifecycleId::new(1));
        cx.update(|cx| {
            let commands = cx.new(crate::app::commands::dispatch::ProductCommandDispatcher::new);
            cx.set_global(ApplicationProductCommands(commands));
            let host = install(cx);
            let context = host.update(cx, |host, cx| {
                host.load(key, ExtensionConfig::default()).unwrap();
                host.set_test_storage_root(root.to_owned(), cx);
                host.storage_owners.insert(
                    key,
                    crate::app::extensions::storage::StorageOwner::personal_config(),
                );
                HostContext::new(
                    knot_protocol::RequestContext {
                        extension: key.extension,
                        lifecycle: key.lifecycle,
                        id: RequestId::new(1),
                        invocation: None,
                    },
                    cx,
                )
            });
            (host, context, key)
        })
    }

    #[gpui::test]
    async fn retained_captures_survive_unload_and_the_unloaded_lifecycle_loses_access(
        cx: &mut TestAppContext,
    ) {
        use crate::app::{
            documents::{ApplicationDocuments, DocumentCollection},
            model::{Buffer, BufferModel},
            recovery::{ApplicationRecovery, RecoveryService, RecoveryStore, SnapshotKind},
        };
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("recovery.sqlite3");
        let (host, context, key) = storage_context(root.path(), cx);
        let identity = cx.update(|cx| {
            let documents = cx.new(|_| DocumentCollection::new());
            cx.set_global(ApplicationDocuments(documents.clone()));
            cx.set_global(ApplicationRecovery(RecoveryService::new(
                RecoveryStore::open(path.clone(), cx.background_executor().clone()),
            )));
            let model = cx.new(|_| Buffer::new(BufferModel::from_text("kept")));
            documents.update(cx, |documents, cx| {
                let document = documents.create_untitled("Untitled", model, cx);
                documents.get(document).unwrap().identity().to_string()
            })
        });
        let lookup = DocumentLookup { id: identity };
        let capture = recovery_retain(context.clone(), lookup.clone())
            .await
            .unwrap();
        assert!(matches!(
            recovery_retain(
                context.clone(),
                DocumentLookup {
                    id: "missing".into()
                }
            )
            .await,
            Err(RecoveryError::Open(OpenError::DocumentNotFound))
        ));

        host.update(cx, |host, cx| host.unload(key, cx).unwrap());
        let cancelled = |result: Result<_, RecoveryError>| {
            matches!(
                result,
                Err(RecoveryError::Open(OpenError::Access(
                    AccessError::Cancelled
                )))
            )
        };
        assert!(cancelled(
            recovery_list(context.clone(), ()).await.map(|_| ())
        ));
        assert!(cancelled(
            recovery_retain(context.clone(), lookup).await.map(|_| ())
        ));
        assert!(cancelled(
            recovery_release(
                context,
                CaptureLookup {
                    id: capture.id.clone()
                }
            )
            .await
            .map(|_| ())
        ));

        // The capture is durable and owned by the canonical identity, not the lifecycle.
        let reopened = RecoveryStore::open(path, cx.background_executor.clone());
        let stored = reopened
            .snapshot(SnapshotKind::Retained, capture.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.owner.as_deref(), Some("personal-config"));
        assert_eq!(stored.text, "kept");
    }

    #[gpui::test]
    async fn unload_before_storage_starts_cancels_without_creating_a_database(
        cx: &mut TestAppContext,
    ) {
        let root = tempfile::tempdir().unwrap();
        let (host, context, key) = storage_context(root.path(), cx);
        let pending = context
            .records()
            .unwrap()
            .write("key".into(), serde_json::json!(1));
        host.update(cx, |host, cx| host.unload(key, cx).unwrap());
        assert!(matches!(pending.await, Err(StorageError::Cancelled)));
        assert!(!root.path().join("personal-config.sqlite3").exists());
    }

    #[gpui::test]
    async fn command_cancellation_invalidates_queued_storage(cx: &mut TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let (host, mut context, key) = storage_context(root.path(), cx);
        let invocation = host.update(cx, |host, _| {
            let registration = host
                .commands
                .register_command(
                    &context.request,
                    "storage-test".into(),
                    "Storage test".into(),
                )
                .unwrap();
            host.commands
                .enqueue_extension_root(
                    Command {
                        name: "storage-test".into(),
                        arguments: knot_protocol::CommandArgumentValue::Null,
                    },
                    CommandTarget {
                        registration,
                        extension: key.extension,
                        lifecycle: key.lifecycle,
                    },
                    None,
                )
                .id
        });
        context.request.invocation = Some(invocation);
        let pending = context
            .records()
            .unwrap()
            .write("key".into(), serde_json::json!(1));
        host.update(cx, |host, cx| {
            host.commands.cancel(invocation);
            host.drain_command_events(cx);
        });
        assert!(matches!(pending.await, Err(StorageError::Cancelled)));
        assert!(!root.path().join("personal-config.sqlite3").exists());
    }

    #[gpui::test]
    fn unload_during_storage_transaction_preserves_commit(cx: &mut TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let (host, context, key) = storage_context(root.path(), cx);
        host.update(cx, |host, _| {
            host.storage = Ok(crate::app::extensions::storage::ExtensionStorage::new(
                root.path().to_owned(),
                crate::app::extensions::storage::test_executor(),
            ));
        });
        let (started, ready) = std::sync::mpsc::channel();
        let (resume, gate) = std::sync::mpsc::channel();
        let pending = context.records().unwrap().write_with_gate(started, gate);
        ready
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        host.update(cx, |host, cx| host.unload(key, cx).unwrap());
        resume.send(()).unwrap();
        pollster::block_on(pending).unwrap();
        let drain = host.update(cx, |host, _| host.shutdown_storage().unwrap());
        pollster::block_on(drain);
        let reopened = crate::app::extensions::storage::ExtensionStorage::new(
            root.path().to_owned(),
            crate::app::extensions::storage::test_executor(),
        );
        assert_eq!(
            pollster::block_on(
                reopened
                    .for_owner(crate::app::extensions::storage::StorageOwner::personal_config())
                    .read("key".into())
            )
            .unwrap(),
            Some(serde_json::json!(42))
        );
        pollster::block_on(reopened.shutdown());
    }

    #[gpui::test]
    async fn shutdown_rejects_new_host_storage_requests(cx: &mut TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let (host, context, _) = storage_context(root.path(), cx);
        let pending = context
            .records()
            .unwrap()
            .write("key".into(), serde_json::json!(1));
        let drain = host.update(cx, |host, _| host.shutdown_storage().unwrap());
        assert!(matches!(
            storage_write(
                context,
                RecordWrite {
                    key: "late".into(),
                    value: serde_json::json!(2)
                }
            )
            .await,
            Err(RecordError::Access(AccessError::Cancelled))
        ));
        pending.await.unwrap();
        drain.await;
        assert!(host.update(cx, |host, _| host.shutdown_storage()).is_none());
    }

    #[gpui::test]
    fn product_quit_drains_storage_without_blocking_foreground(cx: &mut TestAppContext) {
        let root = tempfile::tempdir().unwrap();
        let (host, context, _) = storage_context(root.path(), cx);
        host.update(cx, |host, _| {
            host.storage = Ok(crate::app::extensions::storage::ExtensionStorage::new(
                root.path().to_owned(),
                crate::app::extensions::storage::test_executor(),
            ));
        });
        let (started, ready) = std::sync::mpsc::channel();
        let (resume, gate) = std::sync::mpsc::channel();
        let records = context.records().unwrap();
        let pending = records.write_with_gate(started, gate);
        ready
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        cx.update(quit_after_storage);
        cx.update(quit_after_storage);
        settle(cx);
        cx.update(|cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                "foreground remains responsive".into(),
            ))
        });
        assert!(cx.read(|cx| host.read(cx).storage_stopping));
        assert!(matches!(
            pollster::block_on(records.write("late".into(), serde_json::json!(1))),
            Err(StorageError::Cancelled)
        ));
        resume.send(()).unwrap();
        pollster::block_on(pending).unwrap();
        settle(cx);
    }
}
