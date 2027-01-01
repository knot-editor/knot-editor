use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use gpui::{Context, EventEmitter, Global, Task};
use knot_model::program_status::{ProgramStatus, Record, State};
use knot_terminal::{
    ExitStatus, Mode, ProgramReport, ProgramState, ProgressReport, ProgressState, Pty, PtyEvent,
    PtyOptions, Shell, Terminal, TerminalEvent, TerminalSize,
};

use super::colors::TerminalPalette;
use crate::app::settings::{terminal_cursor_style, terminal_mouse_reporting};
use crate::app::theme::theme;

/// Rows of history the primary screen keeps.
const SCROLLBACK_LINES: usize = 10_000;
/// How long output stays quiet before the session looks for a new current
/// directory and for a program that ended without withdrawing its status: a
/// shell redraws its prompt after every command.
const QUIET_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

/// The grid before a view first lays the terminal out.
fn initial_size() -> TerminalSize {
    TerminalSize {
        columns: 80,
        rows: 11,
        // The attached view supplies measured pixel dimensions on first layout.
        cell_width: 1,
        cell_height: 1,
    }
}

/// A terminal shared by the PTY's reader thread and the foreground.
pub(crate) type SharedTerminal = Arc<Mutex<Terminal>>;

/// Locks `terminal`. A panic while it was held leaves the screen readable.
pub(crate) fn lock(terminal: &Mutex<Terminal>) -> MutexGuard<'_, Terminal> {
    terminal.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TerminalStatus {
    Running,
    Exited(String),
    Failed(String),
    Closed,
}

enum TerminalState {
    Running(Pty),
    Stopped {
        terminal: SharedTerminal,
        status: TerminalStatus,
    },
    Failed(String),
    Closed,
}

/// What a session tells the application about its program.
pub(crate) enum TerminalSessionEvent {
    /// The program rang the bell.
    Bell,
    /// The program asked for a desktop notification.
    Notification { title: String, body: String },
    /// The program reported its status or progress.
    StatusReported,
    /// The program became blocked or reported a result, or the command the
    /// session runs ended. The message is empty when the program gave none.
    Attention { state: State, message: String },
    /// The current directory changed.
    DirectoryChanged,
}

impl EventEmitter<TerminalSessionEvent> for TerminalSession {}

/// Owns one PTY, terminal, and process independently of any presentation.
pub(crate) struct TerminalSession {
    state: TerminalState,
    size: TerminalSize,
    options: PtyOptions,
    palette: TerminalPalette,
    generation: u64,
    /// The directory the current process last reported, if local.
    reported_directory: Option<PathBuf>,
    /// The current directory as of the last check.
    directory: Option<PathBuf>,
    /// What the program reports it is doing.
    program_status: ProgramStatus,
    /// The process group that led the foreground when the program last
    /// reported its status or progress.
    reporter: Option<u32>,
    /// When output last arrived, while a quiet check is pending.
    last_output: Option<std::time::Instant>,
    /// Waits for output to go quiet, then checks the directory and the
    /// program's status.
    _quiet_check: Option<Task<()>>,
    _wakeup_task: Option<Task<()>>,
    attachment: Arc<AtomicU64>,
    next_attachment: u64,
    focused: bool,
    mouse_reporting_enabled: bool,
    /// The label its tab shows when no title overrides it.
    name: String,
    /// Whether `name` was chosen with Rename Session.
    name_explicit: bool,
    /// The title the running program set, if non-empty.
    title: Option<String>,
    /// Whether the session runs a command instead of the login shell.
    runs_command: bool,
    /// The key a later open reuses this command terminal by.
    key: Option<String>,
    /// Whether the last run ended with exit code 0, once it has ended.
    succeeded: Option<bool>,
    /// Whether running the command again keeps the old output above a divider.
    append: bool,
}

/// A program a terminal runs instead of the login shell.
pub(crate) struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    /// The complete environment the program starts with.
    pub environment: Vec<(String, String)>,
    /// A label that wins over the program's title.
    pub name: Option<String>,
    /// Lets a later open with the same key run in this terminal.
    pub key: Option<String>,
    /// Keeps the old output above a divider when the key reuses a terminal.
    pub append: bool,
    /// Passes `args` verbatim on Windows instead of quoting for the C runtime.
    pub windows_verbatim_args: bool,
}

pub(crate) struct TerminalAttachment {
    active: Arc<AtomicU64>,
    id: u64,
}

impl Drop for TerminalAttachment {
    fn drop(&mut self) {
        let _ = self
            .active
            .compare_exchange(self.id, 0, Ordering::AcqRel, Ordering::Acquire);
    }
}

/// Divider marking where carried output ends and the new session begins.
const RESTART_DIVIDER: &str = "--- terminal restarted ---";

/// Writes `text`, the lines of a previous session, into a fresh terminal,
/// followed by a divider. The cursor ends below the divider, so new shell
/// output continues underneath; lines longer than the grid wrap again.
fn replay(terminal: &mut Terminal, text: &str) {
    if text.is_empty() {
        return;
    }
    let mut bytes = Vec::new();
    for line in text.lines() {
        bytes.extend_from_slice(line.as_bytes());
        bytes.extend_from_slice(b"\r\n");
    }
    bytes.extend_from_slice(RESTART_DIVIDER.as_bytes());
    bytes.extend_from_slice(b"\r\n");
    terminal.write(&bytes);
}

/// A bold green or red line that closes the output of a program, below any
/// partial line.
fn status_line(text: &str, success: bool) -> String {
    let color = if success { 32 } else { 31 };
    let text = text.replace('\n', "\r\n");
    format!("\r\n\x1b[1;{color}m{text}\x1b[0m\r\n")
}

/// The record a program's status report describes.
fn record(report: ProgramReport) -> Record {
    Record {
        state: match report.state {
            ProgramState::Idle => State::Idle,
            ProgramState::Working => State::Working,
            ProgramState::Blocked => State::Blocked,
            ProgramState::Done => State::Done,
            ProgramState::Error => State::Error,
        },
        percent: report.percent,
        title: report.title,
        message: report.message,
    }
}

/// The state and percentage of a progress report.
fn progress(report: ProgressReport) -> (State, Option<u8>) {
    let state = match report.state {
        ProgressState::Working => State::Working,
        ProgressState::Paused => State::Paused,
        ProgressState::Error => State::Error,
    };
    (state, report.percent)
}

/// The options that run `command`, and the program's file name.
fn command_options(
    working_directory: Option<PathBuf>,
    command: &CommandSpec,
) -> (PtyOptions, String) {
    let file_name = std::path::Path::new(&command.program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(&command.program)
        .to_owned();
    let options = PtyOptions {
        shell: Some(
            Shell::new(command.program.clone(), command.args.clone())
                .with_verbatim_args(command.windows_verbatim_args),
        ),
        working_directory,
        env: command.environment.clone(),
        clean_env: true,
    };
    (options, file_name)
}

/// The shell new sessions run.
pub(crate) struct ApplicationShell {
    /// The program to start, or `None` for the platform's login shell.
    pub(crate) shell: Option<Shell>,
    /// What a session is called until something else names it, such as `zsh`.
    pub(crate) name: String,
}

impl Global for ApplicationShell {}

impl ApplicationShell {
    /// The user's login shell.
    pub(crate) fn login() -> Self {
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|shell| !shell.is_empty());
        let name = shell
            .as_deref()
            .and_then(|shell| std::path::Path::new(shell).file_stem())
            .and_then(|name| name.to_str())
            .map_or_else(
                || if cfg!(windows) { "cmd" } else { "sh" }.to_owned(),
                str::to_owned,
            );
        Self { shell: None, name }
    }
}

impl TerminalSession {
    pub(crate) fn new(working_directory: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let options = PtyOptions {
            shell: cx.global::<ApplicationShell>().shell.clone(),
            working_directory,
            env: Vec::new(),
            clean_env: false,
        };
        Self::new_with_options(options, cx)
    }

    /// A session that runs `command`.
    pub(crate) fn new_command(
        working_directory: Option<PathBuf>,
        command: CommandSpec,
        cx: &mut Context<Self>,
    ) -> Self {
        let (options, name) = command_options(working_directory, &command);
        let mut this = Self::create(options, true, cx);
        this.key = command.key;
        this.append = command.append;
        this.name_command(name, command.name);
        this
    }

    fn name_command(&mut self, file_name: String, name: Option<String>) {
        match name {
            Some(name) => self.rename(name),
            None => {
                self.name = file_name;
                self.name_explicit = false;
            }
        }
    }

    /// The key a later open reuses this command terminal by.
    pub(crate) fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    /// Kills the running process and runs `command` here, clearing the
    /// output or keeping it above a divider when `command.append`.
    pub(crate) fn rerun(
        &mut self,
        working_directory: Option<PathBuf>,
        command: CommandSpec,
        cx: &mut Context<Self>,
    ) {
        let (mut options, name) = command_options(working_directory, &command);
        options.env.extend([
            ("TERM".to_owned(), "xterm-256color".to_owned()),
            ("COLORTERM".to_owned(), "truecolor".to_owned()),
        ]);
        self.options = options;
        self.append = command.append;
        self.name_command(name, command.name);
        self.restart(cx);
    }

    /// How the last run ended: `Some(true)` after exit code 0, `Some(false)`
    /// after a failure or a signal, `None` while it runs.
    pub(crate) fn succeeded(&self) -> Option<bool> {
        self.succeeded
    }

    /// Whether the session runs a command instead of the login shell.
    pub(crate) fn runs_command(&self) -> bool {
        self.runs_command
    }

    pub(crate) fn new_with_options(options: PtyOptions, cx: &mut Context<Self>) -> Self {
        Self::create(options, false, cx)
    }

    fn create(mut options: PtyOptions, runs_command: bool, cx: &mut Context<Self>) -> Self {
        options.env.extend([
            ("TERM".to_owned(), "xterm-256color".to_owned()),
            ("COLORTERM".to_owned(), "truecolor".to_owned()),
        ]);
        let mut this = Self {
            state: TerminalState::Closed,
            size: initial_size(),
            options,
            palette: TerminalPalette::new(theme(cx)),
            generation: 0,
            reported_directory: None,
            directory: None,
            program_status: ProgramStatus::default(),
            reporter: None,
            last_output: None,
            _quiet_check: None,
            _wakeup_task: None,
            attachment: Arc::new(AtomicU64::new(0)),
            next_attachment: 0,
            focused: false,
            mouse_reporting_enabled: terminal_mouse_reporting(cx),
            name: cx.global::<ApplicationShell>().name.clone(),
            name_explicit: false,
            title: None,
            runs_command,
            key: None,
            succeeded: None,
            append: false,
        };
        this.start(None, cx);
        this
    }

    /// Starts a process on a fresh terminal that first shows `carried`.
    fn start(&mut self, carried: Option<String>, cx: &mut Context<Self>) {
        crate::app::allow_thread_wakeups(cx);
        self.generation += 1;
        self.reported_directory = None;
        self.title = None;
        self.succeeded = None;
        self.program_status = ProgramStatus::default();
        self.reporter = None;
        let generation = self.generation;
        let mut terminal = Terminal::new(self.size, SCROLLBACK_LINES);
        terminal.set_default_cursor_style(terminal_cursor_style(cx));
        self.palette.apply(&mut terminal);
        if let Some(text) = carried {
            replay(&mut terminal, &text);
        }
        // Output only repaints; the other events wait in order for the
        // foreground. One pending wakeup covers any number of them.
        let (wakeups, mut wakeup_rx) = tokio::sync::mpsc::channel(1);
        let events = Arc::new(Mutex::new(Vec::new()));
        let queue = events.clone();
        let listener = move |event| {
            if !matches!(event, PtyEvent::Output) {
                queue
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(event);
            }
            let _ = wakeups.try_send(());
        };
        let terminal = Arc::new(Mutex::new(terminal));
        self.state = match Pty::spawn(terminal.clone(), &self.options, listener) {
            Ok(pty) => TerminalState::Running(pty),
            Err(error) if self.runs_command => {
                let program = self
                    .options
                    .shell
                    .as_ref()
                    .map_or("", |shell| &shell.program);
                let error = error.to_string();
                // The engine lists the whole `PATH` when it finds nothing.
                let error = if error.contains("No viable candidates") {
                    format!("cannot run {program}: not found")
                } else {
                    format!("cannot run {program}: {error}")
                };
                // The terminal is empty, so the line needs no break above it.
                let line = status_line(&error, false);
                lock(&terminal).write(line.trim_start_matches("\r\n").as_bytes());
                self.succeeded = Some(false);
                TerminalState::Stopped {
                    terminal,
                    status: TerminalStatus::Failed(error),
                }
            }
            Err(error) => TerminalState::Failed(error.to_string()),
        };
        self._wakeup_task = Some(cx.spawn(async move |this, cx| {
            while wakeup_rx.recv().await.is_some() {
                let pending =
                    std::mem::take(&mut *events.lock().unwrap_or_else(PoisonError::into_inner));
                if this
                    .update(cx, |session, cx| {
                        session.apply_events(generation, pending, cx);
                        session.schedule_quiet_check(cx);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
        self.directory = self.current_directory();
        cx.notify();
    }

    /// Whether output waits to go quiet before the session checks its
    /// directory and program.
    #[cfg(test)]
    pub(crate) fn quiet_check_pending(&self) -> bool {
        self.last_output.is_some()
    }

    /// Check the current directory and the program's status once output has
    /// been quiet for a while. Output during the wait only moves its end: one
    /// task serves it.
    fn schedule_quiet_check(&mut self, cx: &mut Context<Self>) {
        let pending = self
            .last_output
            .replace(cx.background_executor().now())
            .is_some();
        if pending {
            return;
        }
        self._quiet_check = Some(cx.spawn(async move |this, cx| {
            let mut wait = QUIET_DELAY;
            loop {
                cx.background_executor().timer(wait).await;
                let Ok(Some(remaining)) = this.update(cx, |session, cx| {
                    let quiet = session
                        .last_output
                        .map(|last| cx.background_executor().now().duration_since(last))?;
                    if quiet < QUIET_DELAY {
                        return Some(QUIET_DELAY - quiet);
                    }
                    session.last_output = None;
                    if session.reporter.is_some() && session.foreground() != session.reporter {
                        session.clear_stale_status(cx);
                        cx.notify();
                    }
                    let directory = session.current_directory();
                    if directory != session.directory {
                        session.directory = directory;
                        cx.emit(TerminalSessionEvent::DirectoryChanged);
                    }
                    None
                }) else {
                    return;
                };
                wait = remaining;
            }
        }));
    }

    fn apply_events(&mut self, generation: u64, events: Vec<PtyEvent>, cx: &mut Context<Self>) {
        if self.generation != generation {
            return;
        }
        for event in events {
            match event {
                PtyEvent::Exited(status) => {
                    let line = match &status.signal {
                        Some(signal) => format!("terminated by {signal}"),
                        None => format!("exited with code {}", status.code),
                    };
                    let success = status.signal.is_none() && status.code == 0;
                    self.with_terminal(|terminal| {
                        terminal.write(status_line(&line, success).as_bytes());
                    });
                    self.succeeded = Some(success);
                    self.finish_exit(status.to_string(), cx);
                    self.announce_end(&status, cx);
                }
                PtyEvent::Terminal(TerminalEvent::WorkingDirectory(reported)) => {
                    self.reported_directory = knot_terminal::local_directory(&reported);
                }
                PtyEvent::Terminal(TerminalEvent::Title(title)) => {
                    self.title = Some(title).filter(|title| !title.is_empty());
                }
                PtyEvent::Terminal(TerminalEvent::Bell) => cx.emit(TerminalSessionEvent::Bell),
                PtyEvent::Terminal(TerminalEvent::Notification { title, body }) => {
                    cx.emit(TerminalSessionEvent::Notification { title, body });
                }
                PtyEvent::Terminal(TerminalEvent::ProgramStatus { id, report }) => {
                    self.update_status(|status| status.report(id, record(report)), cx);
                    self.reporter = self.foreground();
                    cx.emit(TerminalSessionEvent::StatusReported);
                }
                PtyEvent::Terminal(TerminalEvent::ProgramStatusCleared(id)) => {
                    self.update_status(|status| status.clear(&id), cx);
                }
                PtyEvent::Terminal(TerminalEvent::Progress(report)) => {
                    self.program_status.set_progress(report.map(progress));
                    self.reporter = self.foreground();
                    cx.emit(TerminalSessionEvent::StatusReported);
                }
                PtyEvent::Terminal(TerminalEvent::PromptStart) => self.clear_stale_status(cx),
                // The engine answers queries itself.
                PtyEvent::Terminal(_) | PtyEvent::Output => {}
            }
        }
    }

    /// The process group leading the running terminal's foreground.
    fn foreground(&self) -> Option<u32> {
        match &self.state {
            TerminalState::Running(pty) => pty.foreground_pid(),
            _ => None,
        }
    }

    /// Drop what a program that no longer runs was doing, keeping its results.
    fn clear_stale_status(&mut self, cx: &mut Context<Self>) {
        self.update_status(ProgramStatus::clear_stale, cx);
        self.reporter = None;
    }

    /// Change the program's records, announcing what the user should hear of.
    fn update_status(&mut self, change: impl FnOnce(&mut ProgramStatus), cx: &mut Context<Self>) {
        if let Some(record) = self.program_status.update(change) {
            cx.emit(TerminalSessionEvent::Attention {
                state: record.state,
                message: record.message,
            });
        }
    }

    /// Announce how the command ended, unless its program reported that same
    /// result.
    fn announce_end(&self, status: &ExitStatus, cx: &mut Context<Self>) {
        if !self.runs_command {
            return;
        }
        let (state, message) = if self.succeeded == Some(true) {
            (State::Done, String::new())
        } else {
            (State::Error, format!("Failed: {status}"))
        };
        let reported = self.program_status.summary_with_seen();
        if reported.map(|record| record.state) != Some(state) {
            cx.emit(TerminalSessionEvent::Attention { state, message });
        }
    }

    /// What the program reports it is doing.
    pub(crate) fn program_status(&self) -> &ProgramStatus {
        &self.program_status
    }

    /// Note that the user has seen the results the program reported.
    pub(crate) fn mark_results_seen(&mut self, cx: &mut Context<Self>) {
        if self.program_status.mark_seen() {
            cx.notify();
        }
    }

    /// The name the session carries without a title: its default shell label
    /// or the one Rename Session set.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// The name Rename Session set, if any.
    pub(crate) fn explicit_name(&self) -> Option<&str> {
        self.name_explicit.then_some(self.name.as_str())
    }

    /// The title the running program set, whatever the label shows.
    #[cfg(test)]
    pub(crate) fn program_title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// The label the session's tab shows: an explicit name, else the
    /// program's title, else the default name.
    pub(crate) fn label(&self) -> &str {
        match &self.title {
            Some(title) if !self.name_explicit => title,
            _ => &self.name,
        }
    }

    /// Sets the default label, which a program's title overrides.
    pub(crate) fn set_default_name(&mut self, name: String) {
        self.name = name;
    }

    /// Sets a name that wins over any title.
    pub(crate) fn rename(&mut self, name: String) {
        self.name = name;
        self.name_explicit = true;
    }

    pub(crate) fn mouse_reporting_enabled(&self) -> bool {
        self.mouse_reporting_enabled
    }

    pub(crate) fn toggle_mouse_reporting(&mut self, cx: &mut Context<Self>) {
        self.mouse_reporting_enabled = !self.mouse_reporting_enabled;
        cx.notify();
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether the attached view has focus in an active window.
    pub(crate) fn focused(&self) -> bool {
        self.focused
    }

    fn owns_attachment(&self, attachment: &TerminalAttachment) -> bool {
        Arc::ptr_eq(&self.attachment, &attachment.active)
            && self.attachment.load(Ordering::Acquire) == attachment.id
    }

    pub(crate) fn send_input(
        &self,
        attachment: &TerminalAttachment,
        generation: u64,
        bytes: Vec<u8>,
    ) {
        if self.generation == generation && self.owns_attachment(attachment) {
            self.send(bytes);
        }
    }

    pub(crate) fn set_focus(&mut self, attachment: &TerminalAttachment, focused: bool) {
        if !self.owns_attachment(attachment) || self.focused == focused {
            return;
        }
        self.focused = focused;
        if self
            .with_terminal(|terminal| terminal.mode(Mode::FocusEvents))
            .unwrap_or(false)
        {
            self.send(if focused { b"\x1b[I" } else { b"\x1b[O" }.to_vec());
        }
    }

    fn finish_exit(&mut self, status: String, cx: &mut Context<Self>) {
        if let TerminalState::Running(pty) = &self.state {
            self.state = TerminalState::Stopped {
                terminal: pty.terminal().clone(),
                status: TerminalStatus::Exited(status),
            };
            self.clear_stale_status(cx);
        }
    }

    pub(crate) fn attach(&mut self) -> Option<TerminalAttachment> {
        if self.attachment.load(Ordering::Acquire) != 0 {
            return None;
        }
        self.next_attachment += 1;
        let id = self.next_attachment;
        self.attachment.store(id, Ordering::Release);
        Some(TerminalAttachment {
            active: self.attachment.clone(),
            id,
        })
    }

    pub(crate) fn terminal(&self) -> Option<&SharedTerminal> {
        match &self.state {
            TerminalState::Running(pty) => Some(pty.terminal()),
            TerminalState::Stopped { terminal, .. } => Some(terminal),
            TerminalState::Failed(_) | TerminalState::Closed => None,
        }
    }

    /// Runs `f` on the locked terminal, if the session has one.
    pub(crate) fn with_terminal<R>(&self, f: impl FnOnce(&mut Terminal) -> R) -> Option<R> {
        self.terminal().map(|terminal| f(&mut lock(terminal)))
    }

    pub(crate) fn status(&self) -> TerminalStatus {
        match &self.state {
            TerminalState::Running(_) => TerminalStatus::Running,
            TerminalState::Stopped { status, .. } => status.clone(),
            TerminalState::Failed(error) => TerminalStatus::Failed(error.clone()),
            TerminalState::Closed => TerminalStatus::Closed,
        }
    }

    pub(crate) fn size(&self) -> TerminalSize {
        self.size
    }

    pub(crate) fn send(&self, bytes: Vec<u8>) {
        if let TerminalState::Running(pty) = &self.state {
            pty.write(bytes);
        }
    }

    pub(crate) fn resize(&mut self, size: TerminalSize) {
        if self.size == size {
            return;
        }
        self.size = size;
        if let TerminalState::Running(pty) = &self.state {
            pty.resize(size);
        }
    }

    /// Makes `palette` the terminal's default colors.
    pub(crate) fn set_palette(&mut self, palette: TerminalPalette) {
        if self.palette != palette {
            self.palette = palette;
            self.with_terminal(|terminal| palette.apply(terminal));
        }
    }

    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self._wakeup_task = None;
        self._quiet_check = None;
        self.last_output = None;
        self.state = TerminalState::Closed;
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn working_directory(&self) -> Option<&std::path::Path> {
        self.options.working_directory.as_deref()
    }

    /// The directory the shell last reported, otherwise the one the
    /// terminal's foreground process is in now where the platform can report
    /// it, otherwise the last one found, so an ended shell keeps its
    /// directory, otherwise the directory the session started in. A remote
    /// directory counts as unreported.
    pub(crate) fn current_directory(&self) -> Option<PathBuf> {
        if let Some(reported) = &self.reported_directory {
            return Some(reported.clone());
        }
        self.foreground()
            .and_then(super::process::working_directory)
            .or_else(|| self.directory.clone())
            .or_else(|| self.options.working_directory.clone())
    }

    /// Starts a new process. A shell starts in the current directory, below
    /// the old output. A command runs again exactly as it was opened, on
    /// cleared output unless it appends.
    pub(crate) fn restart(&mut self, cx: &mut Context<Self>) {
        if !self.runs_command {
            self.options.working_directory = self.current_directory();
        }
        let carried = if self.runs_command && !self.append {
            None
        } else {
            self.with_terminal(|terminal| terminal.text())
        };
        self.close(cx);
        self.start(carried, cx);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use gpui::AppContext;

    #[gpui::test]
    fn an_old_generation_exit_cannot_stop_the_replacement(cx: &mut gpui::TestAppContext) {
        cx.update(crate::app::driver::install_test_shell);
        let session = cx.new(|cx| {
            TerminalSession::new_with_options(
                PtyOptions {
                    shell: Some(Shell::new("/bin/sh", Vec::new())),
                    ..PtyOptions::default()
                },
                cx,
            )
        });
        session.update(cx, |session, cx| {
            let generation = session.generation;
            session.restart(cx);
            assert_eq!(session.status(), TerminalStatus::Running);
            session.apply_events(
                generation,
                vec![PtyEvent::Exited(ExitStatus {
                    code: 0,
                    signal: None,
                })],
                cx,
            );
            assert_eq!(session.status(), TerminalStatus::Running);
            session.close(cx);
        });
    }
}
