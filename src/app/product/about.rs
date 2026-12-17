//! Native Knot: About: a modal with the build version and commit, and
//! buttons that copy them and close it.

use super::*;
use crate::app::build_info;
use crate::app::view_controls::{ControlItem, LabelText};
use crate::app::view_layout::{Arrangement, ContentSpec, GroupSpec, LayoutSize, MemberSpec};

pub(super) const ABOUT_TITLE: &str = "About Knot";

/// What Copy puts on the clipboard.
pub(super) fn about_text() -> String {
    format!(
        "Knot {}\nCommit {}",
        build_info::VERSION,
        build_info::COMMIT
    )
}

/// A row of controls holding `items`.
fn row(items: Vec<ControlItem>) -> MemberSpec {
    MemberSpec {
        key: None,
        size: LayoutSize::Auto,
        focused: false,
        title: None,
        limit: None,
        resize: None,
        content: ContentSpec::Controls {
            items,
            align: Default::default(),
        },
    }
}

fn label(text: String, size: Option<f32>, font_weight: Option<u16>) -> ControlItem {
    ControlItem::Label {
        text: LabelText::Plain(text),
        size,
        color: None,
        font_weight,
        font_style: None,
        underline: false,
        selectable: false,
    }
}

fn button(label: &str, primary: bool, command: &str) -> ControlItem {
    ControlItem::Button {
        label: label.to_owned(),
        icon: None,
        primary,
        disabled: false,
        command: command.to_owned(),
        arguments: knot_protocol::CommandArgumentValue::Null,
        focused: false,
    }
}

impl KnotWindow {
    pub(crate) fn start_about(&mut self, cx: &mut Context<Self>) {
        let layout = GroupSpec {
            arrangement: Arrangement::Column,
            max_width: None,
            continuous: false,
            dividers: false,
            members: vec![
                row(vec![label("Knot".to_owned(), Some(1.5), Some(600))]),
                row(vec![label(
                    format!("Version {}", build_info::VERSION),
                    None,
                    None,
                )]),
                row(vec![label(
                    format!("Commit {}", build_info::COMMIT),
                    None,
                    None,
                )]),
                row(vec![
                    button("Copy", false, super::commands::COPY_ABOUT_COMMAND),
                    button("Close", true, super::commands::CLOSE_MODAL_COMMAND),
                ]),
            ],
        };
        let spec = modal::ModalSpec {
            id: "about".to_owned(),
            title: ABOUT_TITLE.to_owned(),
            toolbar: Vec::new(),
            layout,
            width: Some(360.),
            height: None,
            dismissable: true,
        };
        // A window shows one modal; About asked for from within one is moot.
        let _ = self.open_modal(spec, cx);
    }
}
