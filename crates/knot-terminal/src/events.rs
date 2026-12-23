//! Effects that parsing raises: replies to the program and notices for the
//! embedder.
//!
//! libghostty reports effects through C callbacks while
//! [`Terminal::write`](crate::Terminal::write) runs. The callbacks registered
//! here turn them into [`TerminalEvent`]s, in stream order, for the handler
//! set with [`Terminal::set_event_handler`](crate::Terminal::set_event_handler).
//! No clipboard callback is registered, so the terminal ignores OSC 52 reads
//! and writes.

use std::{ffi::c_void, slice};

use crate::{ffi, terminal::TerminalSize};

/// An effect of program output, in the order the output raised it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalEvent {
    /// Bytes the terminal answers the program with, such as a status or
    /// color report; they belong on the PTY's input.
    Reply(Vec<u8>),
    /// The program set the title (OSC 0 or 2).
    Title(String),
    /// The program rang the bell.
    Bell,
    /// The program reported its working directory (OSC 7, 9, or 1337) as
    /// it sent it: a `file://` URI or a path; empty when cleared.
    WorkingDirectory(String),
    /// The program asked for a desktop notification (OSC 9 or 777). The
    /// title is empty when the program gave none.
    Notification { title: String, body: String },
    /// The program reported the status of the record `id` (OSC 7501),
    /// replacing it whole. The root record's ID is empty, and `/` separates
    /// a record from those beneath it.
    ProgramStatus { id: String, report: ProgramReport },
    /// The program withdrew the record with this ID and those beneath it
    /// (OSC 7501); an empty ID withdraws every record. A full reset does so
    /// too.
    ProgramStatusCleared(String),
    /// The program reported its progress (OSC 9;4), or removed it, as a
    /// full reset does too.
    Progress(Option<ProgressReport>),
    /// The shell started drawing its main prompt (OSC 133).
    PromptStart,
}

/// What a program reports about one record. Text is empty when the program
/// gave none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramReport {
    pub state: ProgramState,
    /// The percentage of a working or blocked record, when known.
    pub percent: Option<u8>,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramState {
    /// At rest, waiting for the next instruction.
    Idle,
    Working,
    /// Unable to continue until the user acts.
    Blocked,
    Done,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgressReport {
    pub state: ProgressState,
    pub percent: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressState {
    Working,
    Paused,
    Error,
}

pub(crate) type EventHandler = Box<dyn FnMut(TerminalEvent) + Send>;

/// What the callbacks reach through the terminal's userdata pointer.
pub(crate) struct Callbacks {
    /// The geometry that size reports describe.
    pub(crate) size: TerminalSize,
    pub(crate) handler: Option<EventHandler>,
}

/// Registers every callback on `raw`, with `callbacks` as userdata.
///
/// # Safety
///
/// `callbacks` must stay valid, and not be accessed through a reference
/// during any terminal call, until `raw` is freed.
pub(crate) unsafe fn register(raw: ffi::GhosttyTerminal, callbacks: *mut Callbacks) {
    let options: [(ffi::GhosttyTerminalOption, *const c_void); 10] = [
        (ffi::GHOSTTY_TERMINAL_OPT_USERDATA, callbacks.cast()),
        (
            ffi::GHOSTTY_TERMINAL_OPT_WRITE_PTY,
            write_pty as *const c_void,
        ),
        (ffi::GHOSTTY_TERMINAL_OPT_BELL, bell as *const c_void),
        (
            ffi::GHOSTTY_TERMINAL_OPT_TITLE_CHANGED,
            title_changed as *const c_void,
        ),
        (
            ffi::GHOSTTY_TERMINAL_OPT_PWD_CHANGED,
            pwd_changed as *const c_void,
        ),
        (
            ffi::GHOSTTY_TERMINAL_OPT_DESKTOP_NOTIFICATION,
            desktop_notification as *const c_void,
        ),
        // Registering this also makes the terminal answer the support query.
        (
            ffi::GHOSTTY_TERMINAL_OPT_PROGRAM_STATUS,
            program_status as *const c_void,
        ),
        (
            ffi::GHOSTTY_TERMINAL_OPT_PROGRESS_REPORT,
            progress_report as *const c_void,
        ),
        (
            ffi::GHOSTTY_TERMINAL_OPT_SEMANTIC_PROMPT,
            semantic_prompt as *const c_void,
        ),
        (ffi::GHOSTTY_TERMINAL_OPT_SIZE, size as *const c_void),
    ];
    for (option, value) in options {
        // SAFETY: each callback option takes the function itself, with the
        // signature its typedef declares; userdata is an opaque pointer.
        crate::terminal::check(
            unsafe { ffi::ghostty_terminal_set(raw, option, value) },
            "registering a terminal callback",
        );
    }
}

/// # Safety
///
/// `userdata` is the pointer [`register`] installed, and no reference to
/// it is live.
unsafe fn emit(userdata: *mut c_void, event: TerminalEvent) {
    // SAFETY: guaranteed by the caller.
    let callbacks = unsafe { &mut *userdata.cast::<Callbacks>() };
    if let Some(handler) = callbacks.handler.as_mut() {
        handler(event);
    }
}

/// Reads a borrowed string the terminal holds, such as its title.
///
/// # Safety
///
/// `raw` is live and `data` is a kind whose output is a `GhosttyString`.
unsafe fn read_string(raw: ffi::GhosttyTerminal, data: ffi::GhosttyTerminalData) -> String {
    let mut string = ffi::GhosttyString {
        ptr: std::ptr::null(),
        len: 0,
    };
    // SAFETY: guaranteed by the caller.
    let result = unsafe {
        ffi::ghostty_terminal_get(raw, data, (&mut string as *mut ffi::GhosttyString).cast())
    };
    if result != ffi::GHOSTTY_SUCCESS {
        return String::new();
    }
    // SAFETY: the library returned a readable string.
    unsafe { copy_string(string) }
}

/// # Safety
///
/// `string` points to `len` readable bytes, unless it is empty.
unsafe fn copy_string(string: ffi::GhosttyString) -> String {
    if string.len == 0 {
        return String::new();
    }
    // SAFETY: guaranteed by the caller.
    String::from_utf8_lossy(unsafe { slice::from_raw_parts(string.ptr, string.len) }).into_owned()
}

unsafe extern "C" fn write_pty(
    _raw: ffi::GhosttyTerminal,
    userdata: *mut c_void,
    data: *const u8,
    len: usize,
) {
    // SAFETY: the library passes `len` readable bytes for the call.
    let bytes = unsafe { slice::from_raw_parts(data, len) }.to_vec();
    // SAFETY: the library passes back the registered userdata.
    unsafe { emit(userdata, TerminalEvent::Reply(bytes)) };
}

unsafe extern "C" fn bell(_raw: ffi::GhosttyTerminal, userdata: *mut c_void) {
    // SAFETY: the library passes back the registered userdata.
    unsafe { emit(userdata, TerminalEvent::Bell) };
}

unsafe extern "C" fn title_changed(raw: ffi::GhosttyTerminal, userdata: *mut c_void) {
    // SAFETY: the callback receives the live terminal, and the title is a string.
    let title = unsafe { read_string(raw, ffi::GHOSTTY_TERMINAL_DATA_TITLE) };
    // SAFETY: the library passes back the registered userdata.
    unsafe { emit(userdata, TerminalEvent::Title(title)) };
}

unsafe extern "C" fn pwd_changed(raw: ffi::GhosttyTerminal, userdata: *mut c_void) {
    // SAFETY: the callback receives the live terminal, and the pwd is a string.
    let directory = unsafe { read_string(raw, ffi::GHOSTTY_TERMINAL_DATA_PWD) };
    // SAFETY: the library passes back the registered userdata.
    unsafe { emit(userdata, TerminalEvent::WorkingDirectory(directory)) };
}

unsafe extern "C" fn desktop_notification(
    _raw: ffi::GhosttyTerminal,
    userdata: *mut c_void,
    notification: *const ffi::GhosttyTerminalDesktopNotification,
) {
    // SAFETY: the library passes a readable notification for the call.
    let notification = unsafe { *notification };
    // SAFETY: its strings are readable for the call.
    let (title, body) = unsafe {
        (
            copy_string(notification.title),
            copy_string(notification.body),
        )
    };
    // SAFETY: the library passes back the registered userdata.
    unsafe { emit(userdata, TerminalEvent::Notification { title, body }) };
}

unsafe extern "C" fn program_status(
    _raw: ffi::GhosttyTerminal,
    userdata: *mut c_void,
    report: *const ffi::GhosttyTerminalProgramStatus,
) {
    // SAFETY: the library passes a readable report for the call.
    let report = unsafe { *report };
    // SAFETY: its strings are readable for the call.
    let (id, title, message) = unsafe {
        (
            copy_string(report.id),
            copy_string(report.title),
            copy_string(report.message),
        )
    };
    let state = match report.state {
        ffi::GHOSTTY_PROGRAM_STATUS_STATE_IDLE => Some(ProgramState::Idle),
        ffi::GHOSTTY_PROGRAM_STATUS_STATE_WORKING => Some(ProgramState::Working),
        ffi::GHOSTTY_PROGRAM_STATUS_STATE_BLOCKED => Some(ProgramState::Blocked),
        ffi::GHOSTTY_PROGRAM_STATUS_STATE_DONE => Some(ProgramState::Done),
        ffi::GHOSTTY_PROGRAM_STATUS_STATE_ERROR => Some(ProgramState::Error),
        ffi::GHOSTTY_PROGRAM_STATUS_STATE_CLEAR => None,
        _ => return,
    };
    let event = match state {
        Some(state) => TerminalEvent::ProgramStatus {
            id,
            report: ProgramReport {
                state,
                percent: percent(report.progress),
                title,
                message,
            },
        },
        None => TerminalEvent::ProgramStatusCleared(id),
    };
    // SAFETY: the library passes back the registered userdata.
    unsafe { emit(userdata, event) };
}

unsafe extern "C" fn progress_report(
    _raw: ffi::GhosttyTerminal,
    userdata: *mut c_void,
    report: *const ffi::GhosttyTerminalProgressReport,
) {
    // SAFETY: the library passes a readable report for the call.
    let report = unsafe { *report };
    let progress = |state, percent| Some(ProgressReport { state, percent });
    let known = percent(report.progress);
    let event = TerminalEvent::Progress(match report.state {
        ffi::GHOSTTY_TERMINAL_PROGRESS_STATE_REMOVE => None,
        ffi::GHOSTTY_TERMINAL_PROGRESS_STATE_SET => progress(ProgressState::Working, known),
        ffi::GHOSTTY_TERMINAL_PROGRESS_STATE_INDETERMINATE => {
            progress(ProgressState::Working, None)
        }
        ffi::GHOSTTY_TERMINAL_PROGRESS_STATE_ERROR => progress(ProgressState::Error, known),
        ffi::GHOSTTY_TERMINAL_PROGRESS_STATE_PAUSE => progress(ProgressState::Paused, known),
        _ => return,
    });
    // SAFETY: the library passes back the registered userdata.
    unsafe { emit(userdata, event) };
}

/// A reported percentage, which is negative when absent.
fn percent(progress: i8) -> Option<u8> {
    u8::try_from(progress).ok()
}

unsafe extern "C" fn semantic_prompt(
    _raw: ffi::GhosttyTerminal,
    userdata: *mut c_void,
    event: *const ffi::GhosttyTerminalSemanticPrompt,
) {
    // SAFETY: the library passes a readable event for the call.
    let event = unsafe { *event };
    if event.kind == ffi::GHOSTTY_SEMANTIC_PROMPT_PROMPT_START
        && event.prompt_kind == ffi::GHOSTTY_SEMANTIC_PROMPT_PROMPT_PRIMARY
    {
        // SAFETY: the library passes back the registered userdata.
        unsafe { emit(userdata, TerminalEvent::PromptStart) };
    }
}

unsafe extern "C" fn size(
    _raw: ffi::GhosttyTerminal,
    userdata: *mut c_void,
    out: *mut ffi::GhosttySizeReportSize,
) -> bool {
    // SAFETY: the library passes back the registered userdata, and no
    // reference to it is live during a terminal call.
    let size = unsafe { &*userdata.cast::<Callbacks>() }.size;
    // SAFETY: the library passes a writable report.
    unsafe {
        *out = ffi::GhosttySizeReportSize {
            rows: size.rows,
            columns: size.columns,
            cell_width: size.cell_width,
            cell_height: size.cell_height,
        };
    }
    true
}
