//! Runs real programs through the PTY engine.

use std::{
    path::Path,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

use knot_terminal::{
    ExitStatus, Pty, PtyEvent, PtyOptions, Shell, Terminal, TerminalEvent, TerminalSize,
};

const TIMEOUT: Duration = Duration::from_secs(10);

fn size(columns: u16, rows: u16) -> TerminalSize {
    TerminalSize {
        columns,
        rows,
        cell_width: 8,
        cell_height: 16,
    }
}

#[cfg(unix)]
fn sh(script: Option<&str>) -> PtyOptions {
    PtyOptions {
        shell: Some(Shell::new(
            "/bin/sh",
            script.map_or_else(Vec::new, |script| vec!["-c".into(), script.into()]),
        )),
        ..PtyOptions::default()
    }
}

#[cfg(windows)]
fn cmd_line(line: &str) -> PtyOptions {
    PtyOptions {
        shell: Some(
            Shell::new(
                "cmd.exe",
                vec!["/d".into(), "/s".into(), "/c".into(), format!("\"{line}\"")],
            )
            .with_verbatim_args(true),
        ),
        ..PtyOptions::default()
    }
}

fn spawn(options: &PtyOptions) -> (Pty, mpsc::Receiver<PtyEvent>) {
    let terminal = Arc::new(Mutex::new(Terminal::new(size(80, 24), 1_000)));
    let (events, receiver) = mpsc::channel();
    let pty = Pty::spawn(terminal, options, move |event| {
        let _ = events.send(event);
    })
    .expect("spawning the program");
    (pty, receiver)
}

fn text(pty: &Pty) -> String {
    pty.terminal().lock().unwrap().text()
}

/// Waits until a line of the terminal's text satisfies `found`.
fn wait_for_line(pty: &Pty, found: impl Fn(&str) -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        if text(pty).lines().any(|line| found(line.trim())) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out; the terminal shows:\n{}", text(pty));
}

/// Waits until the shell shows its prompt on the last line, so that typed
/// input is not echoed before the prompt it belongs to.
fn wait_for_prompt(pty: &Pty, prompt_suffix: char) {
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        if text(pty)
            .lines()
            .last()
            .is_some_and(|line| line.trim_end().ends_with(prompt_suffix))
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out; the terminal shows:\n{}", text(pty));
}

fn wait_for_exit(events: &mpsc::Receiver<PtyEvent>) -> ExitStatus {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(remaining).expect("the program exits") {
            PtyEvent::Exited(status) => return status,
            PtyEvent::Output | PtyEvent::Terminal(_) => {}
        }
    }
}

fn display_directory(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
}

#[test]
fn output_is_on_the_screen_when_the_exit_is_reported() {
    #[cfg(unix)]
    let options = sh(Some("printf 'one\\ntwo\\n'; exit 3"));
    #[cfg(windows)]
    let options = cmd_line("(echo one& echo two) & exit /b 3");

    let (pty, events) = spawn(&options);
    assert_eq!(
        wait_for_exit(&events),
        ExitStatus {
            code: 3,
            signal: None
        }
    );
    assert_eq!(text(&pty), "one\ntwo");
}

#[test]
fn terminal_events_other_than_replies_reach_the_listener() {
    #[cfg(unix)]
    let options = sh(Some("printf '\\033]2;done\\007\\007'"));
    #[cfg(windows)]
    let options = PtyOptions {
        shell: Some(Shell::new(
            "powershell",
            vec![
                "-NoLogo".into(),
                "-NoProfile".into(),
                "-Command".into(),
                "[Console]::Out.Write([string][char]27 + ']2;done' + [char]7 + [char]7)".into(),
            ],
        )),
        ..PtyOptions::default()
    };

    let (_pty, events) = spawn(&options);
    let mut seen = Vec::new();
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(remaining).expect("the program exits") {
            PtyEvent::Exited(_) => break,
            PtyEvent::Terminal(event) => seen.push(event),
            PtyEvent::Output => {}
        }
    }
    #[cfg(unix)]
    assert_eq!(
        seen,
        [TerminalEvent::Title("done".into()), TerminalEvent::Bell]
    );
    #[cfg(windows)]
    {
        // ConPTY may emit its initial console title before the child's sequences.
        assert!(
            seen.contains(&TerminalEvent::Title("done".into())),
            "{seen:?}"
        );
        assert!(seen.contains(&TerminalEvent::Bell), "{seen:?}");
    }
}

#[cfg(unix)]
#[test]
fn a_signal_ends_the_program() {
    let (_pty, events) = spawn(&sh(Some("kill -KILL $$")));
    let status = wait_for_exit(&events);
    assert!(status.signal.is_some(), "{status:?}");
}

#[test]
fn input_round_trips() {
    #[cfg(unix)]
    {
        let (pty, _events) = spawn(&sh(None));
        wait_for_prompt(&pty, '$');
        pty.write("echo $((6 * 7))\r");
        wait_for_line(&pty, |line| line == "42");
    }
    #[cfg(windows)]
    {
        let options = PtyOptions {
            shell: Some(Shell::new("cmd.exe", vec!["/d".into()])),
            ..PtyOptions::default()
        };
        let (pty, _events) = spawn(&options);
        wait_for_prompt(&pty, '>');
        pty.write("set /a 6*7\r\n");
        wait_for_line(&pty, |line| line == "42");
    }
}

#[cfg(unix)]
#[test]
fn replies_reach_the_program() {
    let directory = tempfile::tempdir().unwrap();
    let reply = directory.path().join("reply");
    let (_pty, events) = spawn(&sh(Some(&format!(
        "stty raw -echo; printf '\\033[5n'; head -c 4 > '{}'",
        reply.display()
    ))));
    assert!(wait_for_exit(&events).signal.is_none());
    assert_eq!(std::fs::read(&reply).unwrap(), b"\x1b[0n");
}

#[test]
fn resizing_reaches_the_program() {
    #[cfg(unix)]
    {
        let (pty, _events) = spawn(&sh(None));
        wait_for_prompt(&pty, '$');
        pty.write("stty size\r");
        wait_for_line(&pty, |line| line == "24 80");
        wait_for_prompt(&pty, '$');

        pty.resize(size(100, 30));
        assert_eq!(pty.terminal().lock().unwrap().size(), size(100, 30));
        pty.write("stty size\r");
        wait_for_line(&pty, |line| line == "30 100");
    }
    #[cfg(windows)]
    {
        let script = "[Console]::Out.WriteLine(\"$(([Console]::WindowHeight)) $(([Console]::WindowWidth))\"); \
                      [Console]::In.ReadLine() | Out-Null; \
                      $deadline = [DateTime]::UtcNow.AddSeconds(5); \
                      while (([Console]::WindowWidth -ne 100 -or [Console]::WindowHeight -ne 30) -and [DateTime]::UtcNow -lt $deadline) { Start-Sleep -Milliseconds 10 }; \
                      [Console]::Out.WriteLine(\"$(([Console]::WindowHeight)) $(([Console]::WindowWidth))\")";
        let options = PtyOptions {
            shell: Some(Shell::new(
                "powershell",
                vec![
                    "-NoLogo".into(),
                    "-NoProfile".into(),
                    "-Command".into(),
                    script.into(),
                ],
            )),
            ..PtyOptions::default()
        };
        let (pty, events) = spawn(&options);
        wait_for_line(&pty, |line| line == "24 80");

        pty.resize(size(100, 30));
        assert_eq!(pty.terminal().lock().unwrap().size(), size(100, 30));
        pty.write("go\r\n");
        wait_for_exit(&events);
        wait_for_line(&pty, |line| line == "30 100");
    }
}

#[test]
fn options_set_the_directory_and_environment() {
    let directory = tempfile::tempdir().unwrap();
    let directory = directory.path().canonicalize().unwrap();
    #[cfg(unix)]
    let mut options = sh(Some("pwd -P; echo \"$KNOT_PTY_TEST\""));
    #[cfg(windows)]
    let mut options = cmd_line("cd & echo %KNOT_PTY_TEST%");

    options.working_directory = Some(directory.clone());
    options.env = vec![("KNOT_PTY_TEST".into(), "set".into())];
    let (pty, events) = spawn(&options);
    wait_for_exit(&events);
    let expected = display_directory(&directory);
    #[cfg(unix)]
    assert_eq!(text(&pty), format!("{expected}\nset"));
    #[cfg(windows)]
    {
        let lines: Vec<String> = text(&pty).lines().map(|l| l.trim().to_owned()).collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(
            lines[0].eq_ignore_ascii_case(&expected),
            "{lines:?} != {expected}"
        );
        assert_eq!(lines[1], "set");
    }
}

#[test]
fn dropping_ends_a_running_program_without_hanging() {
    #[cfg(unix)]
    let options = sh(Some("sleep 30"));
    #[cfg(windows)]
    let options = cmd_line("ping -n 30 127.0.0.1 >nul");

    let (pty, events) = spawn(&options);
    let pid = pty.pid().expect("child has a pid");
    let started = Instant::now();
    drop(pty);
    assert!(started.elapsed() < Duration::from_secs(2));

    let deadline = Instant::now() + TIMEOUT;
    while process_exists(pid) {
        assert!(Instant::now() < deadline, "the child is still running");
        std::thread::sleep(Duration::from_millis(10));
    }
    // Nothing is reported after shutdown, the exit included. A negative check:
    // no event says that the PTY's threads will send nothing more, so give a
    // wrong one time to arrive.
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        events
            .try_iter()
            .all(|event| !matches!(event, PtyEvent::Exited(_))),
    );
}

#[cfg(unix)]
fn process_exists(pid: u32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

#[cfg(windows)]
fn process_exists(pid: u32) -> bool {
    let output = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .expect("run tasklist");
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout.contains(&format!("\"{pid}\""))
}

#[cfg(windows)]
#[test]
fn verbatim_cmd_lines_preserve_inner_quotes_quoted_programs_and_operators() {
    let temp = tempfile::tempdir().unwrap();
    let spaced_dir = temp.path().join("dir with space");
    std::fs::create_dir(&spaced_dir).unwrap();
    let helper = spaced_dir.join("show args.cmd");
    std::fs::write(&helper, "@echo off\r\necho 1=%1 2=%2\r\nexit /b 7\r\n").unwrap();

    // First and last tokens are both quoted, and the second argument carries
    // spaces and `&` inside quotes, followed by `&` chaining outside.
    let line = format!(
        "\"{}\" \"alpha beta\" \"one & two\" & echo chained & exit /b 5",
        display_directory(&helper)
    );
    let (pty, events) = spawn(&cmd_line(&line));
    assert_eq!(
        wait_for_exit(&events),
        ExitStatus {
            code: 5,
            signal: None,
        }
    );
    let output = text(&pty);
    assert!(
        output.contains("1=\"alpha beta\" 2=\"one & two\""),
        "{output}"
    );
    assert!(output.contains("chained"), "{output}");
}

#[cfg(windows)]
#[test]
fn default_argv_quoting_escapes_spaces_quotes_and_trailing_backslashes() {
    let temp = tempfile::tempdir().unwrap();
    let script = temp.path().join("args.ps1");
    std::fs::write(&script, "$args | ForEach-Object { \"[$_]\" }\r\n").unwrap();

    let options = PtyOptions {
        shell: Some(Shell::new(
            "powershell",
            vec![
                "-NoLogo".into(),
                "-NoProfile".into(),
                "-ExecutionPolicy".into(),
                "Bypass".into(),
                "-File".into(),
                display_directory(&script),
                "a b".into(),
                "quote\"here".into(),
                r"trailing\slash\".into(),
            ],
        )),
        ..PtyOptions::default()
    };
    let (pty, events) = spawn(&options);
    assert_eq!(
        wait_for_exit(&events),
        ExitStatus {
            code: 0,
            signal: None,
        }
    );
    let output = text(&pty);
    assert!(output.contains("[a b]"), "{output}");
    assert!(output.contains("[quote\"here]"), "{output}");
    assert!(output.contains(r"[trailing\slash\]"), "{output}");
}

#[cfg(windows)]
#[test]
fn missing_working_directory_falls_back_to_userprofile() {
    let home = tempfile::tempdir().unwrap();
    let home = display_directory(&home.path().canonicalize().unwrap());
    let mut options = cmd_line("cd");
    options.working_directory = Some(Path::new(r"C:\knot-no-such-dir-99999").to_path_buf());
    options.env = vec![("USERPROFILE".into(), home.clone())];

    let (pty, events) = spawn(&options);
    wait_for_exit(&events);
    let actual = text(&pty);
    assert!(
        actual.trim().eq_ignore_ascii_case(&home),
        "{actual:?} != {home:?}"
    );
}

#[cfg(windows)]
#[test]
fn dropping_while_output_floods_does_not_deadlock_teardown() {
    let (pty, _events) = spawn(&cmd_line(
        "for /l %i in (1,1,200000) do @echo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
    ));
    wait_for_line(&pty, |line| line.starts_with("xxxx"));
    let started = Instant::now();
    drop(pty);
    assert!(started.elapsed() < Duration::from_secs(2));
}
