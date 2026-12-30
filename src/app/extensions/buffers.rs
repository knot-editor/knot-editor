//! Foreground dispatch for extension buffer requests.
use std::collections::HashSet;

use gpui::{App, Entity};

use knot_model::buffer::FindError;
use knot_protocol::{
    BufferChange, BufferHandle, BufferSubscriptionId, ExtensionId, ExtensionLifecycleId,
    ReplaceResult, RequestContext, TextSnapshot, arguments::Count,
};

use crate::app::extensions::host::handlers::AccessError;
use knot_protocol::declarations::HostError;

use crate::app::model::{
    Buffer, BufferAccessError, BufferClosed, BufferModel, BufferRegistry,
    BufferSubscriptionRegistry, ContributionError, ContributionSource,
};

#[derive(Clone, Debug, Eq, PartialEq, HostError)]
pub(crate) enum BufferError {
    #[error(transparent)]
    Access(AccessError),
    #[error(code = "BufferClosed", message = "BufferClosed")]
    BufferClosed,
    #[error(code = "BufferReadOnly", message = "BufferReadOnly")]
    BufferReadOnly,
    #[error(code = "InvalidRange", message = "InvalidRange")]
    InvalidRange,
    #[error(code = "InvalidEditBatch", message = "InvalidEditBatch")]
    InvalidEditBatch,
    #[error(code = "RevisionConflict", message = "RevisionConflict")]
    RevisionConflict,
    #[error(code = "ContributionSetNotFound", message = "ContributionSetNotFound")]
    ContributionSetNotFound,
    #[error(
        code = "InvalidQuery",
        message = "invalid regular expression: {message}"
    )]
    InvalidQuery { message: String },
}

impl From<AccessError> for BufferError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

use crate::app::extensions::host::handlers::{
    BufferArguments, ContributionArguments, EditArguments, ReplaceArguments, SnapshotArguments,
    SubscriptionArguments,
};

/// One committed change routed to a lifecycle-owned JavaScript subscription.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BufferChangeDispatch {
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
    pub subscription: BufferSubscriptionId,
    pub change: BufferChange,
}

/// Foreground-owned buffer state exposed through the extension protocol.
///
/// Runtime scheduling and response transport remain outside this component.
/// The product host serves typed capabilities and enqueues each
/// [`BufferChangeDispatch`] as extension root work.
pub(crate) struct ExtensionBufferBridge {
    buffers: BufferRegistry,
    subscriptions: BufferSubscriptionRegistry,
    lifecycles: HashSet<(ExtensionId, ExtensionLifecycleId)>,
}

impl ExtensionBufferBridge {
    pub(crate) fn new() -> Self {
        Self {
            buffers: BufferRegistry::new(),
            subscriptions: BufferSubscriptionRegistry::new(),
            lifecycles: HashSet::new(),
        }
    }

    pub(crate) fn admit_lifecycle(
        &mut self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
    ) {
        self.lifecycles.insert((extension, lifecycle));
    }

    pub(crate) fn open_buffer(&mut self, model: &Entity<Buffer>) -> BufferHandle {
        self.buffers.open(model)
    }

    pub(crate) fn close_buffer(
        &mut self,
        buffer: BufferHandle,
        cx: &mut App,
    ) -> Result<(), BufferClosed> {
        self.buffers.close(buffer, cx)?;
        self.subscriptions.remove_buffer(buffer);
        Ok(())
    }

    /// Remove every foreground resource owned by one extension lifetime.
    pub(crate) fn remove_lifecycle(
        &mut self,
        extension: ExtensionId,
        lifecycle: ExtensionLifecycleId,
        cx: &mut App,
    ) {
        self.lifecycles.remove(&(extension, lifecycle));
        self.subscriptions.remove_lifecycle(extension, lifecycle);
        self.buffers
            .remove_contribution_lifecycle(extension, lifecycle, cx);
    }

    fn validate(
        &self,
        request: &RequestContext,
        is_cancelled: &mut impl FnMut() -> bool,
    ) -> Result<(), BufferError> {
        if !self
            .lifecycles
            .contains(&(request.extension, request.lifecycle))
            || is_cancelled()
        {
            Err(AccessError::Cancelled.into())
        } else {
            Ok(())
        }
    }

    pub(crate) fn snapshot(
        &mut self,
        request: &RequestContext,
        arguments: SnapshotArguments,
        mut cancelled: impl FnMut() -> bool,
        cx: &mut App,
    ) -> Result<TextSnapshot, BufferError> {
        self.validate(request, &mut cancelled)?;
        self.buffers
            .resolve(arguments.buffer, cx)
            .map_err(|_| BufferError::BufferClosed)?
            .read_with(cx, |model, _| model.snapshot(arguments.range))
            .map_err(map_buffer_error)
    }

    /// Read a buffer's model, as the line lookups answered by its line index do.
    pub(crate) fn read_model<T>(
        &mut self,
        request: &RequestContext,
        buffer: BufferHandle,
        mut cancelled: impl FnMut() -> bool,
        cx: &mut App,
        read: impl FnOnce(&BufferModel) -> Result<T, BufferError>,
    ) -> Result<T, BufferError> {
        self.validate(request, &mut cancelled)?;
        let model = self
            .buffers
            .resolve(buffer, cx)
            .map_err(|_| BufferError::BufferClosed)?;
        read(model.read(cx))
    }

    /// A buffer's entity, for a view that shows its lines.
    pub(crate) fn model(
        &mut self,
        request: &RequestContext,
        buffer: BufferHandle,
        mut cancelled: impl FnMut() -> bool,
        cx: &mut App,
    ) -> Result<Entity<Buffer>, BufferError> {
        self.validate(request, &mut cancelled)?;
        self.buffers
            .resolve(buffer, cx)
            .map_err(|_| BufferError::BufferClosed)
    }

    pub(crate) fn apply_edits(
        &mut self,
        request: &RequestContext,
        arguments: EditArguments,
        mut cancelled: impl FnMut() -> bool,
        cx: &mut App,
    ) -> Result<u64, BufferError> {
        self.validate(request, &mut cancelled)?;
        let model = self
            .buffers
            .resolve(arguments.buffer, cx)
            .map_err(|_| BufferError::BufferClosed)?;
        model.update(cx, |model, cx| {
            if cancelled() {
                return Err(AccessError::Cancelled.into());
            }
            if model
                .apply_edits(&arguments.edits, arguments.if_revision)
                .map_err(map_buffer_error)?
            {
                cx.notify();
            }
            Ok(model.revision())
        })
    }

    /// Replace the matches of a query as one commit; see
    /// [`BufferModel::find_and_replace`].
    pub(crate) fn replace_matches(
        &mut self,
        request: &RequestContext,
        arguments: ReplaceArguments,
        mut cancelled: impl FnMut() -> bool,
        cx: &mut App,
    ) -> Result<ReplaceResult, BufferError> {
        self.validate(request, &mut cancelled)?;
        let model = self
            .buffers
            .resolve(arguments.buffer, cx)
            .map_err(|_| BufferError::BufferClosed)?;
        model.update(cx, |model, cx| {
            if cancelled() {
                return Err(AccessError::Cancelled.into());
            }
            let outcome = model.find_and_replace(
                &arguments.query,
                &arguments.replacement,
                knot_model::buffer::FindOptions {
                    case_sensitive: arguments.case_sensitive,
                    whole_word: arguments.whole_word,
                    regex: arguments.regex,
                    per_line: arguments.per_line,
                },
                arguments.range,
                arguments.limit.map_or(usize::MAX, Count::saturating_size),
                arguments.if_revision,
            )?;
            if outcome.changed {
                cx.notify();
            }
            Ok(ReplaceResult {
                revision: model.revision(),
                count: outcome.count as u64,
                more: outcome.more,
            })
        })
    }

    pub(crate) fn create_mark(
        &mut self,
        request: &RequestContext,
        buffer: BufferHandle,
        offset: usize,
        mut cancelled: impl FnMut() -> bool,
        cx: &mut App,
    ) -> Result<u64, BufferError> {
        self.validate(request, &mut cancelled)?;
        let model = self
            .buffers
            .resolve(buffer, cx)
            .map_err(|_| BufferError::BufferClosed)?;
        model
            .update(cx, |model, _| {
                model.create_mark(
                    ContributionSource {
                        extension: request.extension,
                        lifecycle: request.lifecycle,
                    },
                    offset,
                )
            })
            .map_err(map_contribution_error)
    }

    pub(crate) fn dispose_mark(
        &mut self,
        request: &RequestContext,
        buffer: BufferHandle,
        mark: u64,
        mut cancelled: impl FnMut() -> bool,
        cx: &mut App,
    ) -> Result<(), BufferError> {
        self.validate(request, &mut cancelled)?;
        let model = self
            .buffers
            .resolve(buffer, cx)
            .map_err(|_| BufferError::BufferClosed)?;
        model.update(cx, |model, _| {
            model.dispose_mark(
                ContributionSource {
                    extension: request.extension,
                    lifecycle: request.lifecycle,
                },
                mark,
            );
        });
        Ok(())
    }

    pub(crate) fn subscribe_buffer_changes(
        &mut self,
        request: &RequestContext,
        arguments: BufferArguments,
        mut cancelled: impl FnMut() -> bool,
        cx: &mut App,
    ) -> Result<BufferSubscriptionId, BufferError> {
        self.validate(request, &mut cancelled)?;
        self.buffers
            .resolve(arguments.buffer, cx)
            .map_err(|_| BufferError::BufferClosed)?;
        Ok(self
            .subscriptions
            .subscribe(arguments.buffer, request.extension, request.lifecycle))
    }

    pub(crate) fn unsubscribe_buffer_changes(
        &mut self,
        request: &RequestContext,
        arguments: SubscriptionArguments,
        mut cancelled: impl FnMut() -> bool,
        _: &mut App,
    ) -> Result<(), BufferError> {
        self.validate(request, &mut cancelled)?;
        // A subscription the host already released is as good as disposed.
        self.subscriptions.unsubscribe(
            arguments.subscription,
            request.extension,
            request.lifecycle,
        );
        Ok(())
    }

    pub(crate) fn replace_editor_contributions(
        &mut self,
        request: &RequestContext,
        arguments: ContributionArguments,
        mut cancelled: impl FnMut() -> bool,
        cx: &mut App,
    ) -> Result<(), BufferError> {
        self.validate(request, &mut cancelled)?;
        let model = self
            .buffers
            .resolve(arguments.buffer, cx)
            .map_err(|_| BufferError::BufferClosed)?;
        model.update(cx, |model, cx| {
            if cancelled() {
                return Err(AccessError::Cancelled.into());
            }
            model
                .replace_contributions(
                    ContributionSource {
                        extension: request.extension,
                        lifecycle: request.lifecycle,
                    },
                    &arguments.contributions,
                    arguments.if_revision,
                )
                .map_err(map_contribution_error)?;
            cx.notify();
            Ok(())
        })
    }

    pub(crate) fn dispose_editor_contributions(
        &mut self,
        request: &RequestContext,
        arguments: BufferArguments,
        mut cancelled: impl FnMut() -> bool,
        cx: &mut App,
    ) -> Result<(), BufferError> {
        self.validate(request, &mut cancelled)?;
        let model = self
            .buffers
            .resolve(arguments.buffer, cx)
            .map_err(|_| BufferError::BufferClosed)?;
        model.update(cx, |model, cx| {
            if cancelled() {
                return Err(AccessError::Cancelled.into());
            }
            match model.dispose_contributions(ContributionSource {
                extension: request.extension,
                lifecycle: request.lifecycle,
            }) {
                Ok(()) => cx.notify(),
                Err(ContributionError::NotFound) => {}
                Err(error) => return Err(map_contribution_error(error)),
            }
            Ok(())
        })
    }

    /// Drain model commits and fan each change out to its live subscriptions.
    pub(crate) fn drain_model_changes(
        &mut self,
        model: &Entity<Buffer>,
        cx: &mut App,
    ) -> Vec<BufferChangeDispatch> {
        let Some(buffer) = self.buffers.handle_for(model) else {
            return Vec::new();
        };
        if !model.read(cx).is_open() {
            let _ = self.close_buffer(buffer, cx);
            return Vec::new();
        }
        let mut dispatches = Vec::new();
        while let Some(committed) = model.update(cx, |model, _| model.take_pending_change()) {
            let change = BufferChange {
                buffer,
                before_revision: committed.before_revision,
                revision: committed.revision,
                edits: committed.edits,
            };
            dispatches.extend(self.subscriptions.for_buffer(buffer).map(|subscription| {
                BufferChangeDispatch {
                    extension: subscription.extension,
                    lifecycle: subscription.lifecycle,
                    subscription: subscription.id,
                    change: change.clone(),
                }
            }));
        }
        dispatches
    }
}

impl Default for ExtensionBufferBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl From<FindError> for BufferError {
    fn from(error: FindError) -> Self {
        match error {
            FindError::Access(error) => map_buffer_error(error),
            FindError::InvalidQuery(message) => Self::InvalidQuery { message },
        }
    }
}

fn map_buffer_error(error: BufferAccessError) -> BufferError {
    match error {
        BufferAccessError::Closed => BufferError::BufferClosed,
        BufferAccessError::ReadOnly => BufferError::BufferReadOnly,
        BufferAccessError::InvalidRange => BufferError::InvalidRange,
        BufferAccessError::InvalidEditBatch => BufferError::InvalidEditBatch,
        BufferAccessError::RevisionConflict => BufferError::RevisionConflict,
    }
}

fn map_contribution_error(error: ContributionError) -> BufferError {
    match error {
        ContributionError::Closed => BufferError::BufferClosed,
        ContributionError::InvalidRange => BufferError::InvalidRange,
        ContributionError::RevisionConflict => BufferError::RevisionConflict,
        ContributionError::NotFound => BufferError::ContributionSetNotFound,
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::settle;
    use std::cell::Cell;

    use gpui::{AppContext, TestAppContext};

    use knot_protocol::{
        ByteRange, Decoration, DecorationStyle, EditorContribution, GutterMark, GutterStyle,
        RequestId, TextEdit,
    };

    use super::*;

    fn request(extension: ExtensionId, lifecycle: ExtensionLifecycleId, id: u64) -> RequestContext {
        RequestContext {
            extension,
            lifecycle,
            id: RequestId::new(id),
            invocation: None,
        }
    }

    #[gpui::test]
    fn snapshots_edits_and_late_cancellation_stay_revisioned(cx: &mut TestAppContext) {
        let extension = ExtensionId::new(7);
        let lifecycle = ExtensionLifecycleId::new(3);
        let model = cx.new(|_| Buffer::new(BufferModel::from_text("aé中z")));
        cx.update(|cx| {
            let mut bridge = ExtensionBufferBridge::new();
            bridge.admit_lifecycle(extension, lifecycle);
            let buffer = bridge.open_buffer(&model);

            let snapshot = bridge.snapshot(
                &request(extension, lifecycle, 1),
                SnapshotArguments {
                    buffer,
                    range: Some(ByteRange {
                        start_byte_offset: 1,
                        end_byte_offset: 6,
                    }),
                },
                || false,
                cx,
            );
            let snapshot = snapshot.unwrap();
            assert_eq!(snapshot.text.to_utf8(), "é中");
            assert_eq!(snapshot.revision, 0);

            let checks = Cell::new(0);
            let cancelled = bridge.apply_edits(
                &request(extension, lifecycle, 2),
                EditArguments {
                    buffer,
                    edits: vec![TextEdit {
                        range: ByteRange {
                            start_byte_offset: 0,
                            end_byte_offset: 0,
                        },
                        text: "late".into(),
                    }],
                    if_revision: 0,
                },
                || {
                    let check = checks.get();
                    checks.set(check + 1);
                    check == 1
                },
                cx,
            );
            assert_eq!(cancelled, Err(BufferError::Access(AccessError::Cancelled)));
            assert_eq!(checks.get(), 2);
            assert_eq!(model.read_with(cx, |model, _| model.text()), "aé中z");

            let applied = bridge.apply_edits(
                &request(extension, lifecycle, 3),
                EditArguments {
                    buffer,
                    edits: vec![TextEdit {
                        range: ByteRange {
                            start_byte_offset: 1,
                            end_byte_offset: 3,
                        },
                        text: "E".into(),
                    }],
                    if_revision: 0,
                },
                || false,
                cx,
            );
            assert_eq!(applied, Ok(1));
            let stale = bridge.apply_edits(
                &request(extension, lifecycle, 4),
                EditArguments {
                    buffer,
                    edits: Vec::new(),
                    if_revision: 0,
                },
                || false,
                cx,
            );
            assert_eq!(stale, Err(BufferError::RevisionConflict));
            assert_eq!(model.read(cx).text(), "aE中z");
            bridge.remove_lifecycle(extension, lifecycle, cx);
            assert_eq!(model.read(cx).text(), "aE中z");
            let cancelled = bridge.snapshot(
                &request(extension, lifecycle, 5),
                SnapshotArguments {
                    buffer,
                    range: None,
                },
                || false,
                cx,
            );
            assert_eq!(cancelled, Err(BufferError::Access(AccessError::Cancelled)));
        });
    }

    #[gpui::test]
    fn replacement_commits_once_and_fails_by_revision_policy_or_pattern(cx: &mut TestAppContext) {
        use std::{cell::RefCell, rc::Rc};

        let extension = ExtensionId::new(7);
        let lifecycle = ExtensionLifecycleId::new(3);
        let model = cx.new(|_| Buffer::new(BufferModel::from_text("a a a")));
        let notified = Rc::new(RefCell::new(0));
        let counter = notified.clone();
        cx.update(|cx| {
            cx.observe(&model, move |_, _| *counter.borrow_mut() += 1)
                .detach();
        });
        cx.update(|cx| {
            let mut bridge = ExtensionBufferBridge::new();
            bridge.admit_lifecycle(extension, lifecycle);
            let buffer = bridge.open_buffer(&model);
            let mut replace = |query: &str, regex: bool, if_revision: Option<u64>, cx: &mut App| {
                bridge.replace_matches(
                    &request(extension, lifecycle, 1),
                    ReplaceArguments {
                        buffer,
                        query: query.into(),
                        replacement: "b".into(),
                        case_sensitive: false,
                        whole_word: false,
                        regex,
                        per_line: false,
                        range: None,
                        limit: None,
                        if_revision,
                    },
                    || false,
                    cx,
                )
            };

            assert_eq!(
                replace("a", false, Some(9), cx),
                Err(BufferError::RevisionConflict)
            );
            assert!(matches!(
                replace("(", true, None, cx),
                Err(BufferError::InvalidQuery { .. })
            ));
            let nothing = replace("z", false, None, cx).unwrap();
            assert_eq!((nothing.count, nothing.revision), (0, 0));
            let done = replace("a", false, Some(0), cx).unwrap();
            assert_eq!((done.count, done.revision, done.more), (3, 1, false));
            assert_eq!(model.read(cx).text(), "b b b");
        });
        settle(cx);
        assert_eq!(*notified.borrow(), 1);

        let generated = cx.new(|_| Buffer::new(BufferModel::from_read_only_text("a")));
        cx.update(|cx| {
            let mut bridge = ExtensionBufferBridge::new();
            bridge.admit_lifecycle(extension, lifecycle);
            let buffer = bridge.open_buffer(&generated);
            let result = bridge.replace_matches(
                &request(extension, lifecycle, 1),
                ReplaceArguments {
                    buffer,
                    query: "a".into(),
                    replacement: "b".into(),
                    case_sensitive: false,
                    whole_word: false,
                    regex: false,
                    per_line: false,
                    range: None,
                    limit: None,
                    if_revision: None,
                },
                || false,
                cx,
            );
            assert_eq!(result, Err(BufferError::BufferReadOnly));
            assert_eq!(generated.read(cx).text(), "a");
        });
    }

    #[gpui::test]
    fn buffer_policy_and_stale_subscription_failures_are_distinct(cx: &mut TestAppContext) {
        let extension = ExtensionId::new(7);
        let lifecycle = ExtensionLifecycleId::new(3);
        let model = cx.new(|_| Buffer::new(BufferModel::from_read_only_text("generated")));
        cx.update(|cx| {
            let mut bridge = ExtensionBufferBridge::new();
            bridge.admit_lifecycle(extension, lifecycle);
            let buffer = bridge.open_buffer(&model);
            let result = bridge.apply_edits(
                &request(extension, lifecycle, 1),
                EditArguments {
                    buffer,
                    edits: vec![TextEdit {
                        range: ByteRange {
                            start_byte_offset: 0,
                            end_byte_offset: 0,
                        },
                        text: "edit".into(),
                    }],
                    if_revision: 0,
                },
                || false,
                cx,
            );
            assert_eq!(result, Err(BufferError::BufferReadOnly));
            let result = bridge.unsubscribe_buffer_changes(
                &request(extension, lifecycle, 2),
                SubscriptionArguments {
                    subscription: BufferSubscriptionId::new(999),
                },
                || false,
                cx,
            );
            assert_eq!(
                result,
                Ok(()),
                "an unknown subscription is already disposed"
            );
            assert_eq!(model.read(cx).text(), "generated");
        });
    }

    #[gpui::test]
    fn document_removal_invalidates_retained_models_and_releases_buffer_ownership(
        cx: &mut TestAppContext,
    ) {
        use crate::app::documents::DocumentCollection;
        let extension = ExtensionId::new(11);
        let lifecycle = ExtensionLifecycleId::new(5);
        let model = cx.new(|_| Buffer::new(BufferModel::from_text("owned")));
        cx.update(|cx| {
            let mut documents = DocumentCollection::new();
            let document = documents.create_untitled("owned", model.clone(), cx);
            let mut bridge = ExtensionBufferBridge::new();
            bridge.admit_lifecycle(extension, lifecycle);
            let buffer = bridge.open_buffer(&model);
            assert!(
                bridge
                    .subscribe_buffer_changes(
                        &request(extension, lifecycle, 1),
                        BufferArguments { buffer },
                        || false,
                        cx
                    )
                    .is_ok()
            );
            assert!(
                bridge
                    .replace_editor_contributions(
                        &request(extension, lifecycle, 2),
                        ContributionArguments {
                            buffer,
                            contributions: vec![EditorContribution {
                                range: ByteRange {
                                    start_byte_offset: 0,
                                    end_byte_offset: 1
                                },
                                decoration: Some(Decoration::new("info", DecorationStyle::Wavy)),
                                gutter: None,
                                command: None,
                                change: None,
                                virtual_text: None,
                            }],
                            if_revision: 0,
                        },
                        || false,
                        cx
                    )
                    .is_ok()
            );
            assert_eq!(bridge.subscriptions.for_buffer(buffer).count(), 1);
            model.update(cx, |model, _| model.replace(0..0, "pending ").unwrap());
            assert!(documents.remove(document, cx));
            assert!(!model.read(cx).is_open());
            assert!(model.read(cx).resolved_contributions().is_empty());
            // Access fails immediately, before the model observer has drained cleanup.
            assert_eq!(
                bridge.snapshot(
                    &request(extension, lifecycle, 3),
                    SnapshotArguments {
                        buffer,
                        range: None
                    },
                    || false,
                    cx
                ),
                Err(BufferError::BufferClosed)
            );
            assert_eq!(
                bridge.subscribe_buffer_changes(
                    &request(extension, lifecycle, 3),
                    BufferArguments { buffer },
                    || false,
                    cx
                ),
                Err(BufferError::BufferClosed)
            );
            assert!(bridge.drain_model_changes(&model, cx).is_empty());
            assert_eq!(bridge.subscriptions.for_buffer(buffer).count(), 0);
            assert!(bridge.buffers.handle_for(&model).is_none());
            assert!(
                model
                    .update(cx, |model, _| model.take_pending_change())
                    .is_none()
            );
        });
    }

    #[gpui::test]
    fn subscriptions_contributions_and_lifecycle_cleanup_share_one_owner(cx: &mut TestAppContext) {
        let extension = ExtensionId::new(11);
        let lifecycle = ExtensionLifecycleId::new(5);
        let model = cx.new(|_| Buffer::new(BufferModel::from_text("abcdef")));
        cx.update(|cx| {
            let mut bridge = ExtensionBufferBridge::new();
            bridge.admit_lifecycle(extension, lifecycle);
            let buffer = bridge.open_buffer(&model);

            let subscribed = bridge.subscribe_buffer_changes(
                &request(extension, lifecycle, 1),
                BufferArguments { buffer },
                || false,
                cx,
            );
            let subscription = subscribed.unwrap();

            let replaced = bridge.replace_editor_contributions(
                &request(extension, lifecycle, 2),
                ContributionArguments {
                    buffer,
                    contributions: vec![EditorContribution {
                        range: ByteRange {
                            start_byte_offset: 1,
                            end_byte_offset: 3,
                        },
                        decoration: Some(Decoration::new("warning", DecorationStyle::Wavy)),
                        gutter: Some(GutterMark::new("info", GutterStyle::Dot)),
                        command: Some("fixture.action".into()),
                        change: None,
                        virtual_text: None,
                    }],
                    if_revision: 0,
                },
                || false,
                cx,
            );
            assert_eq!(replaced, Ok(()));
            assert_eq!(
                model.read_with(cx, |model, _| model.resolved_contributions().len()),
                1
            );

            model.update(cx, |model, _| {
                model.replace(0..0, "x").unwrap();
            });
            let dispatches = bridge.drain_model_changes(&model, cx);
            assert_eq!(dispatches.len(), 1);
            assert_eq!(dispatches[0].subscription, subscription);
            assert_eq!(dispatches[0].change.before_revision, 0);
            assert_eq!(dispatches[0].change.revision, 1);

            let unsubscribed = bridge.unsubscribe_buffer_changes(
                &request(extension, lifecycle, 3),
                SubscriptionArguments { subscription },
                || false,
                cx,
            );
            assert_eq!(unsubscribed, Ok(()));
            model.update(cx, |model, _| {
                model.replace(0..0, "y").unwrap();
            });
            assert!(bridge.drain_model_changes(&model, cx).is_empty());

            let resubscribed = bridge.subscribe_buffer_changes(
                &request(extension, lifecycle, 4),
                BufferArguments { buffer },
                || false,
                cx,
            );
            let replacement_subscription = resubscribed.unwrap();
            assert_ne!(replacement_subscription, subscription);

            let replacement = EditorContribution {
                range: ByteRange {
                    start_byte_offset: 0,
                    end_byte_offset: 1,
                },
                decoration: Some(Decoration::new("error", DecorationStyle::Wavy)),
                gutter: None,
                command: None,
                change: None,
                virtual_text: None,
            };
            let replaced = bridge.replace_editor_contributions(
                &request(extension, lifecycle, 5),
                ContributionArguments {
                    buffer,
                    contributions: vec![replacement.clone()],
                    if_revision: 2,
                },
                || false,
                cx,
            );
            assert_eq!(replaced, Ok(()));
            assert_eq!(
                model.read_with(cx, |model, _| model.resolved_contributions()[0]
                    .decoration
                    .clone()),
                Some(Decoration::new("error", DecorationStyle::Wavy))
            );

            for id in 6..=7 {
                let disposed = bridge.dispose_editor_contributions(
                    &request(extension, lifecycle, id),
                    BufferArguments { buffer },
                    || false,
                    cx,
                );
                assert_eq!(disposed, Ok(()));
            }
            assert!(model.read_with(cx, |model, _| model.resolved_contributions().is_empty()));

            let _ = bridge.replace_editor_contributions(
                &request(extension, lifecycle, 8),
                ContributionArguments {
                    buffer,
                    contributions: vec![replacement],
                    if_revision: 2,
                },
                || false,
                cx,
            );
            bridge.remove_lifecycle(extension, lifecycle, cx);
            assert!(model.read_with(cx, |model, _| model.resolved_contributions().is_empty()));
            model.update(cx, |model, _| {
                model.replace(0..0, "z").unwrap();
            });
            assert!(bridge.drain_model_changes(&model, cx).is_empty());

            let stale = bridge.snapshot(
                &request(extension, lifecycle, 9),
                SnapshotArguments {
                    buffer,
                    range: None,
                },
                || false,
                cx,
            );
            assert_eq!(stale, Err(BufferError::Access(AccessError::Cancelled)));
        });
    }
}
