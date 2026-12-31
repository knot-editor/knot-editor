//! Windows ConPTY primitives over `windows-sys`.

use std::{
    ffi::{OsStr, OsString, c_void},
    fs::File,
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStrExt as _,
        io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle},
    },
    path::{Path, PathBuf},
    ptr,
    sync::{Arc, Mutex},
};

use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    System::{
        Console::{COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole},
        Pipes::CreatePipe,
        Threading::{
            CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
            EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, GetProcessId, INFINITE,
            InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION, STARTF_USESTDHANDLES,
            STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
        },
    },
};

use super::{ExitStatus, PtyOptions, Shell};
use crate::TerminalSize;

const DEFAULT_SHELL: &str = "powershell";
const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD;.VBS;.VBE;.JS;.JSE;.WSF;.WSH;.MSC";
const STRIPPED_VARS: [&str; 4] = [
    "XDG_ACTIVATION_TOKEN",
    "DESKTOP_STARTUP_ID",
    "EDITOR",
    "VISUAL",
];

pub(super) struct Spawned {
    pub master: Master,
    pub reader: Box<dyn Read + Send>,
    pub writer: Box<dyn Write + Send>,
    pub child: Child,
    pub killer: Killer,
    pub pid: Option<u32>,
}

struct PseudoConsole(HPCON);

impl Drop for PseudoConsole {
    fn drop(&mut self) {
        // SAFETY: `self.0` was created by `CreatePseudoConsole` and is owned
        // solely by this handle. The reader thread owns the sole read end of
        // the output pipe and drops it as soon as `running` clears, so
        // `ClosePseudoConsole`'s synchronous flush cannot block on a full pipe.
        unsafe { ClosePseudoConsole(self.0) };
    }
}

pub(super) struct Master(Mutex<PseudoConsole>);

impl Master {
    pub(super) fn resize(&self, size: TerminalSize) -> io::Result<()> {
        let console = self.0.lock().expect("pseudoconsole poisoned");
        // SAFETY: `console.0` is a live `HPCON`.
        let hr = unsafe { ResizePseudoConsole(console.0, coord(size)) };
        if hr < 0 {
            return Err(io::Error::from_raw_os_error(hr));
        }
        Ok(())
    }

    pub(super) fn foreground_pid(&self) -> Option<u32> {
        None
    }
}

pub(super) struct Child {
    process: Arc<OwnedHandle>,
}

impl Child {
    pub(super) fn wait(&mut self) -> io::Result<ExitStatus> {
        let handle = self.process.as_raw_handle();
        // SAFETY: `self.process` keeps `handle` valid until `Child` and
        // `Killer` have both dropped.
        if unsafe { WaitForSingleObject(handle, INFINITE) } != WAIT_OBJECT_0 {
            return Err(io::Error::last_os_error());
        }
        let mut code = 0u32;
        // SAFETY: `handle` is a valid process handle and `code` is writable.
        if unsafe { GetExitCodeProcess(handle, &mut code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(ExitStatus { code, signal: None })
    }
}

pub(super) struct Killer {
    process: Arc<OwnedHandle>,
}

impl Killer {
    pub(super) fn kill(&mut self) -> io::Result<()> {
        // SAFETY: `self.process` keeps the handle valid; terminating an
        // already-exited process fails harmlessly.
        if unsafe { TerminateProcess(self.process.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

struct AttributeList {
    storage: Vec<usize>,
}

impl AttributeList {
    fn for_pseudoconsole(hpc: HPCON) -> io::Result<Self> {
        let mut size = 0usize;
        // SAFETY: querying the required buffer size with a null buffer.
        unsafe { InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut size) };
        if size == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = storage.as_mut_ptr().cast::<c_void>();
        // SAFETY: `storage` is pointer-aligned and holds at least `size` bytes.
        if unsafe { InitializeProcThreadAttributeList(list, 1, 0, &mut size) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let this = Self { storage };
        // SAFETY: for `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`, `lpValue` is the
        // `HPCON` value itself (cast to a pointer), not the address of one.
        let ok = unsafe {
            UpdateProcThreadAttribute(
                this.as_mut_ptr(),
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                hpc as *const c_void,
                size_of::<HPCON>(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(this)
    }

    fn as_mut_ptr(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.storage.as_ptr().cast_mut().cast::<c_void>()
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        // SAFETY: `self.storage` was initialized by
        // `InitializeProcThreadAttributeList`.
        unsafe { DeleteProcThreadAttributeList(self.as_mut_ptr()) };
    }
}

pub(super) fn spawn(size: TerminalSize, options: &PtyOptions) -> io::Result<Spawned> {
    let default_shell;
    let shell = match &options.shell {
        Some(shell) => shell,
        None => {
            default_shell = Shell::new(DEFAULT_SHELL, Vec::new());
            &default_shell
        }
    };

    let env = effective_environment(options)?;
    let cwd = resolve_working_directory(options.working_directory.as_deref(), &env);
    let executable = resolve_program(&shell.program, &env, cwd.as_deref())?;
    let exe_wide = to_wide_nul(executable.as_os_str())?;
    let mut command_line =
        build_command_line(executable.as_os_str(), &shell.args, shell.verbatim_args)?;
    let env_block = encode_environment_block(&env)?;
    let cwd_wide = cwd.as_deref().map(encode_working_directory).transpose()?;

    let (input_read, input_write) = create_pipe()?;
    let (output_read, output_write) = create_pipe()?;

    let mut hpc: HPCON = 0;
    // SAFETY: both pipe handles are valid and open for the call.
    let hr = unsafe {
        CreatePseudoConsole(
            coord(size),
            input_read.as_raw_handle(),
            output_write.as_raw_handle(),
            0,
            &mut hpc,
        )
    };
    // ConPTY duplicated its ends into `conhost.exe`; keeping them open here
    // would prevent EOF when the pseudoconsole closes.
    drop(input_read);
    drop(output_write);
    if hr < 0 {
        return Err(io::Error::from_raw_os_error(hr));
    }
    let console = PseudoConsole(hpc);
    let attributes = AttributeList::for_pseudoconsole(console.0)?;

    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    // Prevent the child from inheriting redirected stdio handles from our own
    // process (for example under a test runner) instead of attaching to ConPTY.
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
    startup.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
    startup.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
    startup.lpAttributeList = attributes.as_mut_ptr();

    let mut process_info = PROCESS_INFORMATION::default();
    // SAFETY: all wide buffers are NUL-terminated and outlive the call;
    // `attributes` outlives `CreateProcessW`.
    let created = unsafe {
        CreateProcessW(
            exe_wide.as_ptr(),
            command_line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
            env_block.as_ptr().cast::<c_void>(),
            cwd_wide.as_ref().map_or(ptr::null(), Vec::as_ptr),
            &startup.StartupInfo,
            &mut process_info,
        )
    };
    if created == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `CreateProcessW` returned a newly owned thread handle.
    let _thread = unsafe { OwnedHandle::from_raw_handle(process_info.hThread) };
    // SAFETY: `CreateProcessW` returned a newly owned process handle.
    let process = Arc::new(unsafe { OwnedHandle::from_raw_handle(process_info.hProcess) });
    // SAFETY: `process` is a valid process handle.
    let pid = match unsafe { GetProcessId(process.as_raw_handle()) } {
        0 => None,
        id => Some(id),
    };

    Ok(Spawned {
        master: Master(Mutex::new(console)),
        reader: Box::new(File::from(output_read)),
        writer: Box::new(File::from(input_write)),
        child: Child {
            process: process.clone(),
        },
        killer: Killer { process },
        pid,
    })
}

fn create_pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let mut read: HANDLE = ptr::null_mut();
    let mut write: HANDLE = ptr::null_mut();
    // SAFETY: `read` and `write` receive newly created non-inheritable pipe handles.
    if unsafe { CreatePipe(&mut read, &mut write, ptr::null(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `CreatePipe` succeeded and transferred ownership of both handles.
    unsafe {
        Ok((
            OwnedHandle::from_raw_handle(read),
            OwnedHandle::from_raw_handle(write),
        ))
    }
}

fn coord(size: TerminalSize) -> COORD {
    COORD {
        X: i16::try_from(size.columns).unwrap_or(i16::MAX).max(1),
        Y: i16::try_from(size.rows).unwrap_or(i16::MAX).max(1),
    }
}

/// Builds the child's effective `(name, value)` environment, matching names
/// case-insensitively and preserving the latest key's casing.
fn effective_environment(options: &PtyOptions) -> io::Result<Vec<(OsString, OsString)>> {
    let mut env: Vec<(OsString, OsString)> = if options.clean_env {
        Vec::new()
    } else {
        std::env::vars_os()
            .filter(|(key, _)| !STRIPPED_VARS.iter().any(|strip| env_key_eq_str(key, strip)))
            .collect()
    };
    for (name, value) in &options.env {
        // Windows environment blocks include hidden per-drive variables such as
        // `=D:=D:\...`, whose names start with `=` and carry no other `=`.
        if name.is_empty()
            || name == "="
            || name[1..].contains('=')
            || name.contains('\0')
            || value.contains('\0')
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid environment variable",
            ));
        }
        env.retain(|(existing, _)| !env_key_eq_str(existing, name));
        env.push((OsString::from(name), OsString::from(value)));
    }
    Ok(env)
}

fn env_get<'a>(env: &'a [(OsString, OsString)], name: &str) -> Option<&'a OsStr> {
    env.iter()
        .find(|(key, _)| env_key_eq_str(key, name))
        .map(|(_, value)| value.as_os_str())
}

fn env_key_eq_str(key: &OsStr, target: &str) -> bool {
    if let Some(key) = key.to_str()
        && key.is_ascii()
        && target.is_ascii()
    {
        return key.eq_ignore_ascii_case(target);
    }
    uppercase_units(key) == uppercase_units(OsStr::new(target))
}

fn uppercase_units(text: &OsStr) -> Vec<u32> {
    char::decode_utf16(text.encode_wide())
        .flat_map(|unit| unit.unwrap_or('\u{FFFD}').to_uppercase())
        .map(u32::from)
        .collect()
}

fn encode_environment_block(env: &[(OsString, OsString)]) -> io::Result<Vec<u16>> {
    let mut sorted: Vec<&(OsString, OsString)> = env.iter().collect();
    sorted.sort_by_cached_key(|(key, _)| uppercase_units(key));

    let mut block = Vec::new();
    for (key, value) in sorted {
        extend_no_nul(&mut block, key)?;
        block.push(u16::from(b'='));
        extend_no_nul(&mut block, value)?;
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

fn resolve_working_directory(
    requested: Option<&Path>,
    env: &[(OsString, OsString)],
) -> Option<PathBuf> {
    if let Some(dir) = requested
        && dir.is_dir()
    {
        return Some(if dir.is_relative() {
            std::env::current_dir().map_or_else(|_| dir.to_path_buf(), |cwd| cwd.join(dir))
        } else {
            dir.to_path_buf()
        });
    }
    env_get(env, "USERPROFILE")
        .map(PathBuf::from)
        .filter(|dir| dir.is_dir())
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .filter(|dir| dir.is_dir())
        })
        .or_else(|| std::env::current_dir().ok())
}

fn encode_working_directory(path: &Path) -> io::Result<Vec<u16>> {
    let mut wide = to_wide_nul(path.as_os_str())?;
    // `std::fs::canonicalize` produces `\\?\C:\...` verbatim disk paths, which
    // `cmd.exe` rejects as UNC working directories.
    if wide.len() < 260
        && wide.starts_with(&[
            u16::from(b'\\'),
            u16::from(b'\\'),
            u16::from(b'?'),
            u16::from(b'\\'),
        ])
        && wide.get(5) == Some(&u16::from(b':'))
    {
        wide.drain(..4);
    }
    Ok(wide)
}

fn resolve_program(
    program: &str,
    env: &[(OsString, OsString)],
    cwd: Option<&Path>,
) -> io::Result<PathBuf> {
    if program.is_empty() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "not found"));
    }
    if program.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "program name contains NUL",
        ));
    }

    let pathext = pathext_list(env);
    let has_separator = program.contains(['\\', '/']) || Path::new(program).prefix_exists();
    if has_separator {
        let base = match cwd {
            Some(cwd) if Path::new(program).is_relative() => cwd.join(program),
            _ => PathBuf::from(program),
        };
        return find_in_entry(&base, &pathext)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not found"));
    }

    let Some(search) = env_get(env, "PATH") else {
        return Err(io::Error::new(io::ErrorKind::NotFound, "not found"));
    };
    for directory in std::env::split_paths(search) {
        if directory.as_os_str().is_empty() {
            continue;
        }
        if let Some(found) = find_in_entry(&directory.join(program), &pathext) {
            return Ok(found);
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, "not found"))
}

trait PathPrefixExt {
    fn prefix_exists(&self) -> bool;
}

impl PathPrefixExt for Path {
    fn prefix_exists(&self) -> bool {
        matches!(
            self.components().next(),
            Some(std::path::Component::Prefix(_))
        )
    }
}

fn pathext_list(env: &[(OsString, OsString)]) -> Vec<String> {
    let raw = env_get(env, "PATHEXT")
        .and_then(OsStr::to_str)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_PATHEXT);
    raw.split(';')
        .map(str::trim)
        .filter(|ext| ext.starts_with('.') && ext.len() > 1)
        .map(str::to_owned)
        .collect()
}

fn find_in_entry(base: &Path, pathext: &[String]) -> Option<PathBuf> {
    let has_pathext = base.extension().and_then(OsStr::to_str).is_some_and(|ext| {
        pathext
            .iter()
            .any(|known| known[1..].eq_ignore_ascii_case(ext))
    });
    if has_pathext && base.is_file() {
        return Some(base.to_path_buf());
    }
    for ext in pathext {
        let mut candidate = base.as_os_str().to_os_string();
        candidate.push(ext);
        let candidate = PathBuf::from(candidate);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    base.is_file().then(|| base.to_path_buf())
}

/// Formats `lpCommandLine`: `argv[0]` is always `ArgvQuote`-quoted; `args` are
/// `ArgvQuote`-escaped unless `verbatim_args` is set, in which case they are
/// joined verbatim with single spaces.
fn build_command_line(
    executable: &OsStr,
    args: &[String],
    verbatim_args: bool,
) -> io::Result<Vec<u16>> {
    let mut line = Vec::new();
    append_quoted(executable, &mut line)?;
    for arg in args {
        line.push(u16::from(b' '));
        if verbatim_args {
            extend_no_nul(&mut line, OsStr::new(arg))?;
        } else {
            append_quoted(OsStr::new(arg), &mut line)?;
        }
    }
    line.push(0);
    Ok(line)
}

fn append_quoted(arg: &OsStr, out: &mut Vec<u16>) -> io::Result<()> {
    let units: Vec<u16> = arg.encode_wide().collect();
    if units.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "command line argument contains NUL",
        ));
    }
    let needs_quotes = units.is_empty()
        || units.iter().any(|&unit| {
            matches!(
                unit,
                0x20 | 0x09 | 0x0a | 0x0b | 0x22 // ' ', '\t', '\n', '\v', '"'
            )
        });
    if !needs_quotes {
        out.extend_from_slice(&units);
        return Ok(());
    }

    out.push(u16::from(b'"'));
    let mut backslashes = 0usize;
    for unit in units {
        if unit == u16::from(b'\\') {
            backslashes += 1;
        } else if unit == u16::from(b'"') {
            out.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes * 2 + 1));
            out.push(u16::from(b'"'));
            backslashes = 0;
        } else {
            out.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes));
            out.push(unit);
            backslashes = 0;
        }
    }
    out.extend(std::iter::repeat_n(u16::from(b'\\'), backslashes * 2));
    out.push(u16::from(b'"'));
    Ok(())
}

fn extend_no_nul(out: &mut Vec<u16>, text: &OsStr) -> io::Result<()> {
    for unit in text.encode_wide() {
        if unit == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "string contains interior NUL",
            ));
        }
        out.push(unit);
    }
    Ok(())
}

fn to_wide_nul(text: &OsStr) -> io::Result<Vec<u16>> {
    let mut wide = Vec::new();
    extend_no_nul(&mut wide, text)?;
    wide.push(0);
    Ok(wide)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(wide: &[u16]) -> String {
        assert_eq!(wide.last(), Some(&0));
        String::from_utf16(&wide[..wide.len() - 1]).unwrap()
    }

    #[test]
    fn quotes_arguments_for_the_c_runtime_by_default() {
        let line = build_command_line(
            OsStr::new(r"C:\Program Files\app.exe"),
            &[
                "plain".into(),
                String::new(),
                "a b".into(),
                r#"a"b"#.into(),
                r#"a\"b"#.into(),
                r"C:\dir with space\".into(),
            ],
            false,
        )
        .unwrap();
        assert_eq!(
            decode(&line),
            r#""C:\Program Files\app.exe" plain "" "a b" "a\"b" "a\\\"b" "C:\dir with space\\""#
        );
    }

    #[test]
    fn verbatim_arguments_preserve_cmd_quotes_untouched() {
        let line = build_command_line(
            OsStr::new(r"C:\Windows\System32\cmd.exe"),
            &[
                "/d".into(),
                "/s".into(),
                "/c".into(),
                r#""git commit -m "a b"""#.into(),
            ],
            true,
        )
        .unwrap();
        assert_eq!(
            decode(&line),
            r#"C:\Windows\System32\cmd.exe /d /s /c "git commit -m "a b"""#
        );
    }

    #[test]
    fn rejects_interior_nuls_in_arguments() {
        assert!(build_command_line(OsStr::new("cmd.exe"), &["a\0b".into()], false).is_err());
        assert!(build_command_line(OsStr::new("cmd.exe"), &["a\0b".into()], true).is_err());
    }

    #[test]
    fn resolves_pathext_against_child_path() {
        let dir = tempfile::tempdir().unwrap();
        // A bare POSIX shim beside `.cmd` (as in `node_modules\.bin`) must not
        // shadow the Windows executable extension from `PATHEXT`.
        std::fs::write(dir.path().join("tool"), "#!/bin/sh\n").unwrap();
        let cmd = dir.path().join("tool.cmd");
        std::fs::write(&cmd, "@echo off\r\n").unwrap();

        let env = vec![
            (
                OsString::from("Path"),
                dir.path().as_os_str().to_os_string(),
            ),
            (OsString::from("PATHEXT"), OsString::from(".EXE;.CMD")),
        ];
        assert!(
            resolve_program("tool", &env, None)
                .unwrap()
                .to_string_lossy()
                .eq_ignore_ascii_case(&cmd.to_string_lossy())
        );
        assert_eq!(resolve_program("tool.cmd", &env, None).unwrap(), cmd);
        assert_eq!(
            resolve_program("missing-tool", &env, None)
                .unwrap_err()
                .kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn clean_environment_merges_case_insensitively_with_latest_key_casing() {
        let options = PtyOptions {
            shell: None,
            working_directory: None,
            env: vec![
                ("=D:".into(), r"D:\src".into()),
                ("Path".into(), r"C:\First".into()),
                ("PATH".into(), r"C:\Second".into()),
            ],
            clean_env: true,
        };
        let env = effective_environment(&options).unwrap();
        assert_eq!(
            env,
            vec![
                (OsString::from("=D:"), OsString::from(r"D:\src")),
                (OsString::from("PATH"), OsString::from(r"C:\Second")),
            ]
        );

        for invalid in ["", "=", "A=B", "A\0B"] {
            let bad = PtyOptions {
                env: vec![(invalid.into(), "v".into())],
                clean_env: true,
                ..PtyOptions::default()
            };
            assert!(effective_environment(&bad).is_err(), "{invalid:?}");
        }
    }
}
