use crate::app::convert::ThemePaint as _;
use gpui::prelude::FluentBuilder;
use gpui::*;
use knot_terminal::{
    CellWidth, CursorStyle as TerminalCursor, Key, KeyEvent, Mode, MouseAction,
    MouseButton as ReportButton, MouseEvent as ReportEvent, Point as TerminalPoint,
    Pointer as TerminalPointer, RenderState, Rgb, Scroll, TerminalSize, Underline,
};
use std::{ops::Range, rc::Rc};

use crate::app::keys::Keystroke;

use crate::app::{
    TERMINAL_KEY_CONTEXT,
    link_open::{LinkOpener, browser_opener, link_modifier},
    product::KnotWindow,
    settings::{self, ApplicationSettings, SettingsScope},
    terminal::colors::{TerminalPalette, dim},
    terminal::input::{InputModes, MouseTracking, terminal_key_bytes},
    terminal::layout::TerminalLayout,
    terminal::links::{
        FileCandidate, FileLocation, LinkDestination, LinkGrid, LinkGridBuilder, LinkTarget,
        ResolvedFiles,
    },
    terminal::mouse::{
        PointerOwner, PointerState, WheelRoute, report_button, report_modifiers, wheel_route,
    },
    terminal::session::{TerminalAttachment, TerminalSession, TerminalStatus, lock},
    theme::{color, theme},
    typography::{self, bold, italic},
};

/// The settings scope of terminals.
fn terminal_scope() -> SettingsScope {
    SettingsScope {
        view: Some(TERMINAL_KEY_CONTEXT.into()),
        ..Default::default()
    }
}

/// The terminal's text size, from `font.size` in the `terminal` view scope
/// and the application zoom.
fn font_size(cx: &App) -> f32 {
    settings::font_size(&terminal_scope(), cx) * crate::app::zoom::factor(cx)
}

/// The terminal's font settings, from `font.*` in the `terminal` view scope.
fn font_settings(cx: &App) -> knot_model::typography::FontSettings {
    settings::font_settings(&terminal_scope(), cx)
}

/// Native terminal presentation attached to one stable session.
pub(crate) struct TerminalView {
    session: Entity<TerminalSession>,
    attachment: Option<TerminalAttachment>,
    _session_subscription: Subscription,
    _settings_subscription: Subscription,
    focus: FocusHandle,
    pointer: PointerState,
    /// The generation and modes the pointer's gestures began under.
    pointer_epoch: Option<(u64, InputModes)>,
    pointer_position: Option<Point<Pixels>>,
    pointer_modifiers: Modifiers,
    /// The grid position of the last report sent, in the terminal's cell
    /// pixels.
    reported_position: Option<(f32, f32)>,
    interaction_bounds: Bounds<Pixels>,
    /// The scrollbar as of the last paint, while the scrollback overflows.
    scrollbar: Option<(Bounds<Pixels>, crate::app::scrollbar::Scroll)>,
    /// Whether the pointer is over the scrollbar, which shows stronger.
    scrollbar_hover: bool,
    /// The thumb being dragged, from mouse-down to mouse-up.
    scrollbar_drag: Option<crate::app::scrollbar::Drag>,
    layout: Option<TerminalLayout>,
    focus_subscriptions: Vec<Subscription>,
    render_state: RenderState,
    /// The links of the last painted frame.
    links: Option<LinkGrid>,
    hovered_link: Option<LinkTarget>,
    armed_link: Option<ArmedLink>,
    /// The file candidates resolved while the link modifier is held.
    file_links: FileResolution,
    open_link: LinkOpener,
    open_file: FileOpener,
}

/// Opens a file link's location, or lists several under `anchor` to choose
/// from; tests replace it.
pub(crate) type FileOpener = Rc<dyn Fn(&[FileLocation], Bounds<Pixels>, &mut App)>;

/// Resolving the displayed file candidates, under one session generation.
#[derive(Default)]
struct FileResolution {
    pending: Option<(u64, Vec<FileCandidate>, Task<()>)>,
    resolved: Option<(u64, ResolvedFiles)>,
}

/// A link pressed with the link modifier, opened if the release finds it
/// unchanged.
struct ArmedLink {
    grid: LinkGrid,
    target: LinkTarget,
    generation: u64,
    bounds: Bounds<Pixels>,
    layout: TerminalLayout,
    position: Point<Pixels>,
}

/// The armed link moves at most this far before the gesture is a drag.
const LINK_SLOP: Pixels = px(4.);

fn within_slop(a: Point<Pixels>, b: Point<Pixels>) -> bool {
    (a.x - b.x).abs() <= LINK_SLOP && (a.y - b.y).abs() <= LINK_SLOP
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum TerminalCommand {
    Copy,
    Paste,
    ToggleMouseReporting,
    Restart,
}

impl TerminalView {
    pub(crate) fn execute_terminal_command(
        &mut self,
        command: TerminalCommand,
        cx: &mut Context<Self>,
    ) -> crate::app::commands::dispatch::CommandClaim {
        use crate::app::commands::dispatch::CommandClaim;
        if self.attachment.is_none() {
            return CommandClaim::Declined;
        }
        if command == TerminalCommand::ToggleMouseReporting {
            self.cancel_pointer(cx);
            self.session
                .update(cx, |session, cx| session.toggle_mouse_reporting(cx));
            cx.notify();
            return CommandClaim::Finished(knot_protocol::CommandOutcome::Completed);
        }
        if command == TerminalCommand::Restart {
            self.restart(cx);
            return CommandClaim::Finished(knot_protocol::CommandOutcome::Completed);
        }
        if command == TerminalCommand::Paste {
            if self.session.read(cx).status() != TerminalStatus::Running {
                return CommandClaim::Declined;
            }
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                let bracketed = self
                    .session
                    .read(cx)
                    .with_terminal(|terminal| terminal.mode(Mode::BracketedPaste))
                    .unwrap_or(false);
                let text = if bracketed {
                    format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', ""))
                } else {
                    text.replace("\r\n", "\r").replace('\n', "\r")
                };
                self.send_user_input(text.into_bytes(), cx);
            }
            return CommandClaim::Finished(knot_protocol::CommandOutcome::Completed);
        }
        let selected = self
            .session
            .read(cx)
            .with_terminal(|terminal| terminal.selection_text())
            .flatten()
            .filter(|text| !text.is_empty());
        if let Some(text) = selected {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            CommandClaim::Finished(knot_protocol::CommandOutcome::Completed)
        } else {
            CommandClaim::Declined
        }
    }

    pub(crate) fn new(session: Entity<TerminalSession>, cx: &mut Context<Self>) -> Self {
        let attachment = session
            .update(cx, |session, _| session.attach())
            .expect("terminal session already has a view");
        let subscription = cx.observe(&session, |this, _, cx| {
            this.clear_links();
            this.sync_pointer(cx);
            cx.notify();
        });
        // Cells are measured during layout, so a settings change only needs
        // a repaint, which resizes the grid when the cells change.
        let settings_subscription = cx.observe_global::<ApplicationSettings>(|_, cx| cx.notify());
        cx.on_release(|view, cx| {
            view.cancel_pointer(cx);
            view.release_focus(cx);
        })
        .detach();
        let weak = session.downgrade();
        let open_file: FileOpener = Rc::new(move |locations, anchor, cx| {
            if let Some(session) = weak.upgrade() {
                KnotWindow::open_terminal_files(&session, locations, anchor, cx);
            }
        });
        Self {
            session,
            attachment: Some(attachment),
            _session_subscription: subscription,
            _settings_subscription: settings_subscription,
            focus: cx.focus_handle(),
            pointer: PointerState::default(),
            pointer_epoch: None,
            pointer_position: None,
            pointer_modifiers: Modifiers::default(),
            reported_position: None,
            interaction_bounds: Bounds::default(),
            scrollbar: None,
            scrollbar_hover: false,
            scrollbar_drag: None,
            layout: None,
            focus_subscriptions: Vec::new(),
            render_state: RenderState::new(),
            links: None,
            hovered_link: None,
            armed_link: None,
            file_links: FileResolution::default(),
            open_link: browser_opener(),
            open_file,
        }
    }

    /// Release the sole presentation before replacing or moving this view.
    pub(crate) fn detach(&mut self, cx: &mut Context<Self>) {
        self.cancel_pointer(cx);
        self.release_focus(cx);
        self.attachment = None;
        self.layout = None;
        self.reset_pointer();
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn session(&self) -> &Entity<TerminalSession> {
        &self.session
    }

    pub(crate) fn is_attached_to(&self, session: &Entity<TerminalSession>) -> bool {
        self.attachment.is_some() && &self.session == session
    }

    pub(crate) fn restart(&mut self, cx: &mut Context<Self>) {
        if self.attachment.is_none() || self.session.read(cx).runs_command() {
            return;
        }
        self.cancel_pointer(cx);
        self.session.update(cx, |session, cx| session.restart(cx));
        self.reset_pointer();
    }

    pub(crate) fn resize(&mut self, size: TerminalSize, cx: &mut Context<Self>) {
        if self.attachment.is_none() {
            return;
        }
        if self.session.read(cx).size() != size {
            self.cancel_pointer(cx);
        }
        self.session.update(cx, |session, _| session.resize(size));
    }

    /// Send a key the keymap left unclaimed to the program; false when it
    /// has no encoding or the session is not running.
    pub(crate) fn key_down(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        if self.attachment.is_none() || self.session.read(cx).status() != TerminalStatus::Running {
            return false;
        }
        let bytes = self
            .session
            .read(cx)
            .with_terminal(|terminal| terminal_key_bytes(keystroke, terminal))
            .unwrap_or_default();
        if bytes.is_empty() {
            return false;
        }
        self.send_user_input(bytes, cx);
        true
    }

    /// Send typed `text` to the program.
    pub(crate) fn insert_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.send_user_input(text.as_bytes().to_vec(), cx);
    }

    fn release_focus(&mut self, cx: &mut App) {
        if let Some(attachment) = &self.attachment {
            self.session
                .update(cx, |session, _| session.set_focus(attachment, false));
        }
    }

    fn sync_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.attachment.is_some() {
            let focused = self.focus.is_focused(window) && window.is_window_active();
            if !focused {
                self.cancel_pointer(cx);
            }
            let attachment = self.attachment.as_ref().unwrap();
            self.session
                .update(cx, |session, _| session.set_focus(attachment, focused));
            cx.notify();
        }
    }

    fn send_user_input(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if self.attachment.is_none() {
            return;
        }
        if bytes.is_empty() || self.session.read(cx).status() != TerminalStatus::Running {
            return;
        }
        self.cancel_pointer(cx);
        let attachment = self.attachment.as_ref().unwrap();
        let session = self.session.read(cx);
        session.with_terminal(|terminal| terminal.scroll_viewport(Scroll::Bottom));
        session.send_input(attachment, session.generation(), bytes);
        self.reset_pointer();
        cx.notify();
    }

    fn reset_pointer(&mut self) {
        self.clear_gestures();
        self.pointer_epoch = None;
        self.pointer_position = None;
        self.pointer_modifiers = Modifiers::default();
    }

    fn clear_gestures(&mut self) {
        self.clear_links();
        self.pointer.clear();
        self.reported_position = None;
    }

    fn clear_links(&mut self) {
        self.hovered_link = None;
        self.armed_link = None;
    }

    /// The painted link under `position`, if the pointer is over the grid.
    fn link_at(&self, position: Point<Pixels>, cx: &App) -> Option<&LinkTarget> {
        self.attachment.as_ref()?;
        if !self.interaction_bounds.contains(&position) {
            return None;
        }
        let (column, row) = self.viewport_cell(position, cx)?;
        self.links.as_ref()?.at(column, row)
    }

    fn hover_link(&mut self, position: Point<Pixels>, hovered: bool, cx: &mut Context<Self>) {
        let target = hovered
            .then(|| self.link_at(position, cx).cloned())
            .flatten();
        if target != self.hovered_link {
            self.hovered_link = target;
            cx.notify();
        }
    }

    /// The links the terminal displays now, rather than at the last paint.
    fn current_links(&mut self, cx: &App) -> Option<LinkGrid> {
        self.attachment.as_ref()?;
        let terminal = self.session.read(cx).terminal()?;
        let mut grid = LinkGrid::capture(&mut self.render_state, terminal);
        self.add_resolved_files(&mut grid, cx);
        Some(grid)
    }

    /// Adds the files resolved for `grid`'s candidates in this process.
    fn add_resolved_files(&self, grid: &mut LinkGrid, cx: &App) {
        if let Some((generation, resolved)) = &self.file_links.resolved
            && *generation == self.session.read(cx).generation()
        {
            grid.add_files(resolved);
        }
    }

    /// While the link modifier is held, resolves the painted grid's file
    /// candidates in the background, unless they are resolved or resolving.
    /// Releasing it drops both.
    fn sync_file_links(&mut self, held: bool, cx: &mut Context<Self>) {
        if !held || self.attachment.is_none() {
            self.file_links = FileResolution::default();
            return;
        }
        let generation = self.session.read(cx).generation();
        let Some(grid) = &mut self.links else {
            return;
        };
        let candidates = grid.file_candidates();
        let current = |(resolved_generation, resolved): &(u64, ResolvedFiles)| {
            *resolved_generation == generation && resolved.candidates == candidates
        };
        if let Some(resolved) = &self.file_links.resolved
            && current(resolved)
        {
            grid.add_files(&resolved.1);
            return;
        }
        if candidates.is_empty()
            || self
                .file_links
                .pending
                .as_ref()
                .is_some_and(|(pending, resolving, _)| {
                    *pending == generation && resolving == candidates
                })
        {
            return;
        }
        let Some(search) = KnotWindow::terminal_file_search(&self.session, cx) else {
            return;
        };
        let candidates = candidates.to_vec();
        let job = candidates.clone();
        let task = cx.spawn(async move |this, cx| {
            let resolved = search.resolve(job).await;
            this.update(cx, |view, cx| {
                view.finish_file_links(generation, resolved, cx)
            })
            .ok();
        });
        self.file_links.pending = Some((generation, candidates, task));
    }

    /// Keeps a resolution that is still the pending one, and arms its links
    /// in the painted grid.
    fn finish_file_links(
        &mut self,
        generation: u64,
        resolved: ResolvedFiles,
        cx: &mut Context<Self>,
    ) {
        let Some((pending, candidates, _)) = &self.file_links.pending else {
            return;
        };
        if *pending != generation
            || *candidates != resolved.candidates
            || generation != self.session.read(cx).generation()
        {
            return;
        }
        self.file_links.pending = None;
        if let Some(grid) = &mut self.links {
            grid.add_files(&resolved);
        }
        self.file_links.resolved = Some((generation, resolved));
        if let Some(position) = self.pointer_position {
            self.hover_link(position, true, cx);
        }
        cx.notify();
    }

    /// Opens the armed link if the release finds it where it was pressed,
    /// in the same frame, process, and geometry.
    fn activate_link(&mut self, armed: ArmedLink, event: &MouseUpEvent, cx: &mut Context<Self>) {
        if !link_modifier(event.modifiers)
            || !self.interaction_bounds.contains(&event.position)
            || !within_slop(event.position, armed.position)
            || armed.generation != self.session.read(cx).generation()
            || armed.bounds != self.interaction_bounds
            || Some(armed.layout) != self.layout
        {
            return;
        }
        let current = self.current_links(cx);
        let cell = self.viewport_cell(event.position, cx);
        if current.as_ref() == Some(&armed.grid)
            && cell.is_some_and(|(column, row)| {
                current.as_ref().and_then(|grid| grid.at(column, row)) == Some(&armed.target)
            })
        {
            match &armed.target.destination {
                LinkDestination::Url(url) => (self.open_link)(url, cx),
                LinkDestination::File(location) => {
                    (self.open_file)(std::slice::from_ref(location), Bounds::default(), cx)
                }
                LinkDestination::Files(locations) => {
                    if let (Some(layout), Some((column, row))) = (self.layout, cell) {
                        let anchor = Bounds::new(
                            layout.origin(self.interaction_bounds, column, row),
                            size(layout.cell_width, layout.cell_height),
                        );
                        (self.open_file)(locations, anchor, cx)
                    }
                }
            }
        }
    }

    /// Starts a local selection at `position`, clearing the previous one.
    fn start_selection(
        &mut self,
        position: Point<Pixels>,
        click_count: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self.terminal_pointer(position, cx) else {
            return;
        };
        let click_count = click_count.clamp(1, usize::from(u8::MAX)) as u8;
        self.session
            .read(cx)
            .with_terminal(|terminal| terminal.select_press(at, click_count));
        cx.notify();
    }

    /// Extends the selection to `position`. The terminal keeps the anchor
    /// on its text as the viewport scrolls.
    fn extend_selection(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(at) = self.terminal_pointer(position, cx) else {
            return;
        };
        self.session
            .read(cx)
            .with_terminal(|terminal| terminal.select_drag(at));
        cx.notify();
    }

    fn end_selection(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(at) = self.terminal_pointer(position, cx) else {
            return;
        };
        self.session
            .read(cx)
            .with_terminal(|terminal| terminal.select_release(at));
        cx.notify();
    }

    fn cancel_pointer(&mut self, cx: &App) {
        if let Some(position) = self.pointer_position {
            let session = self.session.read(cx);
            let mode = session
                .with_terminal(|terminal| InputModes::read(terminal))
                .unwrap_or_default();
            if self.pointer_epoch == Some((session.generation(), mode))
                && mode.mouse_reporting()
                && let Some(at) = self.report_position(position, cx)
            {
                for button in self.pointer.application_buttons() {
                    let release = self.release_bytes(button, self.pointer_modifiers, at, cx);
                    self.send_pointer(release, cx);
                }
            }
        }
        self.reset_pointer();
    }

    fn sync_pointer(&mut self, cx: &App) -> Option<InputModes> {
        if self.attachment.is_none() {
            self.reset_pointer();
            return None;
        }
        let session = self.session.read(cx);
        let mut mode = if session.status() == TerminalStatus::Running {
            session
                .with_terminal(|terminal| InputModes::read(terminal))
                .unwrap_or_default()
        } else {
            InputModes::default()
        };
        if !session.mouse_reporting_enabled() {
            mode.mouse = MouseTracking::Off;
        }
        let epoch = (session.generation(), mode);
        if self.pointer_epoch.is_some_and(|previous| previous != epoch) {
            self.clear_gestures();
        }
        self.pointer_epoch = Some(epoch);
        Some(mode)
    }

    fn viewport_cell(&self, position: Point<Pixels>, cx: &App) -> Option<(usize, usize)> {
        let layout = self.layout?;
        let size = self.session.read(cx).size();
        Some(layout.cell_at(
            position,
            self.interaction_bounds,
            size.columns.into(),
            size.rows.into(),
        ))
    }

    /// Where `position` falls on the grid in the terminal's cell pixels,
    /// clamped to the grid, so reports name the cell `viewport_cell` finds.
    fn report_position(&self, position: Point<Pixels>, cx: &App) -> Option<(f32, f32)> {
        let layout = self.layout?;
        let size = self.session.read(cx).size();
        let (column, row) = self.viewport_cell(position, cx)?;
        let origin = layout.origin(self.interaction_bounds, column, row);
        let within = |offset: Pixels, cell: Pixels| (offset / cell).clamp(0., 0.99);
        Some((
            (column as f32 + within(position.x - origin.x, layout.cell_width))
                * size.cell_width as f32,
            (row as f32 + within(position.y - origin.y, layout.cell_height))
                * size.cell_height as f32,
        ))
    }

    /// The pointer at `position` as the terminal's selection gesture reads it.
    fn terminal_pointer(&self, position: Point<Pixels>, cx: &App) -> Option<TerminalPointer> {
        let (column, row) = self.viewport_cell(position, cx)?;
        let (x, y) = self.report_position(position, cx)?;
        Some(TerminalPointer {
            cell: TerminalPoint::new(column as u16, row as u16),
            x: x.into(),
            y: y.into(),
        })
    }

    fn report(
        &self,
        action: MouseAction,
        button: Option<ReportButton>,
        modifiers: Modifiers,
        (x, y): (f32, f32),
        cx: &App,
    ) -> Vec<u8> {
        let event = ReportEvent {
            action,
            button,
            modifiers: report_modifiers(modifiers),
            x,
            y,
        };
        self.session
            .read(cx)
            .with_terminal(|terminal| {
                terminal.encode_mouse(&event, action == MouseAction::Motion && button.is_some())
            })
            .unwrap_or_default()
    }

    fn release_bytes(
        &self,
        button: MouseButton,
        modifiers: Modifiers,
        at: (f32, f32),
        cx: &App,
    ) -> Vec<u8> {
        let release = |at| {
            self.report(
                MouseAction::Release,
                Some(report_button(button)),
                modifiers,
                at,
                cx,
            )
        };
        let bytes = release(at);
        if bytes.is_empty() {
            // Balance the press where the last report was when the pointer
            // is past what the format can represent.
            self.reported_position.map(release).unwrap_or_default()
        } else {
            bytes
        }
    }

    /// Sends a motion report unless it repeats the last one.
    fn send_motion(&mut self, bytes: Vec<u8>, at: (f32, f32), cx: &App) {
        if bytes.is_empty() || !self.pointer.motion_changed(&bytes) {
            return;
        }
        self.reported_position = Some(at);
        self.send_pointer(bytes, cx);
    }

    fn send_pointer(&self, bytes: Vec<u8>, cx: &App) {
        if let Some(attachment) = &self.attachment {
            let session = self.session.read(cx);
            session.send_input(attachment, session.generation(), bytes);
        }
    }

    /// Scroll the viewport so its first row is the one at `offset`.
    fn scroll_to_row(&mut self, offset: f32, cx: &mut Context<Self>) {
        let target = offset.round() as isize;
        self.session.read(cx).with_terminal(|terminal| {
            let current = terminal.scrollbar().offset as isize;
            terminal.scroll_viewport(Scroll::Delta(target - current));
        });
        cx.notify();
    }

    fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.button == MouseButton::Left
            && let Some((bounds, scroll)) = self.scrollbar
            && let Some((drag, offset)) = crate::app::scrollbar::press(
                crate::app::scrollbar::Axis::Vertical,
                bounds,
                scroll,
                event.position,
                cx,
            )
        {
            self.scrollbar_drag = Some(drag);
            self.focus.focus(window, cx);
            self.scroll_to_row(offset, cx);
            return true;
        }
        let Some(mode) = self.sync_pointer(cx) else {
            return false;
        };
        let Some((column, row)) = self.viewport_cell(event.position, cx) else {
            return false;
        };
        self.pointer_position = Some(event.position);
        self.pointer_modifiers = event.modifiers;
        self.focus.focus(window, cx);
        if event.button == MouseButton::Left
            && link_modifier(event.modifiers)
            && let (Some(grid), Some(layout)) = (self.links.clone(), self.layout)
            && let Some(target) = grid.at(column, row).cloned()
        {
            self.armed_link = Some(ArmedLink {
                grid,
                target,
                generation: self.session.read(cx).generation(),
                bounds: self.interaction_bounds,
                layout,
                position: event.position,
            });
            self.pointer.press(event.button, PointerOwner::Link);
            return true;
        }
        if mode.mouse_reporting() && !event.modifiers.shift {
            let at = self.report_position(event.position, cx).unwrap_or_default();
            let button = Some(report_button(event.button));
            let bytes = self.report(MouseAction::Press, button, event.modifiers, at, cx);
            if !bytes.is_empty() {
                self.reported_position = Some(at);
                self.pointer.press(event.button, PointerOwner::Application);
                // A drag that stays in the pressed cell reports nothing.
                let drag = self.report(MouseAction::Motion, button, event.modifiers, at, cx);
                self.pointer.motion_changed(&drag);
                self.send_pointer(bytes, cx);
            }
            return true;
        }
        if event.button == MouseButton::Left {
            self.pointer.press(event.button, PointerOwner::Local);
            self.start_selection(event.position, event.click_count, cx);
            return true;
        }
        false
    }

    fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        hovered: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(drag) = self.scrollbar_drag {
            if event.pressed_button == Some(MouseButton::Left) {
                if let Some((bounds, scroll)) = self.scrollbar {
                    let offset = drag.offset(bounds, scroll, event.position, cx);
                    self.scroll_to_row(offset, cx);
                }
                return true;
            }
            self.scrollbar_drag = None;
        }
        let over = self.scrollbar.is_some_and(|(bounds, scroll)| {
            crate::app::scrollbar::hovered(
                crate::app::scrollbar::Axis::Vertical,
                bounds,
                scroll,
                event.position,
                cx,
            )
        });
        if over != self.scrollbar_hover {
            self.scrollbar_hover = over;
            cx.notify();
        }
        let Some(mode) = self.sync_pointer(cx) else {
            return false;
        };
        self.pointer_position = Some(event.position);
        self.pointer_modifiers = event.modifiers;
        self.hover_link(event.position, hovered, cx);
        // Modifier changes reach only the focused terminal, so the pointer
        // starts resolving file links over another one.
        if hovered
            && link_modifier(event.modifiers)
            && self.file_links.pending.is_none()
            && self.file_links.resolved.is_none()
            && self
                .links
                .as_ref()
                .is_some_and(|grid| !grid.file_candidates().is_empty())
        {
            cx.notify();
        }
        if let Some(button) = event.pressed_button {
            match self.pointer.owner(button) {
                Some(PointerOwner::Link) => {
                    if !link_modifier(event.modifiers)
                        || self
                            .armed_link
                            .as_ref()
                            .is_some_and(|armed| !within_slop(event.position, armed.position))
                    {
                        self.armed_link = None;
                    }
                    return true;
                }
                Some(PointerOwner::Local) => {
                    if button == MouseButton::Left {
                        self.extend_selection(event.position, cx);
                    }
                    return true;
                }
                Some(PointerOwner::Application) => {
                    if matches!(mode.mouse, MouseTracking::Drag | MouseTracking::Motion)
                        && let Some(at) = self.report_position(event.position, cx)
                    {
                        let bytes = self.report(
                            MouseAction::Motion,
                            Some(report_button(button)),
                            event.modifiers,
                            at,
                            cx,
                        );
                        self.send_motion(bytes, at, cx);
                    }
                    return true;
                }
                None => return false,
            }
        }
        if !hovered {
            self.pointer.leave();
            return false;
        }
        if mode.mouse == MouseTracking::Motion && !event.modifiers.shift {
            if let Some(at) = self.report_position(event.position, cx) {
                let bytes = self.report(MouseAction::Motion, None, event.modifiers, at, cx);
                self.send_motion(bytes, at, cx);
            }
            return true;
        }
        false
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) -> bool {
        if self.scrollbar_drag.take().is_some() {
            cx.notify();
            return true;
        }
        if self.sync_pointer(cx).is_none() {
            return false;
        }
        self.pointer_position = Some(event.position);
        self.pointer_modifiers = event.modifiers;
        match self.pointer.release(event.button) {
            Some(PointerOwner::Application) => {
                if let Some(at) = self.report_position(event.position, cx) {
                    let release = self.release_bytes(event.button, event.modifiers, at, cx);
                    self.send_pointer(release, cx);
                }
                true
            }
            Some(PointerOwner::Link) => {
                if let Some(armed) = self.armed_link.take() {
                    self.activate_link(armed, event, cx);
                }
                true
            }
            Some(PointerOwner::Local) => {
                self.end_selection(event.position, cx);
                true
            }
            None => false,
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) -> bool {
        let Some(mode) = self.sync_pointer(cx) else {
            return false;
        };
        let Some(layout) = self.layout else {
            return false;
        };
        self.clear_links();
        let route = wheel_route(mode, event.modifiers.shift);
        let (horizontal, vertical) =
            self.pointer
                .wheel_steps(event.delta, layout.cell_width, layout.cell_height, route);
        match route {
            WheelRoute::Local => {
                if vertical != 0 {
                    // The wheel scrolls up with positive steps, the viewport
                    // with negative deltas.
                    self.session.read(cx).with_terminal(|terminal| {
                        terminal.scroll_viewport(Scroll::Delta(-(vertical as isize)))
                    });
                    cx.notify();
                }
            }
            WheelRoute::Application => {
                if let Some(at) = self.report_position(event.position, cx) {
                    let mut bytes = Vec::new();
                    for (steps, positive, negative) in [
                        (vertical, ReportButton::WheelUp, ReportButton::WheelDown),
                        (
                            horizontal,
                            ReportButton::WheelLeft,
                            ReportButton::WheelRight,
                        ),
                    ] {
                        let button = if steps > 0 { positive } else { negative };
                        bytes.extend(
                            self.report(MouseAction::Press, Some(button), event.modifiers, at, cx)
                                .repeat(steps.unsigned_abs() as usize),
                        );
                    }
                    self.send_pointer(bytes, cx);
                }
            }
            WheelRoute::Alternate => {
                let mut bytes = Vec::new();
                for (steps, positive, negative) in [
                    (vertical, Key::Up, Key::Down),
                    (horizontal, Key::Left, Key::Right),
                ] {
                    let event = KeyEvent {
                        key: Some(if steps > 0 { positive } else { negative }),
                        ..KeyEvent::default()
                    };
                    let key = self
                        .session
                        .read(cx)
                        .with_terminal(|terminal| terminal.encode_key(&event))
                        .unwrap_or_default();
                    bytes.extend(key.repeat(steps.unsigned_abs() as usize));
                }
                self.send_pointer(bytes, cx);
            }
        }
        true
    }

    #[cfg(all(test, unix))]
    pub(crate) fn interaction_bounds(&self) -> Bounds<Pixels> {
        self.interaction_bounds
    }
}

#[cfg(test)]
mod tests;

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.focus_subscriptions.is_empty() {
            self.focus_subscriptions = vec![
                cx.on_focus(&self.focus.clone(), window, Self::sync_focus),
                cx.on_blur(&self.focus.clone(), window, Self::sync_focus),
                cx.observe_window_activation(window, Self::sync_focus),
            ];
            self.sync_focus(window, cx);
        }
        let entity = cx.entity();
        let status = self.session.read(cx).status();
        let runs_command = self.session.read(cx).runs_command();
        div()
            .size_full()
            .relative()
            .bg(theme(cx).paint_color(color::TERMINAL_BACKGROUND))
            .child(
                div()
                    .size_full()
                    .track_focus(&self.focus)
                    .key_context(TERMINAL_KEY_CONTEXT)
                    .pl(crate::app::zoom::rems(
                        crate::app::design_system::chrome::TEXT_INSET,
                    ))
                    .child(TerminalElement { entity }),
            )
            .when(
                !runs_command && terminal_overlay_label(&status).is_some(),
                |this| {
                    let label = terminal_overlay_label(&status).unwrap_or_default();
                    this.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap_1()
                                    .px_4()
                                    .py_2()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(theme(cx).paint_color(color::BORDER))
                                    .bg(theme(cx).paint_color(color::TAB_BAR_BACKGROUND))
                                    .text_xs()
                                    .text_color(theme(cx).paint_color(color::TEXT_MUTED))
                                    .child(label)
                                    .child(
                                        div()
                                            .id("restart-terminal")
                                            .cursor_pointer()
                                            .text_color(theme(cx).paint_color(color::TEXT_ACCENT))
                                            .child("restart")
                                            .on_click(
                                                cx.listener(|this, _, _, cx| this.restart(cx)),
                                            ),
                                    ),
                            ),
                    )
                },
            )
    }
}

/// The overlay caption for a non-running session; `None` while running,
/// where the grid paints alone with no header chrome. The exit payload is
/// already a plain description (`exit code 0`, a signal line), so it is
/// shown verbatim instead of gaining a redundant prefix.
fn terminal_overlay_label(status: &TerminalStatus) -> Option<String> {
    match status {
        TerminalStatus::Running => None,
        TerminalStatus::Exited(status) => Some(status.clone()),
        TerminalStatus::Failed(error) => Some(format!("failed: {error}")),
        TerminalStatus::Closed => Some("closed".to_owned()),
    }
}

struct TerminalElement {
    entity: Entity<TerminalView>,
}

struct RenderCell {
    line: usize,
    column: usize,
    text: String,
    wide: bool,
    foreground: Rgb,
    background: Rgb,
    style: knot_terminal::Style,
    selected: bool,
}

/// The index ranges of `cells` to shape together. With `ligatures`,
/// consecutive single-width ASCII punctuation cells on one line that draw
/// identically form one run, so ligatures such as `->` or `!==` can form;
/// every other cell is its own run.
fn shaping_runs(
    cells: &[RenderCell],
    ligatures: bool,
    underlined: impl Fn(&RenderCell) -> bool,
) -> Vec<Range<usize>> {
    let joinable = |cell: &RenderCell| {
        ligatures
            && !cell.wide
            && !cell.style.invisible
            && cell.text.len() == 1
            && cell.text.as_bytes()[0].is_ascii_punctuation()
    };
    let looks = |cell: &RenderCell| {
        (
            cell.style.bold,
            cell.style.italic,
            cell.style.strikethrough,
            cell.foreground,
            underlined(cell),
        )
    };
    let mut runs: Vec<Range<usize>> = Vec::new();
    for (index, cell) in cells.iter().enumerate() {
        if let Some(run) = runs.last_mut()
            && run.end == index
            && joinable(cell)
            && joinable(&cells[run.start])
            && cells[index - 1].line == cell.line
            && cells[index - 1].column + 1 == cell.column
            && looks(&cells[run.start]) == looks(cell)
        {
            run.end += 1;
        } else {
            runs.push(index..index + 1);
        }
    }
    runs
}

/// Split a jointly-shaped run into one piece per cell at the cells' byte
/// boundaries. A piece whose byte range holds no glyph starts comes back
/// `None`: a gap where one glyph spans cells, which the paint loop skips.
/// Every boundary is a cell boundary by construction, so the split cannot
/// fail on bounds or encoding.
fn per_cell_pieces(shaped: &ShapedLine, cells: &[RenderCell]) -> Vec<Option<ShapedLine>> {
    let mut cursor = shaped.cursor();
    let mut pieces = Vec::with_capacity(cells.len());
    let mut end = 0;
    for cell in cells {
        end += cell.text.len();
        let piece = cursor.take_until(end);
        pieces.push((f32::from(piece.width()) > 0.).then_some(piece));
    }
    pieces
}

struct RenderCursor {
    line: usize,
    column: usize,
    style: TerminalCursor,
    color: Option<Rgb>,
}

/// One frame of the viewport, read from the session's terminal.
#[derive(Default)]
struct TerminalSnapshot {
    cells: Vec<RenderCell>,
    cursor: Option<RenderCursor>,
    links: Option<LinkGrid>,
    scrollbar: Option<knot_terminal::Scrollbar>,
}

impl TerminalSnapshot {
    fn capture(view: &mut TerminalView, cx: &App) -> Self {
        if view.attachment.is_none() {
            return Self::default();
        }
        let session = view.session.read(cx);
        let Some(terminal) = session.terminal() else {
            return Self::default();
        };
        let state = &mut view.render_state;
        state.update(terminal);
        let colors = state.colors();
        let cursor = state.cursor();
        let cursor = cursor
            .position
            .filter(|_| cursor.visible)
            .map(|(column, line)| RenderCursor {
                line: line.into(),
                // A cursor on the tail of a wide character marks the whole glyph.
                column: usize::from(column).saturating_sub(usize::from(cursor.wide_tail)),
                style: if session.focused() {
                    cursor.style
                } else {
                    TerminalCursor::BlockHollow
                },
                color: colors.cursor,
            });
        let mut cells = Vec::new();
        let mut links = LinkGridBuilder::default();
        let mut rows = state.rows();
        while let Some(mut row) = rows.next() {
            let line = usize::from(row.index());
            let selection = row.selection();
            let wrapped = row.wrapped();
            let mut row_cells = row.cells();
            let mut column = 0;
            while let Some(cell) = row_cells.next() {
                links.push(&cell);
                let index = column;
                column += 1;
                if matches!(cell.width, CellWidth::SpacerTail | CellWidth::SpacerHead) {
                    continue;
                }
                let mut foreground = cell.foreground.unwrap_or(colors.foreground);
                let mut background = cell.background.unwrap_or(colors.background);
                if cell.style.inverse {
                    std::mem::swap(&mut foreground, &mut background);
                }
                if cell.style.faint {
                    foreground = dim(foreground);
                }
                cells.push(RenderCell {
                    line,
                    column: index,
                    text: cell.text.to_owned(),
                    wide: cell.width == CellWidth::Wide,
                    foreground,
                    background,
                    style: cell.style,
                    selected: selection.is_some_and(|(start, end)| {
                        (usize::from(start)..=usize::from(end)).contains(&index)
                    }),
                });
            }
            links.end_row(wrapped);
        }
        state.clean();
        let scrollbar = lock(terminal).scrollbar();
        Self {
            cells,
            cursor,
            links: Some(links.finish(&lock(terminal))),
            scrollbar: Some(scrollbar),
        }
    }
}

/// `color` for gpui.
fn paint_rgb(color: Rgb) -> Hsla {
    rgb(color.packed()).into()
}

impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let font_settings = font_settings(cx);
        let font = typography::font(&font_settings);
        typography::report_missing_family("terminal", &font_settings, window.text_system(), cx);
        let layout =
            TerminalLayout::measure(window, &font, px(font_size(cx)), font_settings.line_height);
        let size = layout.grid_size(bounds);
        let palette = TerminalPalette::new(theme(cx));
        self.entity.update(cx, |terminal, cx| {
            if terminal.interaction_bounds != bounds || terminal.layout != Some(layout) {
                terminal.cancel_pointer(cx);
            }
            terminal.interaction_bounds = bounds;
            terminal.layout = Some(layout);
            terminal.resize(size, cx);
            if terminal.attachment.is_some() {
                terminal
                    .session
                    .update(cx, |session, _| session.set_palette(palette));
            }
        });
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let scroll_hitbox = hitbox.clone();
        let entity = self.entity.clone();
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble
                && scroll_hitbox.should_handle_scroll(window)
                && entity.update(cx, |terminal, cx| terminal.scroll(event, cx))
            {
                cx.stop_propagation();
            }
        });
        let press_hitbox = hitbox.clone();
        let entity = self.entity.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble
                && press_hitbox.is_hovered(window)
                && entity.update(cx, |terminal, cx| terminal.mouse_down(event, window, cx))
            {
                cx.stop_propagation();
            }
        });
        let motion_hitbox = hitbox.clone();
        let entity = self.entity.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                let hovered = motion_hitbox.is_hovered(window);
                if entity.update(cx, |terminal, cx| terminal.mouse_move(event, hovered, cx)) {
                    cx.stop_propagation();
                }
            }
        });
        let entity = self.entity.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble
                && entity.update(cx, |terminal, cx| terminal.mouse_up(event, cx))
            {
                cx.stop_propagation();
            }
        });

        let modifier_entity = self.entity.clone();
        window.on_modifiers_changed(move |event, _, cx| {
            modifier_entity.update(cx, |terminal, cx| {
                terminal.pointer_modifiers = event.modifiers;
                if !link_modifier(event.modifiers) {
                    terminal.armed_link = None;
                    terminal.file_links = FileResolution::default();
                }
                cx.notify();
            });
        });
        let (snapshot, hovered) = self.entity.update(cx, |view, cx| {
            let mut snapshot = TerminalSnapshot::capture(view, cx);
            view.links = snapshot.links.take();
            view.sync_file_links(link_modifier(window.modifiers()), cx);
            let hovered = view.hovered_link.clone().filter(|target| {
                view.links
                    .as_ref()
                    .is_some_and(|grid| grid.links_contain(target))
            });
            (snapshot, hovered)
        });
        let scrollbar_color = theme(cx).paint_color(color::SCROLLBAR_THUMB);
        if hovered.is_some() && link_modifier(window.modifiers()) {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        }
        let Some(layout) = self.entity.read(cx).layout else {
            return;
        };
        let cell_width = layout.cell_width;
        let cell_height = layout.cell_height;
        let mask = Some(ContentMask { bounds });
        let terminal_background = TerminalPalette::new(theme(cx)).background;
        let selection = theme(cx).paint_color(color::TERMINAL_SELECTION);
        let cursor_color = theme(cx).paint_color(color::TERMINAL_CURSOR);
        window.with_content_mask(mask, |window| {
            for cell in &snapshot.cells {
                let origin = layout.origin(bounds, cell.column, cell.line);
                if cell.background != terminal_background || cell.selected {
                    let width = if cell.wide {
                        cell_width * 2
                    } else {
                        cell_width
                    };
                    window.paint_quad(fill(
                        Bounds {
                            origin,
                            size: size(width, cell_height),
                        },
                        if cell.selected {
                            selection
                        } else {
                            paint_rgb(cell.background)
                        },
                    ));
                }
            }

            if let Some(cursor) = &snapshot.cursor {
                let cursor_color = cursor.color.map_or(cursor_color, paint_rgb);
                let origin = layout.origin(bounds, cursor.column, cursor.line);
                let cursor_bounds = match cursor.style {
                    TerminalCursor::Bar => Bounds {
                        origin,
                        size: size(px(2.), cell_height),
                    },
                    TerminalCursor::Underline => Bounds {
                        origin: point(origin.x, origin.y + cell_height - px(2.)),
                        size: size(cell_width, px(2.)),
                    },
                    TerminalCursor::BlockHollow => {
                        window.paint_quad(quad(
                            Bounds {
                                origin,
                                size: size(cell_width, cell_height),
                            },
                            0.,
                            transparent_black(),
                            px(1.),
                            cursor_color,
                            BorderStyle::Solid,
                        ));
                        Bounds {
                            origin,
                            size: size(px(0.), px(0.)),
                        }
                    }
                    TerminalCursor::Block => Bounds {
                        origin,
                        size: size(cell_width, cell_height),
                    },
                };
                if cursor_bounds.size.width > px(0.) {
                    window.paint_quad(fill(cursor_bounds, cursor_color.opacity(0.5)));
                }
            }

            let font_settings = font_settings(cx);
            let base = typography::font(&font_settings);
            let underlined = |cell: &RenderCell| {
                cell.style.underline != Underline::None
                    || hovered
                        .as_ref()
                        .is_some_and(|link| link.contains(cell.column, cell.line))
            };
            for run in shaping_runs(&snapshot.cells, font_settings.ligatures, underlined) {
                let cells = &snapshot.cells[run];
                let cell = &cells[0];
                if cell.style.invisible || cell.text.trim().is_empty() {
                    continue;
                }
                let text: String = cells.iter().map(|cell| cell.text.as_str()).collect();
                let mut font = base.clone();
                if cell.style.bold {
                    font = bold(&font);
                }
                if cell.style.italic {
                    font = italic(&font);
                }
                let run = TextRun {
                    len: text.len(),
                    font,
                    color: paint_rgb(cell.foreground),
                    background_color: None,
                    underline: underlined(cell).then(|| UnderlineStyle {
                        thickness: px(1.),
                        ..Default::default()
                    }),
                    strikethrough: cell.style.strikethrough.then(|| StrikethroughStyle {
                        thickness: px(1.),
                        ..Default::default()
                    }),
                };
                let shaped = window.text_system().shape_line(
                    SharedString::from(text),
                    layout.font_size,
                    &[run],
                    None,
                );
                // Text paints at the given snapped origin under a mask; the
                // multi-cell path below shares one mask per run.
                let mut paint_text =
                    |origin: Point<Pixels>, mask_width: Pixels, shaped: &ShapedLine| {
                        window.with_content_mask(
                            Some(ContentMask {
                                bounds: Bounds::new(origin, size(mask_width, cell_height)),
                            }),
                            |window| {
                                let origin = layout.snap(layout.text_origin(
                                    origin,
                                    shaped.ascent,
                                    shaped.descent,
                                ));
                                let _ = shaped.paint(
                                    origin,
                                    cell_height,
                                    TextAlign::Left,
                                    None,
                                    window,
                                    cx,
                                );
                            },
                        );
                    };
                // Single cells paint exactly one cell wide, as before.
                if cells.len() == 1 {
                    let origin = layout.snap(layout.origin(bounds, cell.column, cell.line));
                    let width = cell_width * if cell.wide { 2 } else { 1 };
                    paint_text(origin, width, &shaped);
                    continue;
                }
                // One piece per cell at its own snapped grid origin, so
                // columns never drift. Ligature glyphs sit on the last cell
                // of their cluster with ink overflowing left over the
                // cluster's blank cells, so every piece paints under the
                // run's mask instead of a single cell's.
                let run_origin = layout.snap(layout.origin(bounds, cell.column, cell.line));
                window.with_content_mask(
                    Some(ContentMask {
                        bounds: Bounds::new(
                            run_origin,
                            size(cell_width * cells.len(), cell_height),
                        ),
                    }),
                    |window| {
                        for (cell, piece) in cells.iter().zip(per_cell_pieces(&shaped, cells)) {
                            if let Some(piece) = piece {
                                let origin =
                                    layout.snap(layout.origin(bounds, cell.column, cell.line));
                                let origin = layout.snap(layout.text_origin(
                                    origin,
                                    piece.ascent,
                                    piece.descent,
                                ));
                                let _ = piece.paint(
                                    origin,
                                    cell_height,
                                    TextAlign::Left,
                                    None,
                                    window,
                                    cx,
                                );
                            }
                        }
                    },
                );
            }
        });
        self.entity.update(cx, |view, cx| {
            view.scrollbar = snapshot.scrollbar.map(|scrollbar| {
                (
                    bounds,
                    crate::app::scrollbar::Scroll {
                        offset: scrollbar.offset as f32,
                        total: scrollbar.total as f32,
                        visible: scrollbar.len as f32,
                    },
                )
            });
            if let Some((bounds, scroll)) = view.scrollbar {
                crate::app::scrollbar::paint_track(
                    window,
                    cx,
                    crate::app::scrollbar::Axis::Vertical,
                    bounds,
                    scroll,
                    view.scrollbar_hover || view.scrollbar_drag.is_some(),
                    scrollbar_color,
                );
                if view.scrollbar_drag.is_some()
                    || crate::app::scrollbar::hovered(
                        crate::app::scrollbar::Axis::Vertical,
                        bounds,
                        scroll,
                        window.mouse_position(),
                        cx,
                    )
                {
                    window.set_cursor_style(CursorStyle::Arrow, hitbox);
                }
            }
        });
    }
}

#[cfg(all(test, unix))]
#[path = "mouse_tests.rs"]
mod mouse_tests;

use crate::app::commands::declarations::{CommandContext, command};
use crate::app::commands::dispatch::ProductCommandTarget;
use knot_protocol::{Command, CommandArgumentValue, CommandOutcome};

fn claim_terminal(command: &Command, target: &ProductCommandTarget, cx: &App) -> bool {
    let Some(crate::app::workbench::CommandView::Terminal(view)) = target.command_view(cx) else {
        return false;
    };
    let view = view.read(cx);
    if view.attachment.is_none() {
        return false;
    }
    if command.name.as_ref() == RESTART_TERMINAL_COMMAND && view.session.read(cx).runs_command() {
        return false;
    }
    if command.arguments != CommandArgumentValue::Null {
        return true;
    }
    if command.name.as_ref() == crate::app::commands::dispatch::PASTE_COMMAND {
        return view.session.read(cx).status() == TerminalStatus::Running;
    }
    if command.name.as_ref() == crate::app::commands::dispatch::COPY_COMMAND {
        return view
            .session
            .read(cx)
            .with_terminal(|terminal| terminal.selection_text())
            .flatten()
            .is_some_and(|text| !text.is_empty());
    }
    true
}

#[command("copy", title = "Copy", icon = "edit.copy", description = "Copy the selection to the clipboard.", id = TERMINAL_COPY_COMMAND, participant = Terminal, claim = claim_terminal)]
pub(crate) async fn terminal_copy(context: CommandContext, (): ()) -> Result<(), CommandOutcome> {
    execute_terminal(context, TerminalCommand::Copy).await
}
#[command("editor.paste", title = "Paste", icon = "edit.paste", description = "Paste from the clipboard.", id = TERMINAL_PASTE_COMMAND, participant = Terminal, claim = claim_terminal)]
pub(crate) async fn terminal_paste(context: CommandContext, (): ()) -> Result<(), CommandOutcome> {
    execute_terminal(context, TerminalCommand::Paste).await
}
#[command("terminal.toggle-mouse-reporting", title = "Toggle Terminal Mouse Reporting", description = "Let the terminal program receive mouse input, or select text instead.", id = TOGGLE_TERMINAL_MOUSE_REPORTING_COMMAND, participant = Terminal, claim = claim_terminal)]
pub(crate) async fn terminal_toggle(context: CommandContext, (): ()) -> Result<(), CommandOutcome> {
    execute_terminal(context, TerminalCommand::ToggleMouseReporting).await
}
#[command("terminal.restart", title = "Restart Terminal", keywords = ["shell", "console"], description = "Restart the focused terminal session.", id = RESTART_TERMINAL_COMMAND, participant = Terminal, claim = claim_terminal)]
pub(crate) async fn terminal_restart(
    context: CommandContext,
    (): (),
) -> Result<(), CommandOutcome> {
    execute_terminal(context, TerminalCommand::Restart).await
}
async fn execute_terminal(
    context: CommandContext,
    command: TerminalCommand,
) -> Result<(), CommandOutcome> {
    context
        .foreground(move |target, cx| {
            let Some(crate::app::workbench::CommandView::Terminal(view)) = target.command_view(cx)
            else {
                return Err(CommandOutcome::InvalidTarget);
            };
            match view.update(cx, |view, cx| view.execute_terminal_command(command, cx)) {
                crate::app::commands::dispatch::CommandClaim::Finished(
                    CommandOutcome::Completed,
                ) => Ok(()),
                crate::app::commands::dispatch::CommandClaim::Declined => {
                    Err(CommandOutcome::Unavailable)
                }
                _ => unreachable!("terminal commands complete immediately"),
            }
        })
        .await
}
