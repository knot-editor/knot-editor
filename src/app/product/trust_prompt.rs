//! Asking whether a folder is trusted: one native prompt per undecided folder
//! at a time, shared by every window and request that needs the answer.

use std::collections::VecDeque;

use futures::FutureExt as _;
use futures::channel::oneshot;
use gpui::Context;
use knot_model::workspace_trust::TrustDecision;
use knot_protocol::CommandArgumentValue;

use super::modal::ModalSpec;
use super::{ApplicationWindows, KnotWindow};
use crate::app::resource::ResourceUri;
use crate::app::view_controls::{ControlItem, LabelText, RowAlign};
use crate::app::view_layout::{Arrangement, ContentSpec, GroupSpec, LayoutSize, MemberSpec};
use crate::app::workspace_trust::{self, PendingTrust};

/// Names the trust modal in its key context.
pub(super) const MODAL_ID: &str = "trust";

/// The modal's width, in logical pixels.
const WIDTH: f32 = 420.;

/// How the user answered a trust prompt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TrustAnswer {
    Trust,
    TrustParent,
    Deny,
}

/// A prompt waiting for the window's modal, or showing in it.
struct TrustAsk {
    folder: ResourceUri,
    parent: Option<ResourceUri>,
    /// Whether the checkbox asks to trust the parent as well.
    include_parent: bool,
    answer: oneshot::Sender<TrustAnswer>,
}

/// The window's trust prompts: one shows at a time, in the window's modal.
#[derive(Default)]
pub(super) struct TrustAsks {
    active: Option<TrustAsk>,
    waiting: VecDeque<TrustAsk>,
}

impl TrustAsks {
    pub(super) fn drop_waiting(&mut self) {
        self.waiting.clear();
    }
}

impl KnotWindow {
    /// Ask in this window whether `folder` is trusted, unless a prompt for it
    /// is already outstanding, which the caller then shares. The answer is
    /// recorded before the prompt resolves; closing the window first drops
    /// the prompt without a decision.
    pub(crate) fn request_folder_trust(
        &mut self,
        folder: ResourceUri,
        cx: &mut Context<Self>,
    ) -> PendingTrust {
        if let Some(pending) = workspace_trust::pending(&folder, cx) {
            return pending;
        }
        let parent = folder.parent();
        let (sender, receiver) = oneshot::channel();
        self.trust_asks.waiting.push_back(TrustAsk {
            folder: folder.clone(),
            parent: parent.clone(),
            include_parent: false,
            answer: sender,
        });
        let window = cx.weak_entity();
        let window_id = cx.entity_id();
        let async_cx = cx.to_async();
        let asked = folder.clone();
        let pending = async move {
            let answer = receiver.await.ok();
            async_cx.update(|cx| {
                workspace_trust::clear_pending(&asked, cx);
                let open = window.upgrade().is_some()
                    && cx.global::<ApplicationWindows>().is_open(window_id);
                let (decided, decision) = match (answer?, &parent) {
                    _ if !open => return None,
                    (TrustAnswer::Trust, _) => (asked, TrustDecision::Trusted),
                    (TrustAnswer::TrustParent, Some(parent)) => {
                        (parent.clone(), TrustDecision::Trusted)
                    }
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
        self.show_next_trust_ask(cx);
        pending
    }

    /// Show the next waiting prompt in the modal, if the window can take one
    /// now. A prompt that cannot open waits: the window retries when it
    /// becomes the main window and when its modal closes.
    pub(super) fn show_next_trust_ask(&mut self, cx: &mut Context<Self>) {
        if self.trust_asks.active.is_some() || self.modal.is_some() {
            return;
        }
        let Some(ask) = self.trust_asks.waiting.front() else {
            return;
        };
        if self.open_modal(trust_modal(ask), cx).is_ok() {
            self.trust_asks.active = self.trust_asks.waiting.pop_front();
        }
    }

    /// The shown prompt's modal closed: without an answer, the folder is not
    /// trusted. The next prompt follows.
    pub(super) fn trust_modal_closed(&mut self, cx: &mut Context<Self>) {
        if let Some(ask) = self.trust_asks.active.take() {
            let _ = ask.answer.send(TrustAnswer::Deny);
        }
        let window = cx.weak_entity();
        // Deferred, since the closing modal's dialog is still going.
        cx.defer(move |cx| {
            window
                .update(cx, |window, cx| window.show_next_trust_ask(cx))
                .ok();
        });
    }

    /// Answer the shown prompt and close its modal; false when none shows.
    pub(super) fn answer_trust(&mut self, trusted: bool, cx: &mut Context<Self>) -> bool {
        let Some(ask) = self.trust_asks.active.take() else {
            return false;
        };
        let answer = match (trusted, ask.include_parent) {
            (false, _) => TrustAnswer::Deny,
            (true, true) => TrustAnswer::TrustParent,
            (true, false) => TrustAnswer::Trust,
        };
        let _ = ask.answer.send(answer);
        self.close_modal(super::modal::ModalClose::Command, cx);
        true
    }

    /// Flip the checkbox that also trusts the parent folder.
    pub(super) fn toggle_trust_parent(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(ask) = self.trust_asks.active.as_mut() else {
            return false;
        };
        ask.include_parent = !ask.include_parent;
        let layout = layout(ask);
        self.update_modal(
            super::modal::ModalUpdate {
                title: None,
                toolbar: None,
                layout: Some(layout),
            },
            cx,
        )
        .is_ok()
    }

    /// Ask about every workspace root that has no decision.
    pub(super) fn request_root_trust(&mut self, cx: &mut Context<Self>) {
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

fn trust_modal(ask: &TrustAsk) -> ModalSpec {
    ModalSpec {
        id: MODAL_ID.to_owned(),
        title: format!("Trust “{}”?", folder_label(&ask.folder)),
        toolbar: Vec::new(),
        layout: layout(ask),
        width: Some(WIDTH),
        height: None,
        dismissable: true,
    }
}

fn layout(ask: &TrustAsk) -> GroupSpec {
    let label = |text: String| ControlItem::Label {
        text: LabelText::Plain(text),
        size: None,
        color: None,
        font_weight: None,
        font_style: None,
        underline: false,
        selectable: true,
    };
    let button = |label: &str, primary: bool, command: &str| ControlItem::Button {
        label: label.to_owned(),
        icon: None,
        primary,
        disabled: false,
        command: command.to_owned(),
        arguments: CommandArgumentValue::Null,
        focused: primary,
    };
    let row = |items, wrap| MemberSpec {
        key: None,
        size: LayoutSize::Auto,
        focused: false,
        title: None,
        close: None,
        limit: None,
        resize: None,
        content: ContentSpec::Controls {
            items,
            align: RowAlign::Start,
            wrap,
        },
    };
    // The text wraps to the width of the prompt.
    let text = |text| row(vec![label(text)], false);
    let mut members = vec![
        text(home_path(&ask.folder)),
        text(
            "Packages may load remote images and run tasks in a trusted folder \
             and the folders inside it."
                .to_owned(),
        ),
    ];
    if let Some(parent) = &ask.parent {
        members.push(row(
            vec![ControlItem::Checkbox {
                label: format!("Also trust everything in “{}”", folder_label(parent)),
                checked: ask.include_parent,
                command: super::commands::TOGGLE_TRUST_PARENT_COMMAND.to_owned(),
                arguments: CommandArgumentValue::Null,
                tooltip: Some(home_path(parent)),
                focused: false,
            }],
            true,
        ));
    }
    members.push(row(
        vec![
            button("Don't Trust", false, super::commands::DENY_TRUST_COMMAND),
            button("Trust", true, super::commands::ACCEPT_TRUST_COMMAND),
        ],
        true,
    ));
    GroupSpec {
        arrangement: Arrangement::Column,
        max_width: None,
        continuous: false,
        dividers: false,
        tabs: Default::default(),
        members,
    }
}
