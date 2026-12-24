//! Unix PTY primitives over `portable-pty`.

#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::{
    io::{self, Read, Write},
    os::fd::BorrowedFd,
};

use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

use super::{ExitStatus, PtyOptions};
use crate::TerminalSize;

pub(super) struct Spawned {
    pub master: Master,
    pub reader: Box<dyn Read + Send>,
    pub writer: Box<dyn Write + Send>,
    pub child: Child,
    pub killer: Killer,
    pub pid: Option<u32>,
}

pub(super) struct Master(Box<dyn MasterPty + Send>);

impl Master {
    pub(super) fn resize(&self, size: TerminalSize) -> io::Result<()> {
        self.0.resize(pty_size(size)).map_err(io::Error::other)
    }

    pub(super) fn foreground_pid(&self) -> Option<u32> {
        self.0
            .process_group_leader()
            .and_then(|leader| u32::try_from(leader).ok())
    }
}

pub(super) struct Child(Box<dyn portable_pty::Child + Send + Sync>);

impl Child {
    pub(super) fn wait(&mut self) -> io::Result<ExitStatus> {
        self.0.wait().map(|status| ExitStatus {
            code: status.exit_code(),
            signal: status.signal().map(str::to_owned),
        })
    }
}

pub(super) struct Killer {
    #[cfg(target_os = "macos")]
    pid: Option<u32>,
    inner: Box<dyn ChildKiller + Send + Sync>,
}

impl Killer {
    pub(super) fn kill(&mut self) -> io::Result<()> {
        // Closing the PTY on exit ends a running shell but not one still
        // starting: on macOS its open of the terminal then blocks forever.
        // The child is `login`, which survives a hangup and may not have
        // started the shell yet, so kill its process group now. A shell that
        // started has its own process group by then and hangs up when the
        // PTY closes.
        #[cfg(target_os = "macos")]
        if let Some(pid) = self.pid {
            // SAFETY: signalling a process group has no memory effects.
            unsafe {
                libc::killpg(pid as libc::pid_t, libc::SIGKILL);
            }
        }
        self.inner.kill()
    }
}

pub(super) fn spawn(size: TerminalSize, options: &PtyOptions) -> io::Result<Spawned> {
    let pair = native_pty_system()
        .openpty(pty_size(size))
        .map_err(io::Error::other)?;
    enable_utf8_input(&*pair.master);
    let reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
    let writer = writer(&*pair.master)?;
    let child = pair
        .slave
        .spawn_command(command(options))
        .map_err(io::Error::other)?;
    // The child holds the only other end, so output ends when it exits.
    drop(pair.slave);
    let pid = child.process_id();
    let killer = Killer {
        #[cfg(target_os = "macos")]
        pid,
        inner: child.clone_killer(),
    };
    Ok(Spawned {
        master: Master(pair.master),
        reader,
        writer,
        child: Child(child),
        killer,
        pid,
    })
}

fn pty_size(size: TerminalSize) -> PtySize {
    let pixels = |cells: u16, cell: u32| (u32::from(cells) * cell).min(u16::MAX.into()) as u16;
    PtySize {
        rows: size.rows,
        cols: size.columns,
        pixel_width: pixels(size.columns, size.cell_width),
        pixel_height: pixels(size.rows, size.cell_height),
    }
}

fn command(options: &PtyOptions) -> CommandBuilder {
    let mut command = match &options.shell {
        Some(shell) => {
            let mut command = CommandBuilder::new(&shell.program);
            command.args(&shell.args);
            command
        }
        None => default_shell(),
    };
    if let Some(directory) = &options.working_directory {
        command.cwd(directory);
    }
    if options.clean_env {
        command.env_clear();
    }
    // Startup notification belongs to the editor, not to programs it runs.
    command.env_remove("XDG_ACTIVATION_TOKEN");
    command.env_remove("DESKTOP_STARTUP_ID");
    // The editor's own environment may come from a shell that exported
    // these. zsh picks its vi keymap from them before reading any startup
    // file, so a shell here would edit differently than in a terminal
    // started from the desktop; its startup files set them again.
    command.env_remove("EDITOR");
    command.env_remove("VISUAL");
    for (name, value) in &options.env {
        command.env(name, value);
    }
    command
}

/// The user's shell as a login shell under `login`, so that it is a login
/// session on the terminal.
#[cfg(target_os = "macos")]
fn default_shell() -> CommandBuilder {
    let shell = CommandBuilder::new_default_prog().get_shell();
    let name = shell.rsplit('/').next().unwrap_or(&shell);
    // `login` looks for `.hushlogin` only in the working directory, so
    // check the home directory here and pass `-q` for it.
    let hushlogin = std::env::var_os("HOME")
        .is_some_and(|home| PathBuf::from(home).join(".hushlogin").exists());
    let mut command = CommandBuilder::new("/usr/bin/login");
    // -f skips authentication for the logged-in user, -l keeps the
    // directory and argv[0], -p keeps the environment, and -q acts as if
    // `.hushlogin` exists. Since -l keeps argv[0], zsh's `exec -a` gives
    // the shell the leading `-` of a login shell.
    command.args([
        if hushlogin { "-qflp" } else { "-flp" },
        &user_name(),
        "/bin/zsh",
        "-fc",
        &format!("exec -a -{name} {shell}"),
    ]);
    command
}

#[cfg(target_os = "macos")]
fn user_name() -> String {
    std::env::var("USER").unwrap_or_else(|_| {
        // SAFETY: the entry is read before any other passwd call.
        unsafe {
            let entry = libc::getpwuid(libc::getuid());
            if entry.is_null() {
                return String::new();
            }
            std::ffi::CStr::from_ptr((*entry).pw_name)
                .to_string_lossy()
                .into_owned()
        }
    })
}

#[cfg(not(target_os = "macos"))]
fn default_shell() -> CommandBuilder {
    CommandBuilder::new(CommandBuilder::new_default_prog().get_shell())
}

/// Marks the PTY's input as UTF-8, so the line discipline erases whole
/// characters.
fn enable_utf8_input(master: &dyn MasterPty) {
    let Some(fd) = master.as_raw_fd() else {
        return;
    };
    // SAFETY: `fd` is the open master and `termios` a valid buffer.
    unsafe {
        let mut termios = std::mem::zeroed::<libc::termios>();
        if libc::tcgetattr(fd, &mut termios) == 0 {
            termios.c_iflag |= libc::IUTF8;
            libc::tcsetattr(fd, libc::TCSANOW, &termios);
        }
    }
}

/// Writes to the PTY through a duplicate of its descriptor: portable-pty's
/// own writer sends a newline and EOF when dropped, which would run a
/// half-typed command as the shell shuts down.
fn writer(master: &dyn MasterPty) -> io::Result<Box<dyn Write + Send>> {
    let fd = master
        .as_raw_fd()
        .ok_or_else(|| io::Error::other("the PTY has no descriptor"))?;
    // SAFETY: `master` keeps the descriptor open for this call.
    let fd = unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned()?;
    Ok(Box::new(std::fs::File::from(fd)))
}
