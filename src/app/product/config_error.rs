//! The failed launch's window: the personal configuration's diagnostic in a
//! floating window that is the only window. Closing it quits.

use super::floating::{FloatingSpec, FloatingWindow};
use super::*;
use crate::app::personal_config::ConfigDiagnostic;
use crate::app::theme::color;
use crate::app::view_controls::{ControlItem, LabelText, RowAlign};
use crate::app::view_layout::{Arrangement, ContentSpec, GroupSpec, LayoutSize, MemberSpec};

/// The window's width, in logical pixels.
const WIDTH: f32 = 640.;

/// The editor's height, in logical pixels.
const EDITOR_HEIGHT: f32 = 240.;

/// The command of the Copy button.
const COPY_COMMAND: &str = "config-error.copy";

fn member(key: Option<&str>, size: LayoutSize, content: ContentSpec) -> MemberSpec {
    MemberSpec {
        key: key.map(str::to_owned),
        size,
        focused: key.is_some(),
        title: None,
        close: None,
        limit: None,
        resize: None,
        content,
    }
}

fn label(text: String, size: Option<f32>, color: &str) -> MemberSpec {
    member(
        None,
        LayoutSize::Auto,
        ContentSpec::Controls {
            items: vec![ControlItem::Label {
                text: LabelText::Plain(text),
                size,
                color: Some(color.to_owned()),
                font_weight: size.map(|_| 600),
                font_style: None,
                underline: false,
                selectable: true,
            }],
            align: RowAlign::Start,
            wrap: true,
        },
    )
}

fn button(label: &str, command: &str, primary: bool) -> ControlItem {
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

/// The layout of `diagnostic`: the phase and location, its cause and stack
/// in a read-only editor, and the Copy and Quit buttons.
fn layout(diagnostic: &ConfigDiagnostic, buffer: Entity<Buffer>) -> GroupSpec {
    let phase = diagnostic
        .phase
        .map(|phase| phase.label())
        .unwrap_or("Discovery");
    let mut location = diagnostic.path.display().to_string();
    for part in [diagnostic.line, diagnostic.column].into_iter().flatten() {
        location.push_str(&format!(":{part}"));
    }
    GroupSpec {
        arrangement: Arrangement::Column,
        max_width: None,
        continuous: false,
        dividers: false,
        tabs: Default::default(),
        members: vec![
            label(
                "Personal configuration failed".to_owned(),
                Some(1.25),
                color::TEXT,
            ),
            label(format!("{phase} · {location}"), None, color::TEXT_MUTED),
            member(
                Some("diagnostic"),
                LayoutSize::Pixels(EDITOR_HEIGHT),
                ContentSpec::Editor {
                    buffer,
                    document: None,
                    placeholder: None,
                    view: None,
                    frame: true,
                    follow: false,
                },
            ),
            member(
                None,
                LayoutSize::Auto,
                ContentSpec::Controls {
                    items: vec![
                        button("Copy", COPY_COMMAND, false),
                        button("Quit", crate::app::commands::dispatch::QUIT_COMMAND, true),
                    ],
                    align: RowAlign::Start,
                    wrap: true,
                },
            ),
        ],
    }
}

/// The text the diagnostic's editor shows: the cause, then the stack.
fn text(diagnostic: &ConfigDiagnostic) -> String {
    match &diagnostic.stack {
        Some(stack) => format!("{}\n{stack}", diagnostic.cause),
        None => diagnostic.cause.clone(),
    }
}

/// Open the window for `diagnostic`, the application's only window.
pub(super) fn open(diagnostic: ConfigDiagnostic, cx: &mut App) {
    let buffer = cx.new(|_| Buffer::new(BufferModel::from_read_only_text(text(&diagnostic))));
    let spec = FloatingSpec {
        id: "config-error",
        layout: layout(&diagnostic, buffer),
        width: WIDTH,
        on_command: Some(std::rc::Rc::new(move |command, cx| {
            if command.name.as_ref() != COPY_COMMAND {
                return false;
            }
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(diagnostic.clipboard_text()));
            true
        })),
        quit_on_close: true,
    };
    cx.activate(true);
    let opening: Task<anyhow::Result<WindowHandle<FloatingWindow>>> =
        super::floating::open(spec, cx);
    opening.detach_and_log_err(cx);
}
