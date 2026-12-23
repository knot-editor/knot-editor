//! The anchored list dropdown. A click on a breadcrumb segment opens a list
//! of the segment's directory, or a symbol segment's siblings, under the
//! segment, and opens the file or jumps to the symbol of the chosen row. A
//! controls dropdown opens its choices under its button and reports the
//! chosen one. The dropdown holds focus in the `Popup` layer and narrows its
//! rows as the user types.

use super::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use crate::app::design_system;
use crate::app::picker::{PickerEntry, PickerRowContent, picker_row};
use crate::app::prepaint::PrepaintExt as _;
use crate::app::scrollbar;
use crate::app::zoom;
use knot_model::{
    filesystem::ResourceKind,
    popup_list::{Choice, EscapeOutcome, ListPopup, Listing, PopupEntry, PopupStack},
};
use knot_protocol::CommandOutcome;

/// The narrowest and widest a dropdown is, at 100% zoom.
const MIN_WIDTH: f32 = 180.;
/// The narrowest a list with two-line rows is, at 100% zoom.
const TWO_LINE_MIN_WIDTH: f32 = 260.;
const MAX_WIDTH: f32 = 360.;
/// The height of a row, and of one with a second line, at 100% zoom.
const ROW_HEIGHT: f32 = 24.;
const TWO_LINE_ROW_HEIGHT: f32 = 44.;
/// The space between rows with a second line, at 100% zoom.
const TWO_LINE_ROW_GAP: f32 = 2.;
/// The most rows a dropdown shows before it scrolls.
const MAX_ROWS: f32 = 14.;

/// Where one list of a dropdown was last painted.
#[derive(Clone, Default)]
pub(super) struct LevelLayout {
    pub(super) card: Bounds<Pixels>,
    pub(super) rows: Vec<Bounds<Pixels>>,
    pub(super) scroll: ScrollHandle,
    scrollbar_drag: Rc<Cell<Option<scrollbar::Drag>>>,
}

/// What opened a dropdown, and what its rows lead to.
enum DropdownSource {
    /// A breadcrumb segment of the editor of a tab.
    Breadcrumbs {
        /// The path and the segment whose list is open.
        click: Box<crate::app::editor::BreadcrumbClick>,
        pane: PaneId,
        tab: TabId,
    },
    /// A controls dropdown, whose list hangs from the bottom right of its
    /// button, or rises from its top right when there is no room below.
    Choices {
        button: Bounds<Pixels>,
        choose: Rc<ChooseFn>,
    },
}

/// Reports the ID of the chosen choice.
type ChooseFn = dyn Fn(String, &mut App);

/// An open dropdown.
pub(super) struct ListDropdown {
    pub(super) list: PopupStack,
    source: DropdownSource,
    /// The native window it shows in: the window's own, or its modal's
    /// dialog.
    window: AnyWindowHandle,
    focus: FocusHandle,
    /// One entry per list of `list`, kept in step by [`Self::sync_layout`].
    pub(super) layout: Rc<RefCell<Vec<LevelLayout>>>,
    _blur: Subscription,
    listings: Vec<Task<()>>,
}

impl ListDropdown {
    /// The breadcrumb segments a breadcrumb dropdown moves along.
    #[cfg(test)]
    pub(super) fn breadcrumb_click(&self) -> Option<&crate::app::editor::BreadcrumbClick> {
        match &self.source {
            DropdownSource::Breadcrumbs { click, .. } => Some(click),
            DropdownSource::Choices { .. } => None,
        }
    }

    /// Drop what belongs to lists that closed.
    fn sync_levels(&mut self) {
        self.listings.truncate(self.list.levels().len());
        self.sync_layout();
    }

    fn sync_layout(&self) {
        self.layout
            .borrow_mut()
            .resize_with(self.list.levels().len(), LevelLayout::default);
    }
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

/// Open a list of `choices` in the native window `handle` under `button`;
/// choosing one calls `choose` with its ID.
pub(crate) fn open_choice_dropdown(
    handle: AnyWindowHandle,
    button: Bounds<Pixels>,
    choices: Vec<Choice>,
    choose: impl Fn(String, &mut App) + 'static,
    cx: &mut App,
) {
    let Some(window) = cx
        .try_global::<ApplicationWindows>()
        .and_then(|windows| windows.in_native_window(handle))
    else {
        return;
    };
    let _ = cx.update_window(handle, |_, native_window, cx| {
        window.update(cx, |window, cx| {
            let list = PopupStack::new(ListPopup::choices(choices, KnotWindow::match_styles(cx)));
            let source = DropdownSource::Choices {
                button,
                choose: Rc::new(choose),
            };
            window.show_list_dropdown(list, source, Task::ready(()), native_window, cx);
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
        self.show_breadcrumb_dropdown(click.clone(), pane, tab, native_window, cx);
    }

    /// Open the dropdown of the file's segment in the editor of the captured
    /// tab, as the Jump to Breadcrumbs command does.
    pub(super) fn jump_to_breadcrumbs(
        &mut self,
        tab: TargetTab,
        native_window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), CommandOutcome> {
        let workbench = self.workbench.read(cx);
        let editor = workbench
            .tab(tab.pane, tab.tab)
            .and_then(|tab| workbench.editor(tab))
            .ok_or(CommandOutcome::Unavailable)?;
        let click = editor
            .read(cx)
            .breadcrumb_click(None, native_window, cx)
            .ok_or(CommandOutcome::Unavailable)?;
        self.show_breadcrumb_dropdown(click, tab.pane, tab.tab, native_window, cx);
        Ok(())
    }

    fn show_breadcrumb_dropdown(
        &mut self,
        click: crate::app::editor::BreadcrumbClick,
        pane: PaneId,
        tab: TabId,
        native_window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (list, listing) = self.breadcrumb_stack(&click, cx);
        let source = DropdownSource::Breadcrumbs {
            click: Box::new(click),
            pane,
            tab,
        };
        self.show_list_dropdown(list, source, listing, native_window, cx);
    }

    fn show_list_dropdown(
        &mut self,
        list: PopupStack,
        source: DropdownSource,
        listing: Task<()>,
        native_window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        let blur = cx.on_blur(&focus, native_window, |this, _, cx| {
            this.close_list_dropdown(false, cx)
        });
        focus.focus(native_window, cx);
        let dropdown = ListDropdown {
            list,
            source,
            window: native_window.window_handle(),
            focus,
            layout: Rc::default(),
            _blur: blur,
            listings: vec![listing],
        };
        dropdown.sync_layout();
        self.list_dropdown = Some(dropdown);
        self.set_focus(Focus::Popup, cx);
        cx.notify();
    }

    fn match_styles(cx: &App) -> Vec<knot_model::matching::MatchStyle> {
        knot_model::matching::styles_from_names(&crate::app::settings::strings(
            crate::app::settings::COMPLETION_STYLES,
            cx,
        ))
    }

    /// The list of the segment `click` selects, and the task listing it.
    fn breadcrumb_stack(
        &mut self,
        click: &crate::app::editor::BreadcrumbClick,
        cx: &mut Context<Self>,
    ) -> (PopupStack, Task<()>) {
        self.dropdown_generation += 1;
        let generation = self.dropdown_generation;
        let styles = Self::match_styles(cx);
        if let Some(symbol) = click
            .index
            .checked_sub(click.path.len())
            .and_then(|index| click.symbols.get(index))
        {
            let (siblings, current) =
                knot_model::breadcrumbs::siblings(&click.symbol_tree, &symbol.path);
            let list = PopupStack::new(ListPopup::symbols(siblings, Some(current), styles));
            return (list, Task::ready(()));
        }
        let segment = &click.path[click.index];
        let current = segment.file.then(|| click.current.clone());
        let list = PopupStack::new(ListPopup::new(
            segment.directory.clone(),
            current,
            generation,
            styles,
        ));
        let listing = self.spawn_breadcrumb_listing(segment.directory.to_string(), generation, cx);
        (list, listing)
    }

    /// Show the list of the segment `delta` places along the path, if there
    /// is one.
    fn move_breadcrumb_segment(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(ListDropdown {
            source: DropdownSource::Breadcrumbs { click, .. },
            ..
        }) = self.list_dropdown.as_mut()
        else {
            return;
        };
        let Some(index) = click
            .index
            .checked_add_signed(delta)
            .filter(|index| *index < click.path.len() + click.symbols.len())
        else {
            return;
        };
        click.index = index;
        let click = click.clone();
        let (list, listing) = self.breadcrumb_stack(&click, cx);
        let Some(dropdown) = self.list_dropdown.as_mut() else {
            return;
        };
        dropdown.list = list;
        dropdown.listings = vec![listing];
        dropdown.layout.borrow_mut().clear();
        dropdown.sync_layout();
        cx.notify();
    }

    fn spawn_breadcrumb_listing(
        &self,
        directory: String,
        generation: u64,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let providers = Self::filesystems(cx);
        let policy = crate::app::settings::files_ignore_policy(cx);
        cx.spawn(async move |this, cx| {
            let result = knot_model::files::list(providers, &directory, &policy)
                .await
                .map_err(|error| error.to_string());
            this.update(cx, |this, cx| {
                this.apply_breadcrumb_listing(generation, result, cx)
            })
            .ok();
        })
    }

    /// Open the folder of the visible row `row` of list `level` as a nested
    /// list. A file row only becomes selected, and nothing opens.
    fn open_breadcrumb_folder(&mut self, level: usize, row: usize, cx: &mut Context<Self>) -> bool {
        self.dropdown_generation += 1;
        let generation = self.dropdown_generation;
        let Some(dropdown) = self.list_dropdown.as_mut() else {
            return false;
        };
        if !dropdown.list.open_folder(level, row, generation) {
            return false;
        }
        let listing = match dropdown.list.innermost().directory() {
            Some(directory) => {
                let directory = directory.to_string();
                self.spawn_breadcrumb_listing(directory, generation, cx)
            }
            None => Task::ready(()),
        };
        let Some(dropdown) = self.list_dropdown.as_mut() else {
            return false;
        };
        // Tasks of the lists that just closed are dropped with them.
        dropdown.listings.truncate(level + 1);
        dropdown.listings.push(listing);
        dropdown.sync_levels();
        cx.notify();
        true
    }

    /// Show a finished listing, if the dropdown it was for is still open.
    pub(super) fn apply_breadcrumb_listing(
        &mut self,
        generation: u64,
        result: Result<Vec<knot_model::files::ListedEntry>, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(dropdown) = self.list_dropdown.as_mut() else {
            return;
        };
        if dropdown.list.apply_listing(generation, result) {
            Self::scroll_to_selection(dropdown);
            cx.notify();
        }
    }

    /// Scroll every list to its selected row.
    fn scroll_to_selection(dropdown: &ListDropdown) {
        for (level, layout) in dropdown
            .list
            .levels()
            .iter()
            .zip(dropdown.layout.borrow().iter())
        {
            if let Some(selected) = level.selected() {
                layout.scroll.scroll_to_item(selected);
            }
        }
    }

    /// Close the dropdown, and give the editor focus back when `refocus`.
    fn close_list_dropdown(&mut self, refocus: bool, cx: &mut Context<Self>) {
        if self.list_dropdown.take().is_none() {
            return;
        }
        if refocus || self.focus == Focus::Popup {
            self.close_popup_focus(cx);
        }
        cx.notify();
    }

    fn dropdown_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(dropdown) = self.list_dropdown.as_mut() else {
            return;
        };
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let level = dropdown.list.levels().len() - 1;
        let list = dropdown.list.innermost_mut();
        match keystroke.key.as_str() {
            "escape" => match dropdown.list.escape() {
                EscapeOutcome::Close => self.close_list_dropdown(true, cx),
                EscapeOutcome::ClosedLevel => dropdown.sync_levels(),
                EscapeOutcome::ClearedQuery => {}
            },
            // Left of the outermost list, and Right of a file, move along the
            // path.
            "left" => {
                if dropdown.list.close_innermost() {
                    dropdown.sync_levels();
                } else {
                    self.move_breadcrumb_segment(-1, cx);
                }
            }
            "right" => {
                if let Some(index) = list.selected()
                    && !self.open_breadcrumb_folder(level, index, cx)
                    && level == 0
                {
                    self.move_breadcrumb_segment(1, cx);
                }
            }
            "up" => list.move_selection(-1),
            "down" => list.move_selection(1),
            "pageup" => list.move_selection(-(MAX_ROWS as isize)),
            "pagedown" => list.move_selection(MAX_ROWS as isize),
            "home" => list.select(0),
            "end" => list.select(list.visible().len().saturating_sub(1)),
            "backspace" => list.backspace(),
            "enter" => {
                if let Some(index) = list.selected() {
                    self.activate_dropdown_row(level, index, modifiers.shift, cx);
                }
            }
            _ => match keystroke.key_char.as_deref() {
                Some(text)
                    if !modifiers.control
                        && !modifiers.alt
                        && !modifiers.platform
                        && !text.chars().any(char::is_control) =>
                {
                    list.type_text(text)
                }
                _ => return,
            },
        }
        if let Some(dropdown) = self.list_dropdown.as_ref() {
            Self::scroll_to_selection(dropdown);
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Open the visible row `index` of list `level`: a folder as a nested
    /// list, a file in its tab, or in a split to the right when
    /// `to_the_side`; or report the chosen choice.
    fn activate_dropdown_row(
        &mut self,
        level: usize,
        index: usize,
        to_the_side: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(dropdown) = self.list_dropdown.as_ref() else {
            return;
        };
        let Some(listed) = dropdown
            .list
            .levels()
            .get(level)
            .and_then(|list| list.entry(index))
        else {
            return;
        };
        let (pane, tab) = match &dropdown.source {
            DropdownSource::Breadcrumbs { pane, tab, .. } => (*pane, *tab),
            DropdownSource::Choices { choose, .. } => {
                let PopupEntry::Choice(choice) = listed else {
                    return;
                };
                let (choose, id) = (choose.clone(), choice.id.clone());
                self.close_list_dropdown(true, cx);
                cx.defer(move |cx| choose(id, cx));
                return;
            }
        };
        let uri = match listed {
            PopupEntry::Resource(listed) if listed.entry.kind == ResourceKind::Directory => {
                self.open_breadcrumb_folder(level, index, cx);
                return;
            }
            PopupEntry::Resource(listed) => listed.entry.uri.clone(),
            PopupEntry::Symbol(symbol) => {
                let offset = symbol.name_range.start;
                self.close_list_dropdown(true, cx);
                self.go_to_breadcrumb_symbol(pane, tab, offset, cx);
                return;
            }
            PopupEntry::Choice(_) => return,
        };
        self.close_list_dropdown(true, cx);
        let (pane, tab, preview) = if to_the_side {
            let split = self.split_pane(
                pane,
                SplitDirection::Horizontal,
                knot_model::workbench::SplitPlacement::After,
                cx,
            );
            if split.is_err() {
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

    /// Move the caret of the editor of `tab` to `offset`.
    fn go_to_breadcrumb_symbol(
        &mut self,
        pane: PaneId,
        tab: TabId,
        offset: usize,
        cx: &mut Context<Self>,
    ) {
        let workbench = self.workbench.read(cx);
        let Some(editor) = workbench
            .tab(pane, tab)
            .and_then(|tab| workbench.editor(tab))
            .cloned()
        else {
            return;
        };
        editor.update(cx, |editor, cx| editor.go_to_symbol(offset, cx));
    }

    /// The open dropdown's lists, painted above the window's content.
    pub(super) fn render_list_dropdown(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dropdown = self
            .list_dropdown
            .as_ref()
            .filter(|dropdown| dropdown.window == window.window_handle())?;
        let layout = dropdown.layout.borrow().clone();
        let viewport = window.viewport_size();
        let zoom = crate::app::zoom::factor(cx);
        let max_width = MAX_WIDTH * zoom;
        let last = dropdown.list.levels().len() - 1;
        // Each list sits inside the one before it, so the whole dropdown is
        // one focus scope.
        let mut nested = None;
        for level in (0..=last).rev() {
            // A nested list opens beside the row of its parent, on the other
            // side when there is no room.
            let (position, anchor) = if level == 0 {
                match &dropdown.source {
                    DropdownSource::Breadcrumbs { click, .. } => {
                        (click.anchors[click.index], Anchor::TopLeft)
                    }
                    DropdownSource::Choices { button, .. } => {
                        Self::choices_position(dropdown, *button, viewport.height, cx)
                    }
                }
            } else {
                let parent = &dropdown.list.levels()[level - 1];
                let row = parent
                    .selected()
                    .and_then(|index| layout.get(level - 1)?.rows.get(index).copied())
                    .unwrap_or_default();
                // The first row of the nested list lines up with the parent's.
                let top = row.top() - px(1. + 4. * zoom);
                if row.right() + px(max_width) > viewport.width && row.left() > px(max_width) {
                    let gap = px(design_system::popup::GAP);
                    (point(row.left() - gap, top), Anchor::TopRight)
                } else {
                    let gap = px(design_system::popup::GAP);
                    (point(row.right() + gap, top), Anchor::TopLeft)
                }
            };
            nested = Some(self.render_breadcrumb_list(
                dropdown,
                level,
                position,
                anchor,
                nested.take(),
                cx,
            ));
        }
        nested
    }

    /// Under the bottom right of `button`, or above its top right when the
    /// list, at its full length, would not fit below.
    fn choices_position(
        dropdown: &ListDropdown,
        button: Bounds<Pixels>,
        viewport: Pixels,
        cx: &App,
    ) -> (Point<Pixels>, Anchor) {
        let list = dropdown.list.innermost();
        let count = match list.listing() {
            Listing::Ready(entries) => entries.len(),
            _ => 1,
        };
        let height = px(Self::row_height(list, cx) * (count as f32).min(MAX_ROWS) + 10.);
        let gap = px(design_system::popup::GAP);
        if button.bottom() + gap + height > viewport && button.top() > height {
            (
                point(button.right(), button.top() - gap),
                Anchor::BottomRight,
            )
        } else {
            (
                point(button.right(), button.bottom() + gap),
                Anchor::TopRight,
            )
        }
    }

    /// Whether a choice of `list` has a second line.
    fn two_lines(list: &ListPopup) -> bool {
        matches!(list.listing(), Listing::Ready(entries)
            if entries.iter().any(|entry| matches!(entry, PopupEntry::Choice(choice) if choice.detail.is_some())))
    }

    /// The height of a row of `list`, taller when a choice has a second
    /// line.
    fn row_height(list: &ListPopup, cx: &App) -> f32 {
        crate::app::zoom::factor(cx)
            * if Self::two_lines(list) {
                TWO_LINE_ROW_HEIGHT
            } else {
                ROW_HEIGHT
            }
    }

    fn render_breadcrumb_list(
        &self,
        dropdown: &ListDropdown,
        level: usize,
        position: Point<Pixels>,
        anchor: Anchor,
        nested: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::app::convert::ThemePaint as _;
        use crate::app::theme::{color, theme};
        let theme = theme(cx);
        let muted = theme.paint_color(color::TEXT_MUTED);
        let list = &dropdown.list.levels()[level];
        let height = Self::row_height(list, cx);
        let layout = dropdown.layout.clone();
        let (scroll, scrollbar_drag) = {
            let layout = &layout.borrow()[level];
            (layout.scroll.clone(), layout.scrollbar_drag.clone())
        };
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
                    let name = listed.name().to_owned();
                    let (icon, ignored, description, detail) = match listed {
                        PopupEntry::Resource(listed) => (
                            Some(if listed.entry.kind == ResourceKind::Directory {
                                knot_protocol::IconRef::Folder {
                                    folder: name.clone(),
                                }
                            } else {
                                knot_protocol::IconRef::File { file: name.clone() }
                            }),
                            listed.ignored,
                            None,
                            None,
                        ),
                        PopupEntry::Symbol(symbol) => (
                            Some(knot_protocol::IconRef::Name(symbol.kind.icon())),
                            false,
                            None,
                            None,
                        ),
                        PopupEntry::Choice(choice) => (
                            None,
                            false,
                            choice.description.clone(),
                            choice.detail.clone(),
                        ),
                    };
                    let entry = PickerEntry {
                        label: name,
                        description,
                        detail,
                        icon,
                        ..PickerEntry::default()
                    };
                    let window = cx.entity().downgrade();
                    let place = layout.clone();
                    picker_row(
                        PickerRowContent {
                            entry: &entry,
                            label_matches: &row.ranges,
                            description_matches: &[],
                            badge_slot: false,
                            badge_at_end: false,
                            compact: true,
                        },
                        index,
                        list.selected() == Some(index),
                        height,
                        move |event, _, cx| {
                            let side = event.modifiers().shift;
                            let _ = window.update(cx, |this, cx| {
                                this.activate_dropdown_row(level, index, side, cx)
                            });
                        },
                        cx,
                    )
                    .when(ignored, |row| row.opacity(design_system::opacity::MUTED))
                    .on_prepaint(move |bounds, _, _| {
                        if let Some(level) = place.borrow_mut().get_mut(level) {
                            if level.rows.len() <= index {
                                level.rows.resize(index + 1, Bounds::default());
                            }
                            level.rows[index] = bounds;
                        }
                    })
                    .into_any_element()
                })
                .collect(),
        };
        let query = (!list.query().is_empty()).then(|| {
            div()
                .debug_selector(move || format!("breadcrumb-query-{level}"))
                .px(zoom::rems(design_system::space::XL))
                .py(zoom::rems(design_system::space::XXS))
                .text_color(muted)
                .child(list.query().to_owned())
        });
        let place = layout.clone();
        let outside = layout.clone();
        let content =
            div()
                .id(("breadcrumb-dropdown", level))
                .debug_selector(move || format!("breadcrumb-dropdown-{level}"))
                .when(level == 0, |card| {
                    card.track_focus(&dropdown.focus).on_key_down(cx.listener(
                        |this, event, window, cx| this.dropdown_key_down(event, window, cx),
                    ))
                })
                // A click in a nested list keeps the focus on the dropdown.
                .when(level > 0, |card| {
                    let focus = dropdown.focus.clone();
                    card.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        focus.focus(window, cx);
                        window.prevent_default();
                    })
                })
                .min_w(crate::app::zoom::rems(if Self::two_lines(list) {
                    TWO_LINE_MIN_WIDTH
                } else {
                    MIN_WIDTH
                }))
                .max_w(crate::app::zoom::rems(MAX_WIDTH))
                .py(zoom::rems(design_system::space::XS))
                .rounded(zoom::rems(design_system::radius::MD))
                .border_1()
                .border_color(theme.paint_color(color::POPOVER_BORDER))
                .bg(theme.paint_color(color::POPOVER_BACKGROUND))
                .text_size(crate::app::zoom::rems(
                    crate::app::editor::BREADCRUMB_TEXT_SIZE,
                ))
                .shadow_md()
                .on_prepaint(move |bounds, _, _| {
                    if let Some(level) = place.borrow_mut().get_mut(level) {
                        level.card = bounds;
                    }
                })
                // A click on none of the lists dismisses them all.
                .on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if !outside
                        .borrow()
                        .iter()
                        .any(|level| level.card.contains(&event.position))
                    {
                        this.close_list_dropdown(false, cx)
                    }
                }))
                .children(query)
                .child(
                    div()
                        .relative()
                        .child(
                            div()
                                .id(("breadcrumb-rows", level))
                                .when(Self::two_lines(list), |rows| {
                                    rows.flex()
                                        .flex_col()
                                        .gap(crate::app::zoom::rems(TWO_LINE_ROW_GAP))
                                })
                                .max_h(px(height * MAX_ROWS))
                                .overflow_y_scroll()
                                .track_scroll(&scroll)
                                .children(rows),
                        )
                        .child(scrollbar::overlay(scroll, scrollbar_drag)),
                )
                .children(nested);
        deferred(
            anchored()
                .position(position)
                .anchor(anchor)
                .snap_to_window_with_margin(px(design_system::popup::WINDOW_MARGIN))
                .child(
                    div()
                        .child(content)
                        .on_prepaint(crate::app::web_view::overlay),
                ),
        )
        .with_priority(1 + level)
        .into_any_element()
    }
}

fn message(text: impl Into<SharedString>, color: Hsla) -> AnyElement {
    div()
        .px(zoom::rems(design_system::space::XL))
        .py(zoom::rems(design_system::space::XXS))
        .text_color(color)
        .child(text.into())
        .into_any_element()
}
