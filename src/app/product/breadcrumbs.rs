//! The dropdown a click on a breadcrumb segment opens: a native list of the
//! segment's directory, anchored under the segment. It holds focus in the
//! `Popup` layer, narrows its rows as the user types, and opens the file of
//! the chosen row.

use super::*;
use crate::app::picker::{PickerEntry, PickerRowContent, picker_row};
use knot_model::{
    breadcrumbs::Segment,
    filesystem::ResourceKind,
    popup_list::{EscapeOutcome, ListPopup, Listing},
};

/// The narrowest and widest a dropdown is, at 100% zoom.
const MIN_WIDTH: f32 = 180.;
const MAX_WIDTH: f32 = 360.;
/// The height of a row, at 100% zoom.
const ROW_HEIGHT: f32 = 22.;
/// The most rows a dropdown shows before it scrolls.
const MAX_ROWS: f32 = 14.;

/// An open breadcrumb dropdown and the editor tab it belongs to.
pub(super) struct BreadcrumbDropdown {
    pub(super) list: ListPopup,
    anchor: Point<Pixels>,
    pane: PaneId,
    tab: TabId,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _blur: Subscription,
    _listing: Task<()>,
}

/// Open the dropdown of a clicked breadcrumb segment in the window that
/// shows it.
pub(crate) fn open_breadcrumb_dropdown(click: crate::app::editor::BreadcrumbClick, cx: &mut App) {
    let Some(window) = cx
        .try_global::<ApplicationWindows>()
        .and_then(|windows| windows.in_native_window(click.window))
    else {
        return;
    };
    let _ = cx.update_window(click.window, |_, native_window, cx| {
        window.update(cx, |window, cx| {
            window.open_breadcrumb_dropdown(&click, native_window, cx)
        })
    });
}

impl KnotWindow {
    fn open_breadcrumb_dropdown(
        &mut self,
        click: &crate::app::editor::BreadcrumbClick,
        native_window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(focus) = click.focus.upgrade() else {
            return;
        };
        let workbench = self.workbench.read(cx);
        let Some((pane, tab)) = workbench.panes().iter().find_map(|pane| {
            pane.tabs().iter().find_map(|tab| {
                let view = workbench.command_view(tab)?;
                (view.focus_handle(cx) == focus).then(|| (pane.id(), tab.id()))
            })
        }) else {
            return;
        };
        let current = click.segment.file.then(|| click.current.clone());
        self.show_breadcrumb_dropdown(
            click.segment.clone(),
            current,
            pane,
            tab,
            click.anchor,
            native_window,
            cx,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn show_breadcrumb_dropdown(
        &mut self,
        segment: Segment,
        current: Option<knot_model::resource::ResourceUri>,
        pane: PaneId,
        tab: TabId,
        anchor: Point<Pixels>,
        native_window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.breadcrumb_generation += 1;
        let generation = self.breadcrumb_generation;
        let styles = knot_model::matching::styles_from_names(&crate::app::settings::strings(
            crate::app::settings::COMPLETION_STYLES,
            cx,
        ));
        let list = ListPopup::new(segment.directory.clone(), current, generation, styles);
        let providers = Self::filesystems(cx);
        let policy = crate::app::settings::files_ignore_policy(cx);
        let directory = segment.directory.to_string();
        let listing = cx.spawn(async move |this, cx| {
            let result = knot_model::files::list(providers, &directory, &policy)
                .await
                .map_err(|error| error.to_string());
            this.update(cx, |this, cx| {
                this.apply_breadcrumb_listing(generation, result, cx)
            })
            .ok();
        });
        let focus = cx.focus_handle();
        let blur = cx.on_blur(&focus, native_window, |this, _, cx| {
            this.close_breadcrumb_dropdown(false, cx)
        });
        focus.focus(native_window, cx);
        self.breadcrumb_dropdown = Some(BreadcrumbDropdown {
            list,
            anchor,
            pane,
            tab,
            focus,
            scroll: ScrollHandle::new(),
            _blur: blur,
            _listing: listing,
        });
        self.set_focus(Focus::Popup, cx);
        cx.notify();
    }

    /// Show a finished listing, if the dropdown it was for is still open.
    pub(super) fn apply_breadcrumb_listing(
        &mut self,
        generation: u64,
        result: Result<Vec<knot_model::files::ListedEntry>, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(dropdown) = self.breadcrumb_dropdown.as_mut() else {
            return;
        };
        if dropdown.list.apply_listing(generation, result) {
            Self::scroll_to_selection(dropdown);
            cx.notify();
        }
    }

    fn scroll_to_selection(dropdown: &BreadcrumbDropdown) {
        if let Some(selected) = dropdown.list.selected() {
            dropdown.scroll.scroll_to_item(selected);
        }
    }

    /// Close the dropdown, and give the editor focus back when `refocus`.
    fn close_breadcrumb_dropdown(&mut self, refocus: bool, cx: &mut Context<Self>) {
        if self.breadcrumb_dropdown.take().is_none() {
            return;
        }
        if refocus || self.focus == Focus::Popup {
            self.close_popup_focus(cx);
        }
        cx.notify();
    }

    fn breadcrumb_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dropdown) = self.breadcrumb_dropdown.as_mut() else {
            return;
        };
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        match keystroke.key.as_str() {
            "escape" => {
                if dropdown.list.escape() == EscapeOutcome::Close {
                    self.close_breadcrumb_dropdown(true, cx);
                }
            }
            "up" => dropdown.list.move_selection(-1),
            "down" => dropdown.list.move_selection(1),
            "pageup" => dropdown.list.move_selection(-(MAX_ROWS as isize)),
            "pagedown" => dropdown.list.move_selection(MAX_ROWS as isize),
            "home" => dropdown.list.select(0),
            "end" => dropdown
                .list
                .select(dropdown.list.visible().len().saturating_sub(1)),
            "backspace" => dropdown.list.backspace(),
            "enter" => {
                let selected = dropdown.list.selected();
                if let Some(index) = selected {
                    self.activate_breadcrumb_row(index, modifiers.shift, cx);
                }
            }
            _ => match keystroke.key_char.as_deref() {
                Some(text)
                    if !modifiers.control
                        && !modifiers.alt
                        && !modifiers.platform
                        && !text.chars().any(char::is_control) =>
                {
                    dropdown.list.type_text(text)
                }
                _ => return,
            },
        }
        if let Some(dropdown) = self.breadcrumb_dropdown.as_ref() {
            Self::scroll_to_selection(dropdown);
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Open the file of the visible row `index`, in a split to the right
    /// when `to_the_side`. A folder row does nothing.
    fn activate_breadcrumb_row(&mut self, index: usize, to_the_side: bool, cx: &mut Context<Self>) {
        let Some(dropdown) = self.breadcrumb_dropdown.as_ref() else {
            return;
        };
        let Some(listed) = dropdown.list.entry(index) else {
            return;
        };
        if listed.entry.kind == ResourceKind::Directory {
            return;
        }
        let uri = listed.entry.uri.clone();
        let (pane, tab) = (dropdown.pane, dropdown.tab);
        self.close_breadcrumb_dropdown(true, cx);
        let (pane, tab, preview) = if to_the_side {
            if !self.split_pane(
                pane,
                SplitDirection::Horizontal,
                knot_model::workbench::SplitPlacement::After,
                cx,
            ) {
                return;
            }
            let workbench = self.workbench.read(cx);
            let Some(created) = workbench.focused_pane() else {
                return;
            };
            (created.id(), created.active_tab_id(), false)
        } else {
            (pane, tab, true)
        };
        if self.workbench.read(cx).tab(pane, tab).is_none() {
            return;
        }
        let target = OpenTarget::at(cx.entity().downgrade(), &self.workbench, pane, tab, cx);
        self.start_resource_operation(
            OpenRequest::from_uri_for_product(uri),
            target,
            operations::OpenOptions {
                replace_target: to_the_side,
                preview,
                kind: Some(ResourceKind::File),
                ..Default::default()
            },
            |_, _| {},
            cx,
        );
    }

    /// The open dropdown, painted above the window's content.
    pub(super) fn render_breadcrumb_dropdown(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::app::convert::ThemePaint as _;
        use crate::app::theme::{color, theme};
        let dropdown = self.breadcrumb_dropdown.as_ref()?;
        let theme = theme(cx);
        let muted = theme.paint_color(color::TEXT_MUTED);
        let height = ROW_HEIGHT * crate::app::zoom::factor(cx);
        let list = &dropdown.list;
        let rows: Vec<AnyElement> = match list.listing() {
            Listing::Loading => vec![message("Loading…", muted)],
            Listing::Failed(error) => {
                vec![message(error, theme.paint_color(color::ERROR))]
            }
            Listing::Ready(_) if list.visible().is_empty() => {
                let text = if list.query().is_empty() {
                    "Empty folder"
                } else {
                    "No matches"
                };
                vec![message(text, muted)]
            }
            Listing::Ready(_) => list
                .visible()
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    let listed = list.entry(index).expect("a visible row has an entry");
                    let name = listed.entry.name.clone();
                    let directory = listed.entry.kind == ResourceKind::Directory;
                    let entry = PickerEntry {
                        label: name.clone(),
                        icon: Some(if directory {
                            knot_protocol::IconRef::Folder { folder: name }
                        } else {
                            knot_protocol::IconRef::File { file: name }
                        }),
                        ..PickerEntry::default()
                    };
                    let window = cx.entity().downgrade();
                    picker_row(
                        PickerRowContent {
                            entry: &entry,
                            label_matches: &row.ranges,
                            description_matches: &[],
                            badge_slot: false,
                            compact: true,
                        },
                        index,
                        list.selected() == Some(index),
                        height,
                        move |event, _, cx| {
                            let side = event.modifiers().shift;
                            let _ = window.update(cx, |this, cx| {
                                if let Some(dropdown) = this.breadcrumb_dropdown.as_mut() {
                                    dropdown.list.select(index);
                                }
                                this.activate_breadcrumb_row(index, side, cx)
                            });
                        },
                        cx,
                    )
                    .when(listed.ignored, |row| row.opacity(0.5))
                    .into_any_element()
                })
                .collect(),
        };
        let query = (!list.query().is_empty()).then(|| {
            div()
                .debug_selector(|| "breadcrumb-query".to_owned())
                .px_3()
                .py_0p5()
                .text_color(muted)
                .child(list.query().to_owned())
        });
        let content = div()
            .id("breadcrumb-dropdown")
            .debug_selector(|| "breadcrumb-dropdown".to_owned())
            .track_focus(&dropdown.focus)
            .on_key_down(
                cx.listener(|this, event, window, cx| this.breadcrumb_key_down(event, window, cx)),
            )
            .min_w(crate::app::zoom::rems(MIN_WIDTH))
            .max_w(crate::app::zoom::rems(MAX_WIDTH))
            .py_0p5()
            .rounded_md()
            .border_1()
            .border_color(theme.paint_color(color::POPOVER_BORDER))
            .bg(theme.paint_color(color::POPOVER_BACKGROUND))
            .text_size(crate::app::zoom::rems(
                crate::app::editor::BREADCRUMB_TEXT_SIZE,
            ))
            .shadow_md()
            .on_mouse_down_out(
                cx.listener(|this, _, _, cx| this.close_breadcrumb_dropdown(false, cx)),
            )
            .children(query)
            .child(
                div()
                    .id("breadcrumb-rows")
                    .max_h(px(height * MAX_ROWS))
                    .overflow_y_scroll()
                    .track_scroll(&dropdown.scroll)
                    .children(rows),
            );
        Some(
            deferred(
                anchored()
                    .position(dropdown.anchor)
                    .snap_to_window_with_margin(px(8.))
                    .child(content),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}

fn message(text: impl Into<SharedString>, color: Hsla) -> AnyElement {
    div()
        .px_3()
        .py_0p5()
        .text_color(color)
        .child(text.into())
        .into_any_element()
}
