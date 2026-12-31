//! Rendering of the window's panes, split layout, dividers, and extension report.

use super::*;
use crate::app::convert::ThemePaint as _;
use crate::app::design_system;
use crate::app::documents::{DocumentDirty, ExternalChange};
use crate::app::prepaint::PrepaintExt as _;
use crate::app::resource::ResourceUri;
use crate::app::status_bar::{BarItem, StatusItem};
use crate::app::theme::{Chrome, chrome, color, theme};
use crate::app::tree_view::TreeDrag;
use crate::app::workbench::{BottomDockLayout, ToolKind};
use crate::app::zoom;
use tab_drag::ResourceDragSource;

/// The widest a terminal tab's label gets, in rems, before it ends in an ellipsis.
const TERMINAL_TAB_MAX_WIDTH: f32 = 200.;

/// What dragging a divider resizes.
#[derive(Clone, Copy)]
pub(super) enum Divider {
    /// A side's absolute size.
    Dock(DockLocation),
    /// How a side divides between its two tool windows.
    Slots(DockLocation),
    /// The ratio of the split identified by its boundary pane.
    Split(PaneId),
}

impl KnotWindow {
    /// The workbench's areas, arranged as `workbench.bottomDockLayout`
    /// places the bottom dock; a maximized pane fills it alone.
    pub(super) fn render_workbench(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let card_background = theme(cx).paint_color(color::CARD_BACKGROUND);
        let border = theme(cx).paint_color(color::BORDER);
        let chrome = chrome(cx);
        // Cards clip their content to a rectangle, so a child's own background
        // matches the card's wherever it reaches a rounded corner.
        let card = |element: Div| {
            element
                .overflow_hidden()
                .rounded(zoom::rems(chrome.card_radius))
                .border(zoom::rems(chrome.card_border))
                .border_color(border)
                .bg(card_background)
                .child(crate::app::web_view::card_inside())
        };
        if let Some(pane) = self.maximized_pane(cx) {
            return card(div().size_full().relative())
                .child(self.render_pane(pane, cx))
                .children(self.render_editor_message(cx))
                .into_any_element();
        }
        let workbench = self.workbench.read(cx);
        let sides = DockLocation::ALL.map(|side| {
            let size = workbench.side_extent(side)?;
            let windows = workbench
                .side_tools(side)
                .into_iter()
                .flatten()
                .filter_map(|id| {
                    let layout = workbench.area_layout(Area::Tool(id))?.clone();
                    Some((id, layout, workbench.tool(id)?.share()))
                })
                .collect::<Vec<_>>();
            Some((size, windows))
        });
        let center = workbench.center().cloned();
        let center = match center {
            Some(layout) => self.render_layout(&layout, cx),
            None => {
                let shown = self.shown_empty_center(cx).cloned();
                let blank = div()
                    .id("empty-center")
                    .debug_selector(|| "empty-center".to_owned())
                    .relative()
                    .size_full();
                // A click on the registered view's blank parts focuses its
                // focused view, as a click on its rows does.
                match shown {
                    Some(layout) => blank
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                this.focus_empty_center(cx);
                                if let Some(layout) = this.shown_empty_center(cx) {
                                    let handle = layout.focus_handle(cx);
                                    if !handle.contains_focused(window, cx) {
                                        window.focus(&handle, cx);
                                    }
                                }
                            }),
                        )
                        .child(layout),
                    None => blank.track_focus(&self.empty_focus),
                }
                .child(self.empty_center_drag_geometry())
                .into_any_element()
            }
        };
        let mut docks = [None, None, None];
        for (dock, shown) in DockLocation::ALL.into_iter().zip(sides) {
            let Some((size, windows)) = shown else {
                continue;
            };
            let both = windows.len() == 2;
            let mut element = div()
                .flex_none()
                .min_w_0()
                .min_h_0()
                .flex()
                .debug_selector(move || format!("dock-{}", dock.index()))
                .map(|element| match dock {
                    DockLocation::Bottom => element.flex_row().h(px(size)).w_full(),
                    DockLocation::Left | DockLocation::Right => {
                        element.flex_col().w(px(size)).h_full()
                    }
                });
            for (index, (id, layout, share)) in windows.into_iter().enumerate() {
                if index == 1 {
                    element = element.child(self.render_divider(
                        if dock == DockLocation::Bottom {
                            SplitDirection::Horizontal
                        } else {
                            SplitDirection::Vertical
                        },
                        Divider::Slots(dock),
                        chrome,
                        cx,
                    ));
                }
                let grow = if both { share } else { 1. };
                let mut window = card(div())
                    .min_w_0()
                    .min_h_0()
                    .flex_basis(px(0.))
                    .flex_shrink(1.)
                    .debug_selector(move || format!("tool-window-{}", id.value()))
                    .child(self.render_layout(&layout, cx));
                window.style().flex_grow = Some(grow);
                element = element.child(window);
            }
            let divider = self.render_divider(dock.axis(), Divider::Dock(dock), chrome, cx);
            docks[dock.index()] = Some((element, divider));
        }
        let [left, right, bottom] = docks;
        let center = card(div())
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(center)
            .children(self.render_editor_message(cx));
        let column = |element: Div| element.flex().flex_col().min_w_0().min_h_0();
        let row = |element: Div| element.flex().flex_row().min_w_0().min_h_0();
        let sides = |element: Div, middle: Div| {
            element
                .when_some(left, |element, (dock, divider)| {
                    element.child(dock).child(divider)
                })
                .child(middle)
                .when_some(right, |element, (dock, divider)| {
                    element.child(divider).child(dock)
                })
        };
        let bottom_under = |element: Div| {
            element.when_some(bottom, |element, (dock, divider)| {
                element.child(divider).child(dock)
            })
        };
        match crate::app::settings::bottom_dock_layout(cx) {
            BottomDockLayout::Contained => {
                let middle = bottom_under(column(div()).flex_1().child(center));
                sides(row(div()).size_full(), middle).into_any_element()
            }
            BottomDockLayout::Full => {
                let upper = sides(row(div()).flex_1(), center);
                bottom_under(column(div()).size_full().child(upper)).into_any_element()
            }
        }
    }

    pub(super) fn render_layout(
        &self,
        layout: &WorkbenchLayout,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match layout {
            WorkbenchLayout::Pane(pane) => self.render_pane(*pane, cx),
            WorkbenchLayout::Split {
                direction,
                ratio,
                first,
                second,
            } => {
                let direction = *direction;
                let boundary = layout.boundary().expect("splits have a boundary");
                let child = |grow: f32| {
                    let mut element = div().min_w_0().min_h_0().flex_basis(px(0.)).flex_shrink(1.);
                    element.style().flex_grow = Some(grow);
                    element
                };
                div()
                    .flex()
                    .when(direction == SplitDirection::Horizontal, |element| {
                        element.flex_row()
                    })
                    .when(direction == SplitDirection::Vertical, |element| {
                        element.flex_col()
                    })
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .relative()
                    .child(self.split_drag_geometry(boundary))
                    .child(child(*ratio).child(self.render_layout(first, cx)))
                    .child(self.render_divider(direction, Divider::Split(boundary), chrome(cx), cx))
                    .child(child(1. - *ratio).child(self.render_layout(second, cx)))
                    .into_any_element()
            }
        }
    }

    /// Divider between two areas or split children, with a wider hit area
    /// that drags to resize: a dock's divider changes its size, a split's
    /// divider its ratio.
    pub(super) fn render_divider(
        &self,
        direction: SplitDirection,
        divider: Divider,
        chrome: Chrome,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let horizontal = direction == SplitDirection::Horizontal;
        // The handle is at least `MIN_RESIZE_HANDLE` wide; what exceeds the
        // gap overlaps the area before it, which the handle paints over.
        let handle = chrome
            .card_gap
            .max(design_system::chrome::MIN_RESIZE_HANDLE);
        let overlap = handle - chrome.card_gap;
        let element = match divider {
            Divider::Dock(dock) => div()
                .id(("dock-divider", dock.index()))
                .debug_selector(move || format!("dock-divider-{}", dock.index())),
            Divider::Slots(side) => div()
                .id(("slot-divider", side.index()))
                .debug_selector(move || format!("slot-divider-{}", side.index())),
            Divider::Split(boundary) => div()
                .id(("split-divider", boundary.value()))
                .debug_selector(move || format!("split-divider-{}", boundary.value())),
        };
        element
            .flex()
            .flex_none()
            .when(horizontal, |element| {
                element
                    .flex_row()
                    .w(zoom::rems(handle))
                    .ml(zoom::rems(-overlap))
                    .pl(zoom::rems(overlap))
                    .h_full()
                    .justify_center()
                    .cursor(CursorStyle::ResizeLeftRight)
            })
            .when(!horizontal, |element| {
                element
                    .flex_col()
                    .h(zoom::rems(handle))
                    .mt(zoom::rems(-overlap))
                    .pt(zoom::rems(overlap))
                    .w_full()
                    .items_center()
                    .cursor(CursorStyle::ResizeUpDown)
            })
            .when(
                matches!(divider, Divider::Split(_) | Divider::Slots(_)),
                |element| {
                    element.child(
                        div()
                            .when(horizontal, |element| {
                                element.w(px(design_system::size::LINE)).h_full()
                            })
                            .when(!horizontal, |element| {
                                element.h(px(design_system::size::LINE)).w_full()
                            })
                            .bg(theme(cx).paint_color(color::BORDER))
                            .hover({
                                let hover = theme(cx).paint_color(color::BORDER_HOVER);
                                move |style| style.bg(hover)
                            }),
                    )
                },
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    match divider {
                        Divider::Dock(dock) => {
                            let size = this.workbench.read(cx).side_extent(dock);
                            if let Some(size) = size {
                                this.dock_resize = Some(DockResizeDrag {
                                    dock,
                                    start_pointer: event.position,
                                    start_size: size,
                                });
                            }
                        }
                        Divider::Slots(side) => {
                            let workbench = this.workbench.read(cx);
                            let share = workbench.side_share(side);
                            let extent = this.tab_drag.borrow().side_extent(workbench, side);
                            if let (Some(share), Some(extent)) = (share, extent) {
                                this.slot_resize = Some(SlotResizeDrag {
                                    side,
                                    start_pointer: event.position,
                                    start_share: share,
                                    extent,
                                });
                            }
                        }
                        Divider::Split(boundary) => {
                            let ratio = this.workbench.read(cx).split_ratio(boundary);
                            let bounds = this.tab_drag.borrow().split_bounds(boundary);
                            if let (Some(ratio), Some(bounds)) = (ratio, bounds) {
                                this.split_resize = Some(SplitResizeDrag {
                                    boundary,
                                    horizontal,
                                    start_pointer: event.position,
                                    start_ratio: ratio,
                                    extent: if horizontal {
                                        f32::from(bounds.size.width)
                                    } else {
                                        f32::from(bounds.size.height)
                                    },
                                });
                            }
                        }
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    /// The focused pane's outline, inside the pane's edge so the card's
    /// clipping keeps it whole. It takes no layout space and no input.
    fn focus_ring(&self, cx: &App) -> Div {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .debug_selector(|| "focus-ring".to_owned())
            .rounded(zoom::rems(chrome(cx).card_radius))
            .border(zoom::rems(chrome(cx).card_border))
            .border_color(theme(cx).paint_color(color::CARD_FOCUSED_BORDER))
    }

    pub(super) fn render_pane(&self, pane_id: PaneId, cx: &mut Context<Self>) -> AnyElement {
        let workbench = self.workbench.read(cx);
        let pane = workbench.pane(pane_id).unwrap();
        let area = pane.area();
        let focused = workbench.focused_pane_id() == Some(pane_id);
        let active_tab = pane.active_tab_id();
        let active_view: Option<AnyElement> = workbench
            .editor(pane.active_tab())
            .cloned()
            .map(|editor| editor.into_any_element())
            .or_else(|| {
                workbench
                    .terminal_view(pane.active_tab())
                    .cloned()
                    .map(|view| view.into_any_element())
            })
            .or_else(|| {
                workbench
                    .composite_view(pane.active_tab())
                    .cloned()
                    .map(|view| view.into_any_element())
            });
        let active_view = active_view.or_else(|| {
            let TabSurfaceId::Tool(tool) = pane.active_tab().surface_id() else {
                return None;
            };
            workbench.tool_content(tool).map(|content| match content {
                ToolContent::Extension(crate::app::workbench::ExtensionView::Tree(view)) => {
                    view.clone().into_any_element()
                }
                ToolContent::Extension(crate::app::workbench::ExtensionView::Layout(view, _)) => {
                    view.clone().into_any_element()
                }
            })
        });
        let active_tool_view = match pane.active_tab().surface_id() {
            TabSurfaceId::Tool(tool) => workbench.tool_content(tool).map(|content| match content {
                ToolContent::Extension(view) => view.clone(),
            }),
            _ => None,
        };
        let documents = Self::documents(cx);
        let window_tool = match area {
            Area::Tool(id) => workbench.tool(id),
            Area::Center => None,
        };
        let in_dock = window_tool.is_some();
        let container = window_tool.is_some_and(|tool| tool.kind() == ToolKind::Container);
        let tool_id = window_tool.map(|tool| tool.id);
        let tool_stable_id = window_tool.map(|tool| tool.stable_id.clone());
        // The window's header is its first pane's strip.
        let header_title = window_tool
            .filter(|_| workbench.area_panes(area).first() == Some(&pane_id))
            .map(|tool| tool.title.clone());
        let content_menu = !matches!(pane.active_tab().surface_id(), TabSurfaceId::Tool(_));
        // A fixed tool window shows just its title; a container's panes show
        // their tabs even when there is one.
        let titled_alone = in_dock && !container;
        let chrome = chrome(cx);
        let accent = theme(cx).paint_color(color::TAB_ACCENT);
        let (active_background, active_border) = if focused {
            (color::TAB_ACTIVE_BACKGROUND, color::TAB_ACTIVE_BORDER)
        } else {
            (
                color::TAB_ACTIVE_UNFOCUSED_BACKGROUND,
                color::TAB_ACTIVE_UNFOCUSED_BORDER,
            )
        };
        let active_background_color = theme(cx).paint_color(active_background);
        let active_border = theme(cx).paint_color(active_border);
        let transparent = transparent_black();
        let pill = chrome.tab_radius > 0.;
        let inactive_background = theme(cx).paint_color(color::TAB_INACTIVE_BACKGROUND);
        let tabs = pane
            .tabs()
            .iter()
            .filter(|_| !titled_alone)
            .map(|tab| {
                let tab_id = tab.id();
                let documents = documents.read(cx);
                let title = match tab.surface_id() {
                    TabSurfaceId::Document(document_id) => {
                        let document = documents.get(document_id).unwrap();
                        format!(
                            "{}{}",
                            document.title(),
                            match document.external_change() {
                                Some(ExternalChange::Deleted) => " (deleted)",
                                Some(ExternalChange::Changed { .. }) => " (changed on disk)",
                                None => "",
                            }
                        )
                    }
                    TabSurfaceId::Terminal(session) => Self::terminal_session_label(session, cx)
                        .unwrap_or_else(|| "Terminal".to_owned()),
                    TabSurfaceId::Composite(_) => workbench
                        .composite_view(tab)
                        .map(|view| view.read(cx).tab().title.clone())
                        .unwrap_or_default(),
                    TabSurfaceId::Tool(id) => workbench.tool(id).unwrap().title.to_owned(),
                };
                let decoration = match tab.surface_id() {
                    TabSurfaceId::Document(document_id) => documents
                        .get(document_id)
                        .unwrap()
                        .resource_uri()
                        .and_then(|uri| crate::app::resource_decorations::decoration_of(uri, cx)),
                    TabSurfaceId::Composite(_) => workbench
                        .composite_view(tab)
                        .and_then(|view| view.read(cx).tab().resource.as_ref())
                        .and_then(|uri| crate::app::resource_decorations::decoration_of(uri, cx)),
                    _ => None,
                };
                let dirty = match tab.surface_id() {
                    TabSurfaceId::Document(document_id) => {
                        documents.get(document_id).unwrap().is_dirty(cx)
                    }
                    // Closing a composite asks about each dirty document it
                    // shows last.
                    TabSurfaceId::Composite(_) => composite_asks_on_close(workbench, tab, cx),
                    _ => false,
                };
                let bell_marked = matches!(
                    tab.surface_id(),
                    TabSurfaceId::Terminal(session) if workbench.bell_marked(session)
                );
                let (terminal_icon, terminal_tooltip) = match tab.surface_id() {
                    TabSurfaceId::Terminal(session) => (
                        Self::terminal_tab_icon(session, cx),
                        Self::terminal_tab_tooltip(session, cx),
                    ),
                    _ => (None, None),
                };
                let (terminal_icon, percent) = terminal_icon.unzip();
                let capture = workbench.capture_tab_move(pane_id, tab_id).unwrap();
                let source = self.capture_tab_relocation(pane_id, tab_id, cx).unwrap();
                let icon = match tab.surface_id() {
                    TabSurfaceId::Document(document_id) => {
                        let document = documents.get(document_id).unwrap();
                        let language =
                            crate::app::languages::effective_language(document.model().read(cx));
                        Some(crate::app::icons::file_definition(
                            Some(document.title()),
                            Some(&language),
                            false,
                            cx,
                        ))
                    }
                    TabSurfaceId::Composite(_) => workbench
                        .composite_view(tab)
                        .and_then(|view| view.read(cx).tab().icon.as_ref())
                        .map(|icon| crate::app::icons::ref_definition(icon, false, cx)),
                    _ => None,
                };
                let drag_label = self.tab_drag_label(title.clone().into(), icon.clone(), cx);
                div()
                    .id(("tab", tab_id.value()))
                    .debug_selector(move || format!("tab-{}", tab_id.value()))
                    .relative()
                    .group(format!("tab-{}", tab_id.value()))
                    .on_drag(source, drag_label)
                    .child(self.tab_drag_geometry(pane_id, capture))
                    .h(zoom::rems(chrome.tab_bar_height - 2. * chrome.tab_inset))
                    .pl(zoom::rems(design_system::workbench_tab::PADDING_LEFT))
                    .pr(zoom::rems(design_system::workbench_tab::PADDING_RIGHT))
                    .cursor_pointer()
                    .text_size(zoom::rems(design_system::workbench_tab::TEXT_SIZE))
                    .rounded(zoom::rems(chrome.tab_radius))
                    .text_color(
                        theme(cx)
                            .paint_color(tab_foreground(decoration.as_ref(), tab_id == active_tab)),
                    )
                    // Every tab sits on the tab bar's background; the selected
                    // one is filled, or underlined with the accent in a
                    // theme without pills. A lone tool shows only its title.
                    .map(|element| {
                        let selected = tab_id == active_tab && !titled_alone;
                        let background = if selected {
                            active_background_color
                        } else {
                            inactive_background
                        };
                        if pill {
                            element.bg(background).border_1().border_color(if selected {
                                active_border
                            } else {
                                transparent
                            })
                        } else {
                            element
                                .bg(background)
                                .border_b(px(chrome.accent_width))
                                .border_color(if selected { accent } else { background })
                        }
                    })
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(zoom::rems(design_system::workbench_tab::GAP))
                    .when(tab.is_preview(), |element| element.italic())
                    .children(icon.map(|icon| {
                        div()
                            .debug_selector(move || format!("tab-icon-{}", tab_id.value()))
                            .child(crate::app::icons::AppIcon::new(icon))
                    }))
                    .children(terminal_icon.map(|icon| {
                        div()
                            .debug_selector(move || format!("terminal-icon-{}", tab_id.value()))
                            .map(|slot| match icon {
                                TerminalTabIcon::Spinner => slot.child(crate::app::icons::Spinner),
                                TerminalTabIcon::Glyph(name, tint) => slot.child(
                                    crate::app::icons::AppIcon::new(
                                        knot_model::icons::IconDefinition::lucide(name),
                                    )
                                    .tinted(tint.map(str::to_owned)),
                                ),
                            })
                    }))
                    .children(percent.flatten().map(|percent| {
                        div()
                            .debug_selector(move || format!("terminal-percent-{}", tab_id.value()))
                            .child(format!("{percent}%"))
                    }))
                    .when(bell_marked, |element| {
                        element.child(
                            div()
                                .debug_selector(move || format!("bell-{}", tab_id.value()))
                                .child(
                                    crate::app::icons::AppIcon::new(
                                        knot_model::icons::IconDefinition::lucide("bell-ring"),
                                    )
                                    .tinted(Some(color::NOTIFICATION_INFO.to_owned())),
                                ),
                        )
                    })
                    .map(|element| {
                        if matches!(
                            tab.surface_id(),
                            TabSurfaceId::Terminal(_) | TabSurfaceId::Composite(_)
                        ) {
                            // A program's title can be arbitrarily long.
                            let full = SharedString::from(
                                workbench
                                    .composite_view(tab)
                                    .and_then(|view| view.read(cx).tab().tooltip.clone())
                                    .or(terminal_tooltip)
                                    .unwrap_or_else(|| title.clone()),
                            );
                            element
                                .child(
                                    div()
                                        .max_w(zoom::rems(TERMINAL_TAB_MAX_WIDTH))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(title.clone()),
                                )
                                .tooltip(crate::app::tooltip::tooltip(full))
                        } else if let Some(tooltip) = decoration
                            .and_then(|decoration| decoration.tooltip)
                            .map(SharedString::from)
                        {
                            element
                                .child(title.clone())
                                .tooltip(crate::app::tooltip::tooltip(tooltip))
                        } else {
                            element.child(title.clone())
                        }
                    })
                    .when(tab.is_pinned(), |element| {
                        element.child(
                            div()
                                .debug_selector(move || format!("pin-{}", tab_id.value()))
                                .child(crate::app::icons::AppIcon::new(
                                    knot_model::icons::IconDefinition::lucide("pin"),
                                )),
                        )
                    })
                    .when(
                        !matches!(tab.surface_id(), TabSurfaceId::Tool(_)) || !in_dock,
                        |element| {
                            element.child(
                                div()
                                    .id(("close-tab", tab_id.value()))
                                    .debug_selector(move || format!("close-tab-{}", tab_id.value()))
                                    .group(format!("close-{}", tab_id.value()))
                                    .size(zoom::rems(design_system::workbench_tab::CLOSE_SIZE))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(zoom::rems(design_system::radius::SM))
                                    .hover(|style| {
                                        style
                                            .bg(theme(cx)
                                                .paint_color(color::BUTTON_HOVER_BACKGROUND))
                                    })
                                    .relative()
                                    .child(if in_dock {
                                        div().child("×")
                                    } else {
                                        // The × shows on the active or hovered
                                        // tab; a dirty tab's dot takes its place
                                        // until the pointer is on the button.
                                        let group = if dirty {
                                            format!("close-{}", tab_id.value())
                                        } else {
                                            format!("tab-{}", tab_id.value())
                                        };
                                        div()
                                            .opacity(if tab_id == active_tab && !dirty {
                                                1.
                                            } else {
                                                0.
                                            })
                                            .group_hover(group, |style| style.opacity(1.))
                                            .child("×")
                                    })
                                    .when(dirty && !in_dock, |close| {
                                        let group = format!("close-{}", tab_id.value());
                                        close.child(
                                            div()
                                                .debug_selector(move || {
                                                    format!("dirty-{}", tab_id.value())
                                                })
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .group_hover(group, |style| style.opacity(0.))
                                                .child(
                                                    div()
                                                        .size(zoom::rems(
                                                            design_system::workbench_tab::DIRTY_DOT,
                                                        ))
                                                        .rounded_full()
                                                        .bg(accent),
                                                ),
                                        )
                                    })
                                    // Keep the press from starting a tab drag or
                                    // activating the tab it closes.
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.close_tab_from_pointer(pane_id, tab_id, cx);
                                    })),
                            )
                        },
                    )
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        if event.click_count() > 1 {
                            this.workbench.update(cx, |workbench, _| {
                                workbench.promote_preview(pane_id, tab_id)
                            });
                        }
                        this.activate_tab(pane_id, tab_id, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            this.open_tab_menu(pane_id, tab_id, event.position, window, cx);
                            cx.stop_propagation();
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Middle,
                        cx.listener(move |this, _, _, cx| {
                            this.close_tab_from_pointer(pane_id, tab_id, cx);
                        }),
                    )
            })
            .collect::<Vec<_>>();

        let header_title = header_title.map(|title| {
            div()
                .debug_selector(move || format!("tool-title-{}", pane_id.value()))
                .px(zoom::rems(
                    design_system::workbench_tab::TOOL_TITLE_PADDING_X,
                ))
                .font_weight(design_system::workbench_tab::TOOL_TITLE_WEIGHT)
                .text_size(zoom::rems(design_system::workbench_tab::TEXT_SIZE))
                .text_color(theme(cx).paint_color(color::TAB_ACTIVE_FOREGROUND))
                .child(title)
        });
        let header_end = header_title.is_some();
        let frame_actions = match active_tool_view {
            Some(crate::app::workbench::ExtensionView::Tree(tree)) if in_dock => {
                let unavailable = self.view_unavailable(tree.read(cx).kind(), cx);
                crate::app::tree_view::TreeView::frame_actions_bar(
                    &tree,
                    cx.entity().downgrade(),
                    &unavailable,
                    cx,
                )
            }
            Some(crate::app::workbench::ExtensionView::Layout(view, _)) if in_dock => {
                let unavailable = self.layout_unavailable(&view, cx);
                let shown = self.shown_tools(cx);
                crate::app::layout_view::LayoutView::header_toolbar(&view, &unavailable, &shown, cx)
            }
            _ => None,
        };
        div()
            .id(("pane", pane_id.value()))
            .debug_selector(move || format!("pane-{}", pane_id.value()))
            .relative()
            .child(self.pane_drag_geometry(pane_id, area, tool_stable_id))
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(theme(cx).paint_color(if in_dock {
                color::CARD_BACKGROUND
            } else {
                color::BACKGROUND
            }))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_none()
                    .h(zoom::rems(chrome.tab_bar_height))
                    .items_center()
                    .when(pill, |bar| {
                        bar.pl(zoom::rems(design_system::workbench_tab::PILL_BAR_INSET))
                    })
                    .relative()
                    .id(("tab-bar", pane_id.value()))
                    .debug_selector(move || format!("tab-bar-{}", pane_id.value()))
                    .when(header_end, |bar| {
                        // A double click on a tool window's header maximizes it.
                        bar.on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                            if event.click_count() == 2 {
                                this.toggle_maximize(pane_id, cx);
                            }
                        }))
                    })
                    .child(self.tab_bar_drag_geometry(pane_id))
                    .overflow_hidden()
                    .bg(theme(cx).paint_color(color::TAB_BAR_BACKGROUND))
                    .children(header_title)
                    .children(tabs)
                    // The line between the tab bar and its content.
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(px(design_system::size::LINE))
                            .bg(theme(cx).paint_color(color::BORDER)),
                    )
                    .when(in_dock, |bar| {
                        bar.child(div().flex_1()).child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(zoom::rems(design_system::toolbar::GAP))
                                .pr(zoom::rems(design_system::toolbar::EDGE_PADDING))
                                .children(frame_actions)
                                .when(container, |bar| {
                                    bar.child(self.render_new_tab_button(pane_id, tool_id, cx))
                                })
                                .when(header_end, |bar| {
                                    bar.children(
                                        tool_id.map(|id| self.render_options_button(id, cx)),
                                    )
                                    .child(self.render_hide_button(pane_id, cx))
                                }),
                        )
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .when(content_menu, |element| {
                        // The editor or terminal below leaves the click
                        // unconsumed when it has a menu to show.
                        element.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                this.open_content_menu(pane_id, event.position, window, cx);
                                cx.stop_propagation();
                            }),
                        )
                    })
                    .when_some(active_view, |element, view| element.child(view)),
            )
            // Last, so it paints over the tab bar and the content.
            .when(focused, |pane| pane.child(self.focus_ring(cx)))
            .into_any_element()
    }
}

/// A dock header's own toolbar button, showing the Lucide icon `glyph`.
fn header_button(button: Stateful<Div>, glyph: &str, cx: &App) -> Stateful<Div> {
    crate::app::view_layout::toolbar_button_face(button, false, false, false, cx).child(
        crate::app::icons::AppIcon::new(knot_model::icons::IconDefinition::lucide(glyph)),
    )
}

impl KnotWindow {
    /// The button at a dock header's right that hides the pane's active tool,
    /// or the dock's terminals when a terminal is active.
    fn render_hide_button(&self, pane_id: PaneId, cx: &mut Context<Self>) -> Stateful<Div> {
        header_button(
            div()
                .id(("hide-pane", pane_id.value()))
                .debug_selector(move || format!("hide-pane-{}", pane_id.value())),
            "minus",
            cx,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.hide_pane_from_header(pane_id, cx);
        }))
    }

    /// The header button that opens a tab in the container tool window,
    /// beside the pane's tabs.
    fn render_new_tab_button(
        &self,
        pane_id: PaneId,
        tool: Option<ToolFrameId>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        header_button(
            div()
                .id(("new-terminal", pane_id.value()))
                .debug_selector(move || format!("new-terminal-{}", pane_id.value())),
            "plus",
            cx,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(tool) = tool {
                this.workbench
                    .update(cx, |workbench, _| workbench.focus_pane(pane_id));
                this.focus_active_surface(cx);
                this.run_new_tab(tool, cx);
            }
        }))
    }

    /// The header's options button (⋮), which opens the window's menu.
    fn render_options_button(&self, tool: ToolFrameId, cx: &mut Context<Self>) -> Stateful<Div> {
        let bounds = self.tool_options_bounds.clone();
        header_button(
            div()
                .id(("tool-options", tool.value()))
                .debug_selector(move || format!("tool-options-{}", tool.value())),
            "ellipsis-vertical",
            cx,
        )
        .on_prepaint(move |button, _, _| {
            bounds.borrow_mut().insert(tool, button);
        })
        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
            this.open_tool_menu(tool, false, event.position(), window, cx);
        }))
    }

    /// Hide the tool window a pane belongs to.
    fn hide_pane_from_header(&mut self, pane_id: PaneId, cx: &mut Context<Self>) {
        if let Some(tool) = self.workbench.read(cx).pane_tool(pane_id) {
            self.hide_tool_from_pointer(tool, cx);
        }
    }
}

/// Whether the window's title bar is transparent, with the toolbar row in its
/// place; other platforms keep their native frame.
pub(super) const NATIVE_TOOLBAR_ROW: bool = cfg!(target_os = "macos");

/// Whether the toolbar row replaces the title bar and draws the window's
/// minimize, maximize, and close buttons itself.
pub(super) const TOOLBAR_ROW_HAS_CONTROLS: bool = cfg!(target_os = "windows");

/// Whether the toolbar row sits where the title bar was, so it always shows
/// and keeps the title bar's fixed height.
pub(super) const TOOLBAR_ROW_IS_TITLE_BAR: bool = NATIVE_TOOLBAR_ROW || TOOLBAR_ROW_HAS_CONTROLS;

impl KnotWindow {
    /// The window's minimize, maximize or restore, and close buttons, which
    /// the platform hit-tests by their control areas.
    fn render_window_controls(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let foreground = theme(cx).paint_color(color::STATUS_BAR_FOREGROUND);
        let danger = theme(cx).paint_color(color::ERROR);
        let close_foreground = theme(cx).paint_color(color::WINDOW_CLOSE_HOVER_FOREGROUND);
        let button = |id: &'static str, glyph: &'static str, area: WindowControlArea| {
            let close = area == WindowControlArea::Close;
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .h_full()
                .w(px(design_system::chrome::WINDOW_CONTROL_WIDTH))
                .font_family("Segoe Fluent Icons")
                .text_size(px(design_system::chrome::WINDOW_CONTROL_GLYPH_SIZE))
                .window_control_area(area)
                .hover(move |style| {
                    if close {
                        style.bg(danger).text_color(close_foreground)
                    } else {
                        style.bg(foreground.opacity(design_system::opacity::WASH))
                    }
                })
                .child(glyph)
        };
        let maximize = if window.is_maximized() {
            "\u{E923}"
        } else {
            "\u{E922}"
        };
        div()
            .flex()
            .flex_row()
            .h_full()
            .child(button("minimize", "\u{E921}", WindowControlArea::Min))
            .child(button("maximize", maximize, WindowControlArea::Max))
            .child(button("close", "\u{E8BB}", WindowControlArea::Close))
            .into_any_element()
    }

    /// The row at the window's top: on macOS under the transparent title bar
    /// and beside the window buttons, where it drags the window and zooms it
    /// on a double click; elsewhere only while an extension contributes toolbar
    /// items. It shows those items, left and right.
    fn render_toolbar_row(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::app::{settings, status_bar::ApplicationStatusBar};
        let window_key = window_id(cx.entity_id());
        let roots = self.workspace_roots();
        let owners = crate::app::folder_config::owner_scope(cx);
        let view = knot_model::folder_config::WindowView {
            window: &window_key,
            roots: &roots,
            owners: &owners,
        };
        let hidden = settings::strings(settings::STATUS_BAR_HIDDEN_ITEMS, cx);
        let items = cx
            .try_global::<ApplicationStatusBar>()
            .map(|bar| bar.0.toolbar_items(&view, &hidden))
            .unwrap_or_default();
        if !TOOLBAR_ROW_IS_TITLE_BAR && items.left.is_empty() && items.right.is_empty() {
            return None;
        }
        let left = items
            .left
            .into_iter()
            .map(|item| self.render_status_item(item, cx))
            .collect::<Vec<_>>();
        let right = items
            .right
            .into_iter()
            .map(|item| self.render_status_item(item, cx))
            .collect::<Vec<_>>();
        let group = || {
            div()
                .flex()
                .flex_row()
                .items_center()
                .h_full()
                .gap(zoom::rems(design_system::space::XS))
        };
        Some(
            div()
                .id("toolbar")
                .debug_selector(|| "toolbar".to_owned())
                .flex()
                .flex_none()
                .flex_row()
                .items_center()
                .w_full()
                .when(TOOLBAR_ROW_IS_TITLE_BAR, |row| {
                    // The window buttons are the title bar's, so the row's
                    // height is fixed, and on macOS so is their reserved width.
                    row.h(px(design_system::chrome::TOOLBAR_HEIGHT))
                })
                .when(NATIVE_TOOLBAR_ROW, |row| {
                    row.pl(px(design_system::chrome::WINDOW_BUTTONS_WIDTH))
                })
                .when(!TOOLBAR_ROW_IS_TITLE_BAR, |row| {
                    row.h(zoom::rems(design_system::chrome::TOOLBAR_HEIGHT))
                })
                .when(!TOOLBAR_ROW_HAS_CONTROLS, |row| {
                    row.pr(zoom::rems(design_system::space::MD))
                })
                .when(TOOLBAR_ROW_HAS_CONTROLS, |row| {
                    row.pl(zoom::rems(design_system::space::MD))
                })
                .text_size(zoom::rems(design_system::text::UI))
                .bg(self.toolbar_background(cx))
                .text_color(theme(cx).paint_color(color::STATUS_BAR_FOREGROUND))
                .on_mouse_down(MouseButton::Left, |event, window, _| {
                    if !NATIVE_TOOLBAR_ROW {
                        return;
                    }
                    if event.click_count == 2 {
                        window.titlebar_double_click();
                    } else {
                        window.start_window_move();
                    }
                })
                .child(group().children(left))
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .when(TOOLBAR_ROW_HAS_CONTROLS, |gap| {
                            gap.window_control_area(WindowControlArea::Drag)
                        }),
                )
                .child(group().children(right))
                .when(TOOLBAR_ROW_HAS_CONTROLS, |row| {
                    row.child(div().w(zoom::rems(design_system::space::MD)))
                        .child(self.render_window_controls(window, cx))
                })
                .into_any_element(),
        )
    }

    /// The toolbar's background, tinted with the window's accent color.
    pub(super) fn toolbar_background(&self, cx: &Context<Self>) -> Hsla {
        let base = theme(cx).paint_color(color::TOOLBAR_BACKGROUND);
        let window_key = window_id(cx.entity_id());
        let roots = self.workspace_roots();
        let owners = crate::app::folder_config::owner_scope(cx);
        let view = knot_model::folder_config::WindowView {
            window: &window_key,
            roots: &roots,
            owners: &owners,
        };
        let accent = cx
            .try_global::<crate::app::window_titles::ApplicationWindowTitles>()
            .and_then(|titles| titles.0.accent_in(&view));
        match accent {
            Some(key) => {
                let tint = theme(cx).paint_color(key);
                base.blend(tint.opacity(chrome(cx).toolbar_tint))
            }
            None => base,
        }
    }

    /// The title the native window shows: an extension's prefix and the
    /// focused pane's active tab.
    pub(super) fn window_title(&self, cx: &Context<Self>) -> String {
        let workbench = self.workbench.read(cx);
        let tab = workbench.focused_pane().map(|pane| {
            let tab = pane.active_tab();
            match tab.surface_id() {
                TabSurfaceId::Document(id) => cx
                    .global::<ApplicationDocuments>()
                    .0
                    .read(cx)
                    .get(id)
                    .map(|document| document.title().to_owned()),
                TabSurfaceId::Terminal(session) => Self::terminal_session_label(session, cx),
                TabSurfaceId::Composite(_) => workbench
                    .composite_view(tab)
                    .map(|view| view.read(cx).tab().title.clone()),
                TabSurfaceId::Tool(id) => workbench.tool(id).map(|tool| tool.title.to_string()),
            }
        });
        let window_key = window_id(cx.entity_id());
        let roots = self.workspace_roots();
        let owners = crate::app::folder_config::owner_scope(cx);
        let view = knot_model::folder_config::WindowView {
            window: &window_key,
            roots: &roots,
            owners: &owners,
        };
        let prefix = cx
            .try_global::<crate::app::window_titles::ApplicationWindowTitles>()
            .and_then(|titles| titles.0.prefix_in(&view));
        crate::app::window_titles::compose(prefix, tab.flatten().as_deref())
    }

    /// The status bar below the workbench, unless the setting hides it.
    fn render_status_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::app::{settings, status_bar::ApplicationStatusBar};
        if !settings::boolean(settings::STATUS_BAR_VISIBLE, cx) {
            return None;
        }
        let window_key = window_id(cx.entity_id());
        let roots = self.workspace_roots();
        let owners = crate::app::folder_config::owner_scope(cx);
        let view = knot_model::folder_config::WindowView {
            window: &window_key,
            roots: &roots,
            owners: &owners,
        };
        let hidden = settings::strings(settings::STATUS_BAR_HIDDEN_ITEMS, cx);
        let items = cx
            .try_global::<ApplicationStatusBar>()
            .map(|bar| bar.0.items(&view, &hidden))
            .unwrap_or_default();
        let left = items
            .left
            .into_iter()
            .map(|item| self.render_status_item(item, cx))
            .collect::<Vec<_>>();
        let right = items
            .right
            .into_iter()
            .map(|item| self.render_status_item(item, cx))
            .collect::<Vec<_>>();
        let group = || div().flex().flex_row().items_center().h_full();
        let message = self.status_bar_message(cx).map(|text| {
            div()
                .id("status-message")
                .debug_selector(|| "status-message".to_owned())
                .flex_1()
                .min_w_0()
                .px(zoom::rems(design_system::chrome::STATUS_ITEM_PADDING_X))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(text)
        });
        Some(
            div()
                .id("status-bar")
                .debug_selector(|| "status-bar".to_owned())
                .flex()
                .flex_none()
                .flex_row()
                .items_center()
                .h(zoom::rems(design_system::chrome::STATUS_BAR_HEIGHT))
                .px(zoom::rems(design_system::list::ROW_INSET))
                .text_size(zoom::rems(design_system::chrome::STATUS_TEXT_SIZE))
                .bg(theme(cx).paint_color(color::STATUS_BAR_BACKGROUND))
                .text_color(theme(cx).paint_color(color::STATUS_BAR_FOREGROUND))
                .child(group().children(left))
                .child(message.unwrap_or_else(|| div().id("status-message-gap").flex_1()))
                .child(group().children(right))
                .into_any_element(),
        )
    }

    fn render_status_item(&self, bar_item: BarItem, cx: &mut Context<Self>) -> AnyElement {
        let BarItem { id, item } = bar_item;
        let StatusItem {
            text,
            badge,
            icon,
            tooltip,
            command,
            color: color_key,
            ..
        } = item;
        let hover = theme(cx).paint_color(color::STATUS_BAR_ITEM_HOVER_BACKGROUND);
        let item_selector = format!("status-item-{id}");
        div()
            .id(SharedString::from(item_selector.clone()))
            .debug_selector(move || item_selector.clone())
            .flex()
            .items_center()
            .h(zoom::rems(design_system::chrome::STATUS_ITEM_HEIGHT))
            .px(zoom::rems(design_system::chrome::STATUS_ITEM_PADDING_X))
            .rounded(zoom::rems(design_system::radius::SM))
            // A press on an item never starts a window drag from a toolbar.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when_some(color_key.as_ref(), |element, key| {
                element.text_color(theme(cx).paint_color(key))
            })
            .when_some(command, |element, command| {
                element
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let target = this.capture_command_target(cx);
                        let name = command.name.clone();
                        let arguments = command.arguments.clone();
                        this.dispatch_command(
                            knot_protocol::Command {
                                name: name.into(),
                                arguments,
                            },
                            target,
                            cx,
                        );
                    }))
            })
            .when_some(tooltip, |element, tooltip| {
                let tooltip = SharedString::from(tooltip);
                element.tooltip(crate::app::tooltip::tooltip(tooltip))
            })
            .when_some(badge, |element, badge| {
                let tint = theme(cx).paint_color(&badge.color);
                let selector = format!("status-badge-{id}");
                element.gap(zoom::rems(design_system::space::XS)).child(
                    div()
                        .debug_selector(move || selector.clone())
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(zoom::rems(design_system::chrome::STATUS_BADGE_HEIGHT))
                        .min_w(zoom::rems(design_system::chrome::STATUS_BADGE_WIDTH))
                        .px(zoom::rems(design_system::chrome::STATUS_BADGE_PADDING_X))
                        .rounded(zoom::rems(design_system::chrome::STATUS_BADGE_HEIGHT / 2.))
                        .text_size(zoom::rems(design_system::chrome::STATUS_BADGE_SIZE))
                        .font_weight(design_system::weight::EMPHASIS)
                        .bg(tint)
                        .text_color(theme(cx).paint_color(color::STATUS_BAR_BADGE_FOREGROUND))
                        .child(SharedString::from(badge.text)),
                )
            })
            .when_some(icon, |element, icon| {
                let icon = crate::app::icons::AppIcon::new(crate::app::icons::ref_definition(
                    &icon, false, cx,
                ))
                .tinted(color_key);
                let selector = format!("status-icon-{id}");
                element
                    .gap(zoom::rems(design_system::space::XS))
                    .child(div().debug_selector(move || selector.clone()).child(icon))
            })
            .when(!text.is_empty(), |element| element.child(text))
            .into_any_element()
    }
}

impl Render for KnotWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(any(test, feature = "test-support"))]
        crate::app::work_counts::draw();
        self.attach_window(window, cx);
        self.observe_application_focus(window, cx);
        window.set_rem_size(px(zoom::BASE_REM * zoom::factor(cx)));
        tab_drag::coordinator(cx);
        self.tab_drag.borrow_mut().begin_frame();
        crate::app::web_view::begin_frame(window, cx);
        let workbench = self.render_workbench(cx);
        let (left_stripe, right_stripe) = self.render_stripes(cx);
        let stripe_menu = self.stripe_menu.as_ref().map(|open| open.element());
        let surface_menu = self.surface_menu.as_ref().map(|open| open.element());
        let list_dropdown = self.render_list_dropdown(window, cx);
        let command_palette = self
            .command_palette
            .as_ref()
            .map(|palette| palette.picker().clone());
        let transient = self.render_transient();
        let toolbar = self.render_toolbar_row(window, cx);
        let status_bar = self.render_status_bar(cx);
        let notices = self.render_notices(toolbar.is_some(), status_bar.is_some(), cx);
        let dismiss_transient =
            cx.listener(|this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx| {
                this.finish_transient(TransientOutcome::Dismissed, cx);
            });
        let scrim = theme(cx).paint_color(color::SCRIM);
        window.set_window_title(&self.window_title(cx));
        if window.is_window_active() {
            // The menu bar greys items whose command conditions are false for
            // what this window now shows.
            cx.defer(launch::refresh_menu_availability);
        }

        div()
            .relative()
            .key_context("product")
            .capture_key_down(cx.listener(Self::cancel_tab_drag))
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, _| {
                this.mouse_down_for_taps(crate::app::convert::modifiers_from_gpui(event.modifiers))
            }))
            .on_action(cx.listener(|this, source: &ProductCommandSource, _, cx| {
                this.dispatch_source(source.command(), cx)
            }))
            .on_action(cx.listener(|this, source: &ContributedMenuCommand, _, cx| {
                this.dispatch_source(source.command(), cx)
            }))
            .on_action(
                cx.listener(|this, source: &ApplicationCommandSource, _, cx| {
                    this.dispatch_source(source.command(), cx)
                }),
            )
            .flex()
            .flex_col()
            .size_full()
            .bg(theme(cx).paint_color(color::WINDOW_BACKGROUND))
            .text_color(theme(cx).paint_color(color::TEXT))
            .children(toolbar)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .min_h_0()
                    .min_w_0()
                    .children(left_stripe)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .p(zoom::rems(chrome(cx).card_inset))
                            .child(
                                div()
                                    .size_full()
                                    .relative()
                                    .on_drag_move::<TreeDrag>(cx.listener(
                                        |this, event: &DragMoveEvent<TreeDrag>, _, cx| {
                                            if event.drag(cx).resource().is_some() {
                                                this.resource_drag_moved(
                                                    ResourceDragSource::TreeRow,
                                                    event.event.position,
                                                    cx,
                                                );
                                            }
                                        },
                                    ))
                                    .on_drop::<TreeDrag>(cx.listener(
                                        |this, drag: &TreeDrag, window, cx| {
                                            let request = drag
                                                .resource()
                                                .and_then(|uri| ResourceUri::parse(uri).ok())
                                                .map(OpenRequest::from_uri_for_product);
                                            this.drop_resources(
                                                ResourceDragSource::TreeRow,
                                                request.into_iter().collect(),
                                                window.mouse_position(),
                                                cx,
                                            );
                                        },
                                    ))
                                    .on_drag_move::<ExternalPaths>(cx.listener(
                                        |this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                                            this.resource_drag_moved(
                                                ResourceDragSource::ExternalFiles,
                                                event.event.position,
                                                cx,
                                            );
                                        },
                                    ))
                                    .on_drop::<ExternalPaths>(cx.listener(
                                        |this, paths: &ExternalPaths, window, cx| {
                                            let requests = paths
                                                .paths()
                                                .iter()
                                                .filter_map(|path| {
                                                    OpenRequest::from_path(path, Path::new("/"))
                                                        .ok()
                                                })
                                                .collect();
                                            this.drop_resources(
                                                ResourceDragSource::ExternalFiles,
                                                requests,
                                                window.mouse_position(),
                                                cx,
                                            );
                                        },
                                    ))
                                    .child(workbench)
                                    .child(self.workbench_drag_geometry()),
                            ),
                    )
                    .children(right_stripe),
            )
            .children(status_bar)
            .child(self.drag_listener(cx))
            .when_some(stripe_menu, |root, menu| root.child(menu))
            .when_some(surface_menu, |root, menu| root.child(menu))
            .when_some(list_dropdown, |root, menu| root.child(menu))
            .when_some(transient, |root, transient| {
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_start()
                        .justify_center()
                        .pt(zoom::rems(design_system::list::PANEL_TOP))
                        .bg(scrim)
                        .on_mouse_down(MouseButton::Left, dismiss_transient)
                        .on_prepaint(crate::app::web_view::overlay)
                        .child(transient),
                )
            })
            .when_some(command_palette, |root, palette| {
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_start()
                        .justify_center()
                        .pt(zoom::rems(design_system::list::PANEL_TOP))
                        .bg(scrim)
                        .on_prepaint(crate::app::web_view::overlay)
                        .child(palette),
                )
            })
            .children(notices)
            .child(crate::app::web_view::frame_end())
            .into_any_element()
    }
}

/// The color key of a tab's title: its resource's decoration color, else the
/// theme's active or inactive tab foreground.
pub(super) fn tab_foreground(
    decoration: Option<&crate::app::resource_decorations::ResolvedDecoration>,
    active: bool,
) -> &str {
    match decoration.and_then(|decoration| decoration.color.as_deref()) {
        Some(key) => key,
        None if active => color::TAB_ACTIVE_FOREGROUND,
        None => color::TAB_INACTIVE_FOREGROUND,
    }
}

/// Whether closing the composite `tab` asks about unsaved changes: one of the
/// documents it shows is dirty and the tab is its last view.
pub(super) fn composite_asks_on_close(
    workbench: &Workbench,
    tab: &knot_model::workbench::WorkbenchTab,
    cx: &App,
) -> bool {
    let documents = KnotWindow::documents(cx).read(cx);
    workbench.shown_documents(tab).into_iter().any(|document| {
        documents.get(document).is_some_and(|d| d.is_dirty(cx))
            && cx.global::<ApplicationWindows>().view_count(document, cx) == 1
    })
}
