//! Dragging a row, or files of another application, onto a row of a tree, and
//! a row out of the window as a file.
//!
//! A `draggable` row starts a drag; a `dropTarget` row accepts it, along with
//! files. Dropping runs the tree's `drop` or `dropFiles` command, which decides
//! what the drop means. A dragged row that stands for a file on disk becomes a
//! native file drag when the pointer leaves the window.

use std::path::Path;
use std::time::Duration;

use gpui::{prelude::FluentBuilder, *};

use super::{
    CommandArgumentValue, TreeCollapsibleState, TreeItem, TreeView, TreeViewEvent, ViewId, color,
    design_system, theme,
};
use crate::app::convert::ThemePaint as _;
use crate::app::product::KnotWindow;
use crate::app::zoom;
use knot_model::entry::OpenRequest;
use knot_model::resource::ResourceUri;
use knot_protocol::{TreeResource, TreeResourceKind};

/// How long a drag rests on a collapsed target before it expands.
pub(super) const EXPAND_DELAY: Duration = Duration::from_millis(700);
/// How near the list's top or bottom edge a drag scrolls it.
const EDGE_ZONE: f32 = 28.;
/// Pixels scrolled per tick while a drag rests in the edge zone.
const EDGE_STEP: f32 = 14.;
pub(super) const EDGE_TICK: Duration = Duration::from_millis(40);

/// The row being dragged.
#[derive(Clone)]
pub(crate) struct TreeDrag {
    view: ViewId,
    id: String,
    resource: Option<TreeResource>,
    arguments: CommandArgumentValue,
    label: SharedString,
}

impl TreeDrag {
    /// The resource URI the dragged row stands for.
    pub(crate) fn resource(&self) -> Option<&str> {
        self.resource.as_ref().map(|resource| resource.uri.as_str())
    }
}

/// What other applications receive from the drag of a row for `resource`: its
/// file or folder on disk, if it has one.
pub(super) fn external_payload(resource: &TreeResource) -> Option<ExternalDragPayload> {
    let uri = ResourceUri::parse(&resource.uri).ok()?;
    // `to_file_path` takes any scheme.
    if uri.scheme() != "file" {
        return None;
    }
    let path = uri.as_url().to_file_path().ok()?;
    let folder = resource.kind == TreeResourceKind::Folder;
    Some(ExternalDragPayload::Files(FileDragPaths::new([(
        path, folder,
    )])))
}

/// What follows the pointer during a drag.
struct TreeDragLabel(TreeDrag);

impl Render for TreeDragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx);
        div()
            .px(zoom::rems(design_system::space::MD))
            .py(zoom::rems(design_system::space::XXS))
            .rounded(zoom::rems(design_system::radius::SM))
            .text_size(zoom::rems(design_system::list::TEXT_SIZE))
            .bg(theme.paint_color(color::LIST_SELECTED_BACKGROUND))
            .text_color(theme.paint_color(color::LIST_SELECTED_FOREGROUND))
            .child(self.0.label.clone())
    }
}

/// The commands a contribution runs for drops on its trees.
#[derive(Clone, Default)]
pub(crate) struct DropCommands {
    /// For another row of the tree.
    pub(crate) rows: Option<String>,
    /// For files of another application.
    pub(crate) files: Option<String>,
}

/// What the `dropTarget` rows of a tree accept.
#[derive(Clone, Copy)]
pub(super) struct TakesDrops {
    pub(super) rows: bool,
    pub(super) files: bool,
}

/// Drag and drop state of a tree.
#[derive(Default)]
pub(super) struct DragState {
    commands: DropCommands,
    /// The row the pointer rests on, and a count that invalidates its timer.
    hover: Option<String>,
    hover_epoch: u64,
    /// Whether the pointer is on the space below the rows, which stands for
    /// the tree's `space_drop_target`.
    space: bool,
    /// -1 scrolls up, 1 down, 0 not at all.
    edge: i8,
    edge_task: Option<Task<()>>,
}

/// Add the drag source and drop target behavior of `item` to its `row`.
pub(super) fn row_hooks(
    row: Stateful<Div>,
    entity: &Entity<TreeView>,
    item: &TreeItem,
    view: ViewId,
    takes: TakesDrops,
    highlight: Hsla,
) -> Stateful<Div> {
    let id = item.id.clone();
    let row = row.when(item.draggable, |row| {
        let drag = TreeDrag {
            view,
            id: id.clone(),
            resource: item.resource.clone(),
            arguments: item.arguments.clone(),
            label: item.label.text.clone().into(),
        };
        let tree = entity.downgrade();
        row.on_drag(drag, move |drag, _, _, cx| {
            let tree = tree.clone();
            cx.new(|cx| {
                // The drag ends with its label, however it ended.
                cx.on_release(move |_, cx| {
                    tree.update(cx, |tree, cx| tree.end_drag(cx)).ok();
                })
                .detach();
                TreeDragLabel(drag.clone())
            })
        })
        .external_drag_payload(|drag: &TreeDrag, _, _| {
            drag.resource.as_ref().and_then(external_payload)
        })
    });
    if !item.drop_target {
        return row;
    }
    let target = &item.id;
    row.when(takes.rows, |row| {
        let accepts = move |drag: &TreeDrag| drag.view == view && drag.id != id;
        target_hooks(
            row,
            entity,
            target,
            highlight,
            accepts,
            |tree, drag, target, window, cx| {
                tree.drop_on(drag, target, window.modifiers().alt, cx);
            },
        )
    })
    .when(takes.files, |row| {
        target_hooks(
            row,
            entity,
            target,
            highlight,
            |_: &ExternalPaths| true,
            |tree, files, target, _, cx| {
                // No label ends the drag of another application.
                tree.end_drag(cx);
                tree.drop_files_on(files, target, cx);
            },
        )
    })
}

/// Make `row` the target `target` of the drags of a `T` it `accepts`.
fn target_hooks<T: 'static>(
    row: Stateful<Div>,
    entity: &Entity<TreeView>,
    target: &str,
    highlight: Hsla,
    accepts: impl Fn(&T) -> bool + Clone + 'static,
    drop: impl Fn(&mut TreeView, &T, &str, &mut Window, &mut Context<TreeView>) + 'static,
) -> Stateful<Div> {
    let target = target.to_owned();
    let hovered = entity.clone();
    let dropped = entity.clone();
    row.drag_over::<T>({
        let accepts = accepts.clone();
        move |style, drag, _, _| {
            if accepts(drag) {
                style.bg(highlight)
            } else {
                style
            }
        }
    })
    .on_drag_move::<T>({
        let target = target.clone();
        let accepts = accepts.clone();
        move |event, _, cx| {
            if !accepts(event.drag(cx)) {
                return;
            }
            let inside = event.bounds.contains(&event.event.position);
            hovered.update(cx, |tree, cx| tree.drag_hover(&target, inside, cx));
        }
    })
    .on_drop::<T>(move |drag, window, cx| {
        if accepts(drag) {
            focus_tree(&dropped, window, cx);
            dropped.update(cx, |tree, cx| drop(tree, drag, &target, window, cx));
        }
    })
}

/// Focus the tree a drop landed on.
fn focus_tree(tree: &Entity<TreeView>, window: &mut Window, cx: &mut App) {
    let handle = tree.read(cx).focus_handle(cx);
    handle.focus(window, cx);
    // The window learns of the focus only on the next frame, so tell it now:
    // the command runs on the tree only while it has focus.
    if let Some(owner) = window.root::<KnotWindow>().flatten() {
        owner.update(cx, |owner, cx| owner.focus_view(&handle, cx));
    }
}

/// Make the space below the rows of `tree` in its `container` a target of
/// drops on the row `target`.
pub(super) fn space_hooks(
    container: Div,
    tree: &Entity<TreeView>,
    target: &str,
    view: ViewId,
    takes: TakesDrops,
) -> Div {
    container
        .when(takes.rows, |container| {
            let (tree, target) = (tree.clone(), target.to_owned());
            container.on_drop::<TreeDrag>(move |drag, window, cx| {
                let over = tree.read(cx).over_space(window.mouse_position());
                if over && drag.view == view && drag.id != target {
                    focus_tree(&tree, window, cx);
                    let copy = window.modifiers().alt;
                    tree.update(cx, |tree, cx| tree.drop_on(drag, &target, copy, cx));
                }
            })
        })
        .when(takes.files, |container| {
            let (tree, target) = (tree.clone(), target.to_owned());
            container.on_drop::<ExternalPaths>(move |files, window, cx| {
                let over = tree.read(cx).over_space(window.mouse_position());
                // No label ends the drag of another application.
                tree.update(cx, |tree, cx| tree.end_drag(cx));
                if over {
                    focus_tree(&tree, window, cx);
                    tree.update(cx, |tree, cx| tree.drop_files_on(files, &target, cx));
                }
            })
        })
}

/// A row as the commands of drops receive it.
fn row_argument(id: &str, arguments: &CommandArgumentValue) -> CommandArgumentValue {
    CommandArgumentValue::Object(
        [
            ("id".to_owned(), CommandArgumentValue::String(id.to_owned())),
            ("arguments".to_owned(), arguments.clone()),
        ]
        .into(),
    )
}

/// The scroll direction a drag at `y` asks of a list spanning `bounds`.
fn edge_direction(bounds: Bounds<Pixels>, y: Pixels) -> i8 {
    if y < bounds.top() + px(EDGE_ZONE) {
        -1
    } else if y > bounds.bottom() - px(EDGE_ZONE) {
        1
    } else {
        0
    }
}

impl TreeView {
    /// Set the commands drops run.
    pub(crate) fn set_drop_commands(&mut self, commands: DropCommands) {
        self.drag.commands = commands;
    }

    /// What the target rows of this tree accept now.
    pub(super) fn takes_drops(&self) -> TakesDrops {
        let provided = self.state.provider().is_some();
        TakesDrops {
            rows: provided && self.drag.commands.rows.is_some(),
            files: provided && self.drag.commands.files.is_some(),
        }
    }

    /// Whether `position` is on the space below the rows.
    pub(super) fn over_space(&self, position: Point<Pixels>) -> bool {
        let Some(last) = self.list.item_count().checked_sub(1) else {
            return false;
        };
        self.list.viewport_bounds().contains(&position)
            && self
                .list
                .bounds_for_item(last)
                .is_some_and(|row| position.y >= row.bottom())
    }

    /// The row a drag over the space below the rows would land on, which
    /// highlights.
    pub(super) fn space_hover(&self) -> Option<&str> {
        let item = self.state.space_drop_target().filter(|_| self.drag.space)?;
        Some(&item.id)
    }

    /// The pointer of a row's drag moved.
    pub(super) fn row_drag_moved(
        &mut self,
        drag: &TreeDrag,
        bounds: Bounds<Pixels>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if drag.view == self.state.view() {
            self.drag_moved(bounds, position, self.takes_drops().rows, cx);
        }
    }

    /// The pointer of a drag moved, which scrolls the list near an edge. The
    /// tree `takes` such drags or not.
    pub(super) fn drag_moved(
        &mut self,
        bounds: Bounds<Pixels>,
        position: Point<Pixels>,
        takes: bool,
        cx: &mut Context<Self>,
    ) {
        let space = takes && self.over_space(position);
        if self.drag.space != space {
            self.drag.space = space;
            cx.notify();
        }
        self.drag.edge = if bounds.contains(&position) {
            edge_direction(bounds, position.y)
        } else {
            0
        };
        if self.drag.edge == 0 || self.drag.edge_task.is_some() {
            return;
        }
        self.drag.edge_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EDGE_TICK).await;
                let scrolling = this.update(cx, |tree, cx| {
                    let direction = tree.drag.edge;
                    // A drag of files can end where the tree hears nothing.
                    if direction == 0 || !cx.has_active_drag() {
                        tree.drag.edge_task = None;
                        return false;
                    }
                    tree.list.scroll_by(px(EDGE_STEP * f32::from(direction)));
                    cx.notify();
                    true
                });
                if !scrolling.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    /// The pointer of a drag entered or left row `id`; resting on a collapsed
    /// row expands it.
    fn drag_hover(&mut self, id: &str, inside: bool, cx: &mut Context<Self>) {
        if !inside {
            if self.drag.hover.as_deref() == Some(id) {
                self.drag.hover = None;
                self.drag.hover_epoch += 1;
            }
            return;
        }
        if self.drag.hover.as_deref() == Some(id) {
            return;
        }
        self.drag.hover = Some(id.to_owned());
        self.drag.hover_epoch += 1;
        let epoch = self.drag.hover_epoch;
        let collapsed = self.state.item(id).is_some_and(|item| {
            item.collapsible_state != TreeCollapsibleState::None && !self.state.is_expanded(id)
        });
        if !collapsed {
            return;
        }
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(EXPAND_DELAY).await;
            this.update(cx, |tree, cx| {
                if tree.drag.hover_epoch == epoch && tree.drag.hover.as_deref() == Some(&id) {
                    tree.expand(&id, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Run the drop command for `drag` dropped onto row `target`.
    fn drop_on(&mut self, drag: &TreeDrag, target: &str, copy: bool, cx: &mut Context<Self>) {
        let source = row_argument(&drag.id, &drag.arguments);
        self.run_drop(
            self.drag.commands.rows.clone(),
            target,
            [
                ("source".to_owned(), source),
                ("copy".to_owned(), CommandArgumentValue::Boolean(copy)),
            ],
            cx,
        );
    }

    /// Run the file drop command for `files` dropped onto row `target`.
    fn drop_files_on(&mut self, files: &ExternalPaths, target: &str, cx: &mut Context<Self>) {
        let uris = files
            .paths()
            .iter()
            .filter_map(|path| OpenRequest::from_path(path, Path::new("/")).ok())
            .map(|request| CommandArgumentValue::String(request.uri().to_string()))
            .collect::<Vec<_>>();
        if uris.is_empty() {
            return;
        }
        self.run_drop(
            self.drag.commands.files.clone(),
            target,
            [("files".to_owned(), CommandArgumentValue::Array(uris))],
            cx,
        );
    }

    /// Run `command` for a drop onto row `target`, which joins its `fields`.
    fn run_drop<const N: usize>(
        &mut self,
        command: Option<String>,
        target: &str,
        fields: [(String, CommandArgumentValue); N],
        cx: &mut Context<Self>,
    ) {
        let (Some(provider), Some(command)) = (self.state.provider(), command) else {
            return;
        };
        let Some(item) = self.state.item(target).filter(|item| item.drop_target) else {
            return;
        };
        let target = row_argument(target, &item.arguments);
        let arguments = CommandArgumentValue::Object(
            fields
                .into_iter()
                .chain([("target".to_owned(), target)])
                .collect(),
        );
        cx.emit(TreeViewEvent::InvokeCommand {
            provider,
            command,
            arguments,
            window: self.state.window().to_owned(),
            view: self.state.view(),
            resources: Vec::new(),
            started: None,
        });
    }

    /// The drag ended, by a drop or a cancel, or left the window.
    pub(super) fn end_drag(&mut self, cx: &mut Context<Self>) {
        self.drag.hover = None;
        self.drag.hover_epoch += 1;
        self.drag.space = false;
        self.drag.edge = 0;
        cx.notify();
    }
}
