//! The PTY engine: runs a program on a pseudo-terminal and feeds its output
//! to a [`Terminal`].
//!
//! Three threads serve each engine. The reader parses output into the
//! terminal under its lock. The writer sends input and the terminal's replies
//! to the PTY, so neither the reader nor the caller blocks on a program that
//! stops reading. The waiter reaps the child and reports its exit once the
//! reader has drained the remaining output.

#[cfg_attr(unix, path = "pty/unix.rs")]
#[cfg_attr(windows, path = "pty/windows.rs")]
mod sys;

use std::{
    fmt,
    io::{self, Read, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use crate::{Terminal, TerminalEvent, TerminalSize};

/// How long the waiter lets the reader drain output after the child exits.
/// Output never ends while a background job keeps the PTY open, nor on
/// ConPTY.
const DRAIN_TIMEOUT: Duration = Duration::from_millis(200);
const READ_BUFFER: usize = 64 * 1024;

/// A program and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    pub program: String,
    pub args: Vec<String>,
    /// Whether `args` are joined verbatim on Windows instead of quoted for
    /// the C runtime; ignored on Unix.
    pub verbatim_args: bool,
}

impl Shell {
    pub fn new(program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            program: program.into(),
            args,
            verbatim_args: false,
        }
    }

    pub fn with_verbatim_args(mut self, verbatim_args: bool) -> Self {
        self.verbatim_args = verbatim_args;
        self
    }
}

/// What [`Pty::spawn`] runs, and where.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PtyOptions {
    /// The program to run; the user's shell when `None`. On macOS the
    /// user's shell runs as a login shell under `login`.
    pub shell: Option<Shell>,
    /// Where the program starts; the home directory when `None` or not a
    /// directory.
    pub working_directory: Option<PathBuf>,
    /// Variables set on top of the editor's environment.
    pub env: Vec<(String, String)>,
    /// Whether the program starts with only `env`, not the editor's own
    /// environment.
    pub clean_env: bool,
}

/// What the engine reports, from its threads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PtyEvent {
    /// Output changed the terminal.
    Output,
    /// An effect of the output. Replies never appear here: the engine
    /// writes them to the PTY itself, in stream order.
    Terminal(TerminalEvent),
    /// The program exited, after its last output reached the terminal. No
    /// event follows.
    Exited(ExitStatus),
}

/// How a program ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExitStatus {
    pub code: u32,
    /// The signal that ended the program, described by the platform.
    pub signal: Option<String>,
}

impl fmt::Display for ExitStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.signal {
            Some(signal) => write!(f, "terminated by {signal}"),
            None => write!(f, "exit code {}", self.code),
        }
    }
}

type Input = Arc<Mutex<Option<mpsc::Sender<Vec<u8>>>>>;

/// A running program on a PTY, feeding a terminal. Dropping it shuts the
/// program down without waiting for it; the terminal keeps its screen.
pub struct Pty {
    terminal: Arc<Mutex<Terminal>>,
    master: sys::Master,
    /// The writer thread's queue; taken on shutdown, which ends the thread.
    input: Input,
    killer: sys::Killer,
    pid: Option<u32>,
    /// Cleared on shutdown; no event is reported afterwards.
    running: Arc<AtomicBool>,
    exited: Arc<AtomicBool>,
}

impl Pty {
    /// Runs the program of `options` on a PTY of the terminal's size.
    ///
    /// The engine takes over the terminal's event handler and calls
    /// `listener` from its threads; the listener must not lock the terminal,
    /// since terminal events arrive while the reader holds the lock.
    pub fn spawn(
        terminal: Arc<Mutex<Terminal>>,
        options: &PtyOptions,
        listener: impl Fn(PtyEvent) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let size = lock(&terminal).size();
        let sys::Spawned {
            master,
            mut reader,
            mut writer,
            mut child,
            killer,
            pid,
        } = sys::spawn(size, options)?;

        let running = Arc::new(AtomicBool::new(true));
        let exited = Arc::new(AtomicBool::new(false));
        let emit = Arc::new({
            let running = running.clone();
            move |event| {
                if running.load(Ordering::Acquire) {
                    listener(event);
                }
            }
        });
        let (input_tx, input_rx) = mpsc::channel::<Vec<u8>>();
        let input: Input = Arc::new(Mutex::new(Some(input_tx)));
        lock(&terminal).set_event_handler({
            let input = input.clone();
            let emit = emit.clone();
            move |event| match event {
                TerminalEvent::Reply(bytes) => send(&input, bytes),
                event => emit(PtyEvent::Terminal(event)),
            }
        });

        thread::Builder::new()
            .name("terminal writer".into())
            .spawn(move || {
                for bytes in input_rx {
                    if writer
                        .write_all(&bytes)
                        .and_then(|()| writer.flush())
                        .is_err()
                    {
                        break;
                    }
                }
            })?;

        let (drained_tx, drained_rx) = mpsc::channel::<()>();
        thread::Builder::new()
            .name("terminal reader".into())
            .spawn({
                let terminal = terminal.clone();
                let running = running.clone();
                let emit = emit.clone();
                move || {
                    let mut buffer = vec![0; READ_BUFFER];
                    while running.load(Ordering::Acquire) {
                        let count = match reader.read(&mut buffer) {
                            Ok(0) => break,
                            Ok(count) => count,
                            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                            Err(_) => break,
                        };
                        if !running.load(Ordering::Acquire) {
                            break;
                        }
                        lock(&terminal).write(&buffer[..count]);
                        emit(PtyEvent::Output);
                    }
                    drop(reader);
                    drop(drained_tx);
                }
            })?;

        thread::Builder::new()
            .name("terminal waiter".into())
            .spawn({
                let exited = exited.clone();
                move || {
                    let status = child.wait();
                    exited.store(true, Ordering::Release);
                    let _ = drained_rx.recv_timeout(DRAIN_TIMEOUT);
                    let status = status.unwrap_or(ExitStatus {
                        code: 1,
                        signal: None,
                    });
                    emit(PtyEvent::Exited(status));
                }
            })?;

        Ok(Self {
            terminal,
            master,
            input,
            killer,
            pid,
            running,
            exited,
        })
    }

    /// The terminal the program's output feeds.
    pub fn terminal(&self) -> &Arc<Mutex<Terminal>> {
        &self.terminal
    }

    /// The child's process id, where the platform has one.
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// The process group leading the terminal's foreground, such as the
    /// shell at its prompt or the program it runs, where the platform can
    /// tell; otherwise the child.
    pub fn foreground_pid(&self) -> Option<u32> {
        self.master.foreground_pid().or(self.pid)
    }

    /// Sends `bytes` to the program's input.
    pub fn write(&self, bytes: impl Into<Vec<u8>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            send(&self.input, bytes);
        }
    }

    /// Resizes the terminal, then the PTY, which tells the program.
    pub fn resize(&self, size: TerminalSize) {
        let size = {
            let mut terminal = lock(&self.terminal);
            terminal.resize(size);
            terminal.size()
        };
        let _ = self.master.resize(size);
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        self.input.lock().expect("terminal input poisoned").take();
        if self.exited.load(Ordering::Acquire) {
            return;
        }
        // A hangup on Unix; termination on Windows. The waiter reaps the
        // child, and the PTY closes when `master` drops.
        let _ = self.killer.kill();
    }
}

fn lock(terminal: &Mutex<Terminal>) -> std::sync::MutexGuard<'_, Terminal> {
    terminal.lock().expect("terminal poisoned")
}

fn send(input: &Input, bytes: Vec<u8>) {
    if let Some(input) = input.lock().expect("terminal input poisoned").as_ref() {
        let _ = input.send(bytes);
    }
}
