//! Native Manage Trusted Folders: review the folder trust decisions in the
//! window's transient picker. Choosing a folder opens what can change about
//! it: the opposite decision, or Forget, which drops the decision so the
//! folder inherits its ancestors' again.

use super::*;
use knot_model::workspace_trust::TrustDecision;
use knot_protocol::{PickerItem, PickerLevel};

use crate::app::resource::ResourceUri;
use crate::app::workspace_trust;

const TITLE: &str = "Manage Trusted Folders";
const TRUST: &str = "trust";
const DENY: &str = "deny";
const FORGET: &str = "forget";

impl KnotWindow {
    pub(crate) fn start_trusted_folders(&mut self, cx: &mut Context<Self>) {
        let decisions = workspace_trust::decisions(cx);
        if decisions.is_empty() {
            self.raise_notice(
                Severity::Info,
                "No folder has a trust decision",
                None,
                Vec::new(),
                cx,
            );
            return;
        }
        let items = decisions
            .iter()
            .map(|(folder, decision)| PickerItem {
                id: folder.to_string(),
                label: super::trust_prompt::home_path(folder),
                description: Some(describe(*decision).into()),
                opens: true,
                ..PickerItem::default()
            })
            .collect();
        let (requests, mut asked) = tokio::sync::watch::channel(None);
        let Ok((receiver, picker)) = self.present_entries(
            None,
            TITLE.into(),
            items,
            PickerScope::default(),
            (None, Some(requests)),
            cx,
        ) else {
            return;
        };
        // Each folder opens the list of what can change about it.
        let levels = cx.spawn(async move |_, cx| {
            while asked.changed().await.is_ok() {
                let Some(PickerRequest::Open(path)) = asked.borrow_and_update().clone() else {
                    continue;
                };
                let Some(picker) = picker.upgrade() else {
                    return;
                };
                let choices = path
                    .last()
                    .and_then(|id| {
                        decisions
                            .iter()
                            .find(|(folder, _)| folder.to_string() == *id)
                    })
                    .map(|(folder, decision)| choices(folder, *decision));
                picker.update(cx, |picker, cx| match choices {
                    Some(level) => picker.push_level(&path, level.into(), cx),
                    None => picker.cancel_open(cx),
                });
            }
        });
        self.tasks.push(levels);
        let task = cx.spawn(async move |_, cx| {
            let Ok(TransientOutcome::Picker(choice, path)) = receiver.await else {
                return;
            };
            let Some(folder) = path.first().and_then(|id| ResourceUri::parse(id).ok()) else {
                return;
            };
            cx.update(|cx| match choice.as_str() {
                TRUST => workspace_trust::decide(&folder, TrustDecision::Trusted, cx),
                DENY => workspace_trust::decide(&folder, TrustDecision::Denied, cx),
                FORGET => drop(workspace_trust::forget(&folder, cx)),
                _ => {}
            });
        });
        self.tasks.push(task);
    }
}

fn describe(decision: TrustDecision) -> &'static str {
    match decision {
        TrustDecision::Trusted => "Trusted",
        TrustDecision::Denied => "Not trusted",
    }
}

/// The list a folder opens: the decision it does not hold, then Forget.
fn choices(folder: &ResourceUri, decision: TrustDecision) -> PickerLevel {
    let (id, label) = match decision {
        TrustDecision::Trusted => (DENY, "Don't Trust"),
        TrustDecision::Denied => (TRUST, "Trust"),
    };
    let choice = |id: &str, label: &str| PickerItem {
        id: id.into(),
        label: label.into(),
        ..PickerItem::default()
    };
    PickerLevel {
        title: super::trust_prompt::home_path(folder),
        items: vec![choice(id, label), choice(FORGET, "Forget")],
        ..PickerLevel::default()
    }
}
