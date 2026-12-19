//! Native Manage Trusted Folders: review the folder trust decisions in the
//! window's transient picker. Choosing a folder toggles it between trusted
//! and not trusted; its Forget action drops the decision, so the folder
//! inherits its ancestors' again.

use super::*;
use knot_model::workspace_trust::TrustDecision;
use knot_protocol::{PickerAction, PickerItem};

use crate::app::resource::ResourceUri;
use crate::app::workspace_trust;

const TITLE: &str = "Manage Trusted Folders";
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
                description: Some(
                    match decision {
                        TrustDecision::Trusted => "Trusted",
                        TrustDecision::Denied => "Not trusted",
                    }
                    .into(),
                ),
                actions: vec![FORGET.into()],
                ..PickerItem::default()
            })
            .collect();
        let scope = PickerScope {
            actions: vec![PickerAction {
                id: FORGET.into(),
                label: "Forget".into(),
                icon: None,
            }],
            ..PickerScope::default()
        };
        let Ok((receiver, _)) =
            self.present_entries(None, TITLE.into(), items, scope, (None, None), cx)
        else {
            return;
        };
        let task = cx.spawn(async move |_, cx| {
            let (id, forget) = match receiver.await {
                Ok(TransientOutcome::Picker(id, _)) => (id, false),
                Ok(TransientOutcome::PickerAction(id, action, ..)) if action == FORGET => {
                    (id, true)
                }
                _ => return,
            };
            let Ok(folder) = ResourceUri::parse(&id) else {
                return;
            };
            cx.update(|cx| {
                if forget {
                    workspace_trust::forget(&folder, cx);
                } else {
                    workspace_trust::toggle(&folder, cx);
                }
            });
        });
        self.tasks.push(task);
    }
}
