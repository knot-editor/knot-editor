//! Native listing of recoverable unsaved documents.
//!
//! The listing is the extension-independent path for snapshots that were not
//! restored silently at startup: retained captures (labelled with their owner,
//! including orphans whose owner no longer references them), older duplicates
//! of one resource, and snapshots whose resource could not be read. It occupies the
//! window's transient slot as a native picker, then asks whether to restore or
//! discard the selected snapshot.

use super::*;
use crate::app::recovery::{
    RestoreError, RestoreOutcome, SnapshotKind, SnapshotState, StoredSnapshot,
};
use knot_protocol::PickerItem;

pub(super) const LISTING_TITLE: &str = "Recover Unsaved Documents";

impl KnotWindow {
    /// List recoverable snapshots in this window and act on the selection.
    pub(crate) fn start_recovery_listing(&mut self, cx: &mut Context<Self>) {
        if self.transient.is_some() {
            return;
        }
        let listing = crate::app::recovery::recoverable(cx);
        let providers = Self::filesystems(cx);
        let task = cx.spawn(async move |this, cx| {
            let snapshots = match listing.await {
                Ok(snapshots) if snapshots.is_empty() => {
                    Self::notice(
                        &this,
                        Severity::Info,
                        "No unsaved documents to recover",
                        None,
                        cx,
                    );
                    return;
                }
                Ok(snapshots) => snapshots,
                Err(error) => {
                    Self::notice(
                        &this,
                        Severity::Warning,
                        "Recovery is unavailable",
                        Some(error.to_string()),
                        cx,
                    );
                    return;
                }
            };
            let now = crate::app::recovery::now_ms();
            let items = snapshots
                .iter()
                .enumerate()
                .map(|(index, snapshot)| PickerItem {
            tabs: Vec::new(),
            section: None,
            badge: None,
            actions: Vec::new(),
            opens: false,
            disabled: false,
                    detail: None,
                    hint: None,
                    icon: None,
                    selected: false,
                    id: index.to_string(),
                    label: snapshot.title.clone(),
                    description: Some(describe_snapshot(snapshot, now)),
                })
                .collect();
            let Ok(Ok(receiver)) = this.update(cx, |window, cx| {
                window.begin_owned_picker(None, LISTING_TITLE.into(), items, None, cx)
            }) else {
                return;
            };
            let Ok(TransientOutcome::Picker(id, _)) = receiver.await else {
                return;
            };
            let Some(snapshot) = id.parse::<usize>().ok().and_then(|index| snapshots.get(index))
            else {
                return;
            };
            let title = snapshot.title.clone();
            let Ok(answer) = this.update(cx, |window, cx| {
                window.prompt(
                    PromptLevel::Info,
                    format!("Recover “{title}”?"),
                    Some("Restore opens the recovered text as an unsaved document. Discard permanently deletes it.".into()),
                    vec![
                        PromptButton::new("Restore"),
                        PromptButton::new("Discard"),
                        PromptButton::cancel("Cancel"),
                    ],
                    cx,
                )
            }) else {
                return;
            };
            let (kind, key) = (snapshot.kind, snapshot.capture_key.clone());
            match answer.await.unwrap_or(2) {
                0 => {
                    let restore =
                        cx.update(|cx| crate::app::recovery::restore(kind, key, providers, cx));
                    let outcome = restore.await;
                    let _ = this.update(cx, |window, cx| {
                        window.present_recovered(outcome, &title, cx)
                    });
                }
                1 => {
                    let discard =
                        cx.update(|cx| crate::app::recovery::discard_snapshot(kind, key, cx));
                    if let Err(error) = discard.await {
                        Self::notice(
                            &this,
                            Severity::Error,
                            "Discard failed",
                            Some(error.to_string()),
                            cx,
                        );
                    }
                }
                _ => {}
            }
        });
        self.tasks.push(task);
    }

    /// Ask, then permanently delete every unsaved snapshot the startup notice counts.
    pub(crate) fn start_recovery_discard(&mut self, cx: &mut Context<Self>) {
        let listing = crate::app::recovery::recoverable(cx);
        let task = cx.spawn(async move |this, cx| {
            let snapshots: Vec<_> = match listing.await {
                Ok(snapshots) => snapshots
                    .into_iter()
                    .filter(|snapshot| snapshot.kind != SnapshotKind::Retained)
                    .collect(),
                Err(error) => {
                    Self::notice(
                        &this,
                        Severity::Warning,
                        "Recovery is unavailable",
                        Some(error.to_string()),
                        cx,
                    );
                    return;
                }
            };
            if snapshots.is_empty() {
                return;
            }
            let Ok(answer) = this.update(cx, |window, cx| {
                window.prompt(
                    PromptLevel::Warning,
                    format!("Discard {}?", plural(snapshots.len(), "unsaved document")),
                    Some("The recovered text is permanently deleted.".into()),
                    vec![PromptButton::new("Discard"), PromptButton::cancel("Cancel")],
                    cx,
                )
            }) else {
                return;
            };
            if answer.await.unwrap_or(1) != 0 {
                return;
            }
            for snapshot in snapshots {
                let discard = cx.update(|cx| {
                    crate::app::recovery::discard_snapshot(
                        snapshot.kind,
                        snapshot.capture_key.clone(),
                        cx,
                    )
                });
                if let Err(error) = discard.await {
                    Self::notice(
                        &this,
                        Severity::Error,
                        "Discard failed",
                        Some(error.to_string()),
                        cx,
                    );
                    return;
                }
            }
        });
        self.tasks.push(task);
    }

    fn present_recovered(
        &mut self,
        outcome: Result<RestoreOutcome, RestoreError>,
        title: &str,
        cx: &mut Context<Self>,
    ) {
        let document = match outcome {
            Ok(
                RestoreOutcome::Restored { document, .. }
                | RestoreOutcome::AlreadyOpen { document }
                | RestoreOutcome::Preserved { document, .. },
            ) => document,
            Err(error) => {
                self.raise_notice(
                    Severity::Error,
                    format!("Recovering {title} failed"),
                    Some(error.to_string()),
                    Vec::new(),
                    cx,
                );
                return;
            }
        };
        self.present_document_in_focused_pane(document, cx);
        self.focus_active_surface(cx);
        cx.notify();
    }

    /// Show a document in the focused pane, reusing this window's existing tab.
    pub(super) fn present_document_in_focused_pane(
        &mut self,
        document: DocumentId,
        cx: &mut Context<Self>,
    ) {
        let target = OpenTarget::from_command(&self.capture_command_target(cx));
        self.present_open_document(document, &target, false, false, cx);
    }

    /// Raise a notice without actions in `this` window, if it is still open.
    pub(super) fn notice(
        this: &WeakEntity<Self>,
        severity: Severity,
        title: &str,
        detail: Option<String>,
        cx: &mut AsyncApp,
    ) {
        let _ = this.update(cx, |window, cx| {
            window.raise_notice(severity, title, detail, Vec::new(), cx)
        });
    }
}

/// The startup warning for recovery that needs the user's attention: an
/// unavailable store, or snapshots left for the listing.
pub(super) struct StartupNotice {
    title: String,
    detail: String,
    actions: Vec<NoticeAction>,
}

impl StartupNotice {
    pub(super) fn raise(self, window: &KnotWindow, cx: &mut Context<KnotWindow>) {
        window.raise_notice(
            Severity::Warning,
            self.title,
            Some(self.detail),
            self.actions,
            cx,
        );
    }
}

pub(super) fn startup_notice(
    recovery: &crate::app::recovery::StartupRecovery,
) -> Option<StartupNotice> {
    if let Some(error) = &recovery.error {
        return Some(StartupNotice {
            title: "Recovery is unavailable".into(),
            detail: error.to_string(),
            actions: Vec::new(),
        });
    }
    (recovery.remaining > 0).then(|| StartupNotice {
        title: format!(
            "{} can be recovered",
            plural(recovery.remaining, "unsaved document")
        ),
        detail: format!("Use File › {LISTING_TITLE}… to restore or discard them."),
        actions: vec![
            crate::app::notifications::action("Recover…", "file.recover"),
            crate::app::notifications::action("Discard…", "file.discard-recoverable"),
        ],
    })
}

fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

fn describe_snapshot(snapshot: &StoredSnapshot, now_ms: i64) -> String {
    let state = match snapshot.state {
        SnapshotState::Untitled => "unsaved",
        SnapshotState::Destination => "new file",
        SnapshotState::Persisted => "modified",
    };
    let mut parts = vec![
        state.to_owned(),
        snapshot
            .resource_uri
            .clone()
            .unwrap_or_else(|| "untitled".into()),
        captured_age(now_ms.saturating_sub(snapshot.captured_at_ms)),
    ];
    if snapshot.kind == SnapshotKind::Retained {
        parts.push(match &snapshot.owner {
            Some(owner) => format!("retained by {owner}"),
            None => "retained".into(),
        });
    }
    parts.join(" · ")
}

fn captured_age(elapsed_ms: i64) -> String {
    let minutes = elapsed_ms / 60_000;
    match minutes {
        ..1 => "captured just now".into(),
        1..60 => format!("captured {minutes} min ago"),
        60..1440 => format!("captured {} h ago", minutes / 60),
        _ => format!("captured {} d ago", minutes / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::{captured_age, describe_snapshot};
    use crate::app::recovery::{SnapshotKind, SnapshotState, StoredSnapshot};

    #[test]
    fn listing_descriptions_show_state_location_age_and_role() {
        let snapshot = StoredSnapshot {
            kind: SnapshotKind::Retained,
            capture_key: "key".into(),
            owner: Some("@example/projects".into()),
            document_id: uuid::Uuid::new_v4(),
            title: "notes.txt".into(),
            resource_uri: Some("file:///notes.txt".into()),
            state: SnapshotState::Persisted,
            provider_version: None,
            generation: 1,
            captured_at_ms: 0,
            text: "text".into(),
        };
        assert_eq!(
            describe_snapshot(&snapshot, 3 * 60 * 60_000),
            "modified · file:///notes.txt · captured 3 h ago · retained by @example/projects"
        );
        assert_eq!(captured_age(30_000), "captured just now");
        assert_eq!(captured_age(5 * 60_000), "captured 5 min ago");
        assert_eq!(captured_age(2 * 1440 * 60_000), "captured 2 d ago");
    }
}
