//! Asking whether a folder is trusted: one native prompt per undecided folder
//! at a time, shared by every window and request that needs the answer.

use futures::FutureExt as _;
use gpui::{Context, PromptButton, PromptLevel};
use knot_model::workspace_trust::TrustDecision;

use super::{ApplicationWindows, KnotWindow};
use crate::app::resource::ResourceUri;
use crate::app::workspace_trust::{self, PendingTrust};

impl KnotWindow {
    /// Ask in this window whether `folder` is trusted, unless a prompt for it
    /// is already outstanding, which the caller then shares. The answer is
    /// recorded before the prompt resolves; closing the window first drops
    /// the prompt without a decision.
    pub(crate) fn request_folder_trust(
        &self,
        folder: ResourceUri,
        cx: &mut Context<Self>,
    ) -> PendingTrust {
        if let Some(pending) = workspace_trust::pending(&folder, cx) {
            return pending;
        }
        let parent = folder.parent();
        let mut buttons = vec![PromptButton::ok("Trust")];
        if let Some(parent) = &parent {
            buttons.push(PromptButton::new(format!(
                "Trust Everything in “{}”",
                folder_label(parent)
            )));
        }
        buttons.push(PromptButton::cancel("Don't Trust"));
        let answer = self.prompt(
            PromptLevel::Warning,
            format!("Trust “{}”?", folder_label(&folder)),
            Some(format!(
                "{}\n\nPackages may run tasks and load remote images in a trusted \
                 folder and the folders inside it.",
                home_path(&folder)
            )),
            buttons,
            cx,
        );
        let window = cx.weak_entity();
        let window_id = cx.entity_id();
        let async_cx = cx.to_async();
        let asked = folder.clone();
        let pending = async move {
            let answer = answer.await.ok();
            async_cx.update(|cx| {
                workspace_trust::clear_pending(&asked, cx);
                let open = window.upgrade().is_some()
                    && cx.global::<ApplicationWindows>().is_open(window_id);
                let (decided, decision) = match (answer?, &parent) {
                    _ if !open => return None,
                    (0, _) => (asked, TrustDecision::Trusted),
                    (1, Some(parent)) => (parent.clone(), TrustDecision::Trusted),
                    _ => (asked, TrustDecision::Denied),
                };
                workspace_trust::decide(&decided, decision, cx);
                Some(decision)
            })
        }
        .boxed_local()
        .shared();
        workspace_trust::set_pending(&folder, pending.clone(), cx);
        cx.foreground_executor()
            .spawn(pending.clone().map(|_| ()))
            .detach();
        pending
    }

    /// Ask about every workspace root that has no decision.
    pub(super) fn request_root_trust(&self, cx: &mut Context<Self>) {
        for root in self.root_uris() {
            if workspace_trust::decision_for(&root, cx).is_none() {
                // The prompt runs on its own; nothing here waits for it.
                drop(self.request_folder_trust(root, cx));
            }
        }
    }
}

/// The path of `folder`, starting with `~` under the home folder.
pub(super) fn home_path(folder: &ResourceUri) -> String {
    match crate::app::editor::breadcrumbs::home() {
        Some(home) if folder.is_within(home) => match folder.relative_path([home]).as_str() {
            "." => "~".to_owned(),
            below => format!("~/{below}"),
        },
        _ => folder.display_path(),
    }
}

/// The name a prompt shows for `folder`: its name, or its path for the file
/// system root.
fn folder_label(folder: &ResourceUri) -> String {
    let name = folder.file_name();
    if name.is_empty() {
        folder.display_path()
    } else {
        name
    }
}
