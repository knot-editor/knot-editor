#![cfg(unix)]

use crate::test_support::{advance, settle, wait_until};

use std::{
    fs,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use gpui::{AppContext, Entity, TestAppContext};
use knot_model::program_status::State;
use knot_terminal::{Point, PtyOptions, Scroll, Shell, TerminalSize};

use crate::app::driver::window_view;
use crate::app::{
    keys::Keystroke,
    terminal::session::{CommandSpec, TerminalSession, TerminalSessionEvent, TerminalStatus, lock},
    terminal::view::TerminalView,
};

fn shell(script: &str) -> PtyOptions {
    PtyOptions {
        shell: Some(Shell::new(
            "/bin/sh",
            vec!["-c".to_owned(), script.to_owned()],
        )),
        ..PtyOptions::default()
    }
}

/// The screen and its scrollback as text.
fn output(session: &TerminalSession) -> String {
    session
        .with_terminal(|terminal| terminal.text())
        .unwrap_or_default()
}

#[track_caller]
fn wait_for(
    cx: &mut TestAppContext,
    session: &Entity<TerminalSession>,
    condition: impl Fn(&TerminalSession) -> bool,
) {
    wait_until(cx, |cx| {
        session.read_with(cx, |session, _| condition(session))
    });
}

/// Output goes quiet for long enough that the session checks its directory and
/// program. The check starts once the output reaches the session from the PTY's
/// thread, which can be after the terminal shows it.
#[track_caller]
fn fall_quiet(cx: &mut TestAppContext, session: &Entity<TerminalSession>) {
    wait_for(cx, session, TerminalSession::quiet_check_pending);
    // Output that arrives while the clock moves puts the check off, so this is
    // many times the delay.
    advance(cx, Duration::from_secs(5));
}

fn process_exists(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .output()
        .is_ok_and(|output| output.status.success())
}

fn wait_for_pid(path: &Path, cx: &mut TestAppContext) -> u32 {
    let mut pid = None;
    wait_until(cx, |_| {
        pid = fs::read_to_string(path)
            .ok()
            .and_then(|contents| contents.parse().ok());
        pid.is_some()
    });
    pid.unwrap()
}

#[gpui::test]
fn view_rebuild_preserves_process_and_grid(cx: &mut TestAppContext) {
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(
            // The loop keeps the child alive so its output is never racing a process exit.
            shell(
                "printf 'before-rebuild\\n'; while IFS= read -r line; do printf 'after:%s\\n' \"$line\"; done",
            ),
            cx,
        )
    });
    let view = cx.new(|cx| TerminalView::new(session.clone(), cx));
    wait_for(cx, &session, |session| {
        output(session).contains("before-rebuild")
    });
    let terminal_before = session.read_with(cx, |session, _| session.terminal().unwrap().clone());

    view.update(cx, |view, cx| view.detach(cx));
    drop(view);
    let _rebuilt = cx.new(|cx| TerminalView::new(session.clone(), cx));
    assert!(session.read_with(cx, |session, _| {
        matches!(session.status(), TerminalStatus::Running)
            && output(session).contains("before-rebuild")
            && std::sync::Arc::ptr_eq(&terminal_before, session.terminal().unwrap())
    }));
    session.update(cx, |session, _| session.send(b"hello\r".to_vec()));
    wait_for(cx, &session, |session| {
        output(session).contains("after:hello")
    });
    assert!(session.read_with(cx, |session, _| {
        matches!(session.status(), TerminalStatus::Running)
            && std::sync::Arc::ptr_eq(&terminal_before, session.terminal().unwrap())
    }));
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn dropping_view_does_not_close_session(cx: &mut TestAppContext) {
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(shell("printf 'still-running\\n'; IFS= read -r line"), cx)
    });
    let view = cx.new(|cx| TerminalView::new(session.clone(), cx));
    wait_for(cx, &session, |session| {
        output(session).contains("still-running")
    });
    let terminal_before = session.read_with(cx, |session, _| session.terminal().unwrap().clone());

    drop(view);
    cx.update(|_| {});
    assert!(session.read_with(cx, |session, _| {
        matches!(session.status(), TerminalStatus::Running)
            && std::sync::Arc::ptr_eq(&terminal_before, session.terminal().unwrap())
    }));
    let _view = cx.new(|cx| TerminalView::new(session.clone(), cx));
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn attachment_lease_allows_only_one_view(cx: &mut TestAppContext) {
    let session = cx.new(|cx| TerminalSession::new_with_options(shell("exec sleep 30"), cx));
    let first = session.update(cx, |session, _| session.attach()).unwrap();
    assert!(session.update(cx, |session, _| session.attach()).is_none());
    drop(first);
    assert!(session.update(cx, |session, _| session.attach()).is_some());
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn startup_failure_has_visible_status_and_can_be_closed(cx: &mut TestAppContext) {
    let options = PtyOptions {
        shell: Some(Shell::new("/does-not-exist/knot-test-shell", Vec::new())),
        ..PtyOptions::default()
    };
    let session = cx.new(|cx| TerminalSession::new_with_options(options, cx));
    assert!(session.read_with(cx, |session, _| {
        matches!(session.status(), TerminalStatus::Failed(_)) && session.terminal().is_none()
    }));
    session.update(cx, |session, cx| session.close(cx));
    assert!(session.read_with(cx, |session, _| {
        matches!(session.status(), TerminalStatus::Closed)
    }));
}

#[gpui::test]
fn natural_exit_retains_final_output_and_status(cx: &mut TestAppContext) {
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(shell("printf 'final-output\\n'; exit 17"), cx)
    });
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    assert!(session.read_with(cx, |session, _| output(session).contains("final-output")));
    assert!(session.read_with(cx, |session, _| session.terminal().is_some()));
}

#[gpui::test]
fn current_directory_follows_the_shell(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let nested = temp.path().join("nested");
    fs::create_dir(&nested).unwrap();
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(
            PtyOptions {
                working_directory: Some(temp.path().to_owned()),
                ..shell("printf 'started\\n'; while IFS= read -r dir; do cd \"$dir\" && printf 'moved\\n'; done")
            },
            cx,
        )
    });
    wait_for(cx, &session, |session| output(session).contains("started"));
    let canonical = |path: &Path| fs::canonicalize(path).unwrap();
    assert_eq!(
        session
            .read_with(cx, |session, _| session.current_directory())
            .map(|path| canonical(&path)),
        Some(canonical(temp.path()))
    );

    session.update(cx, |session, _| session.send(b"nested\r".to_vec()));
    wait_for(cx, &session, |session| output(session).contains("moved"));
    assert_eq!(
        session
            .read_with(cx, |session, _| session.current_directory())
            .map(|path| canonical(&path)),
        Some(canonical(&nested))
    );
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn a_new_directory_is_announced_once_output_is_quiet(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("nested")).unwrap();
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(
            PtyOptions {
                working_directory: Some(temp.path().to_owned()),
                ..shell(
                    "while IFS= read -r line; do cd \"$line\"; printf 'at:%s\\n' \"$line\"; done",
                )
            },
            cx,
        )
    });
    let changes = std::rc::Rc::new(std::cell::Cell::new(0));
    let _subscription = cx.update(|cx| {
        let changes = changes.clone();
        cx.subscribe(&session, move |_, event, _| {
            if matches!(event, TerminalSessionEvent::DirectoryChanged) {
                changes.set(changes.get() + 1);
            }
        })
    });

    session.update(cx, |session, _| session.send(b".\r".to_vec()));
    wait_for(cx, &session, |session| output(session).contains("at:."));
    fall_quiet(cx, &session);
    assert_eq!(changes.get(), 0, "output alone announces nothing");

    session.update(cx, |session, _| session.send(b"nested\r".to_vec()));
    wait_for(cx, &session, |session| {
        output(session).contains("at:nested")
    });
    fall_quiet(cx, &session);
    assert_eq!(changes.get(), 1);
    session.update(cx, |session, cx| session.close(cx));
}

/// A shell under a parent that stays, as `login` does on macOS.
#[gpui::test]
fn current_directory_follows_a_shell_under_a_parent(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let nested = temp.path().join("nested");
    fs::create_dir(&nested).unwrap();
    let inner = "cd nested && printf 'moved\\n' && IFS= read -r line";
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(
            PtyOptions {
                working_directory: Some(temp.path().to_owned()),
                // Job control runs the inner shell as the foreground group.
                ..shell(&format!("set -m; /bin/sh -c '{inner}'; :"))
            },
            cx,
        )
    });
    wait_for(cx, &session, |session| output(session).contains("moved"));
    assert_eq!(
        session
            .read_with(cx, |session, _| session.current_directory())
            .map(|path| fs::canonicalize(path).unwrap()),
        Some(fs::canonicalize(&nested).unwrap())
    );
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn current_directory_prefers_the_directory_the_shell_reports(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let reported = temp.path().join("with space");
    fs::create_dir(&reported).unwrap();
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(
            PtyOptions {
                working_directory: Some(temp.path().to_owned()),
                ..shell(
                    "printf 'started\\n'; n=0; while IFS= read -r uri; do \
                     n=$((n+1)); printf '\\033]7;%s\\033\\\\reported-%s\\n' \"$uri\" $n; done",
                )
            },
            cx,
        )
    });
    wait_for(cx, &session, |session| output(session).contains("started"));
    let canonical = |path: &Path| fs::canonicalize(path).unwrap();
    let current = |cx: &mut TestAppContext| {
        session.read_with(cx, |session, _| session.current_directory().unwrap())
    };
    // The output can show before the foreground drains the report's event, so
    // wait for the directory the report should leave in effect.
    let report = |uri: String, n: u32, expected: &Path, cx: &mut TestAppContext| {
        session.update(cx, |session, _| {
            session.send(format!("{uri}\r").into_bytes())
        });
        wait_for(cx, &session, |session| {
            output(session).contains(&format!("reported-{n}"))
                && session
                    .current_directory()
                    .is_some_and(|dir| canonical(&dir) == canonical(expected))
        });
    };

    // The shell never left the start directory, so only the report moves it.
    let uri = url::Url::from_directory_path(&reported)
        .unwrap()
        .to_string();
    assert!(uri.contains("%20"));
    report(uri.clone(), 1, &reported, cx);
    assert_eq!(canonical(&current(cx)), canonical(&reported));

    // A directory on another machine leaves the process query in charge.
    report(
        "file://elsewhere.example/tmp".to_owned(),
        2,
        temp.path(),
        cx,
    );
    assert_eq!(canonical(&current(cx)), canonical(temp.path()));

    // A restarted shell starts in the reported directory.
    report(uri, 3, &reported, cx);
    assert_eq!(canonical(&current(cx)), canonical(&reported));
    session.update(cx, |session, cx| session.restart(cx));
    // The restart carries the old screen, so the new shell is up once
    // "started" appears a second time; before that its process may not have
    // entered the start directory yet.
    wait_for(cx, &session, |session| {
        output(session).matches("started").count() >= 2
    });
    assert_eq!(canonical(&current(cx)), canonical(&reported));
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn stopped_and_failed_sessions_report_their_start_directory(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let nested = temp.path().join("nested");
    fs::create_dir(&nested).unwrap();
    let exited = cx.new(|cx| {
        TerminalSession::new_with_options(
            PtyOptions {
                working_directory: Some(temp.path().to_owned()),
                ..shell("cd nested; exit 0")
            },
            cx,
        )
    });
    wait_for(cx, &exited, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    assert_eq!(
        exited
            .read_with(cx, |session, _| session.current_directory())
            .map(|path| fs::canonicalize(path).unwrap()),
        Some(fs::canonicalize(temp.path()).unwrap())
    );

    let failed = cx.new(|cx| {
        TerminalSession::new_with_options(
            PtyOptions {
                shell: Some(Shell::new("/does-not-exist/knot-test-shell", Vec::new())),
                working_directory: Some(temp.path().to_owned()),
                ..PtyOptions::default()
            },
            cx,
        )
    });
    assert_eq!(
        failed.read_with(cx, |session, _| session.current_directory()),
        Some(temp.path().to_owned())
    );
}

#[gpui::test]
fn resize_updates_grid_and_child_pty(cx: &mut TestAppContext) {
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(
            shell("IFS= read -r line; stty size; printf 'resize-done\\n'"),
            cx,
        )
    });
    let size = TerminalSize {
        columns: 93,
        rows: 19,
        cell_width: 8,
        cell_height: 16,
    };
    session.update(cx, |session, _| session.resize(size));
    session.update(cx, |session, _| session.send(b"go\r".to_vec()));
    wait_for(cx, &session, |session| {
        output(session).contains("resize-done")
    });
    session.read_with(cx, |session, _| {
        let size = session.with_terminal(|terminal| terminal.size()).unwrap();
        assert_eq!((size.columns, size.rows), (93, 19));
    });
    assert!(session.read_with(cx, |session, _| output(session).contains("19 93")));
}

#[gpui::test]
fn repeated_close_reaps_child_without_blocking_foreground(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let pid_file = directory.path().join("child.pid");
    let mut options = shell("printf '%s' \"$$\" > \"$KNOT_TEST_PID_FILE\"; exec sleep 30");
    options.env.push((
        "KNOT_TEST_PID_FILE".to_owned(),
        pid_file.to_string_lossy().into_owned(),
    ));
    let session = cx.new(|cx| TerminalSession::new_with_options(options, cx));
    let pid = wait_for_pid(&pid_file, cx);
    assert!(process_exists(pid));

    let started = Instant::now();
    session.update(cx, |session, cx| {
        session.close(cx);
        session.close(cx);
    });
    assert!(started.elapsed() < Duration::from_millis(200));
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Closed)
    });
    wait_until(cx, |_| !process_exists(pid));
}

#[gpui::test]
fn an_ended_shell_ends_its_output_with_a_status_line(cx: &mut TestAppContext) {
    let session = cx.new(|cx| TerminalSession::new_with_options(shell("exit 2"), cx));
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    session.read_with(cx, |session, _| {
        assert!(output(session).contains("exited with code 2"));
    });
}

#[gpui::test]
fn an_ended_shell_keeps_its_directory_and_restarts_there(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let nested = temp.path().join("nested");
    fs::create_dir(&nested).unwrap();
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(
            PtyOptions {
                working_directory: Some(temp.path().to_owned()),
                ..shell(
                    "while IFS= read -r line; do cd \"$line\"; printf 'at:%s\\n' \"$line\"; done",
                )
            },
            cx,
        )
    });
    session.update(cx, |session, _| session.send(b"nested\r".to_vec()));
    wait_for(cx, &session, |session| {
        output(session).contains("at:nested")
    });
    fall_quiet(cx, &session);
    // End of input ends the loop and the shell.
    session.update(cx, |session, _| session.send(vec![4]));
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    let canonical = |path: &Path| fs::canonicalize(path).unwrap();
    assert_eq!(
        session
            .read_with(cx, |session, _| session.current_directory())
            .map(|path| canonical(&path)),
        Some(canonical(&nested))
    );

    session.update(cx, |session, cx| session.restart(cx));
    assert_eq!(
        session.read_with(cx, |session, _| session.working_directory().map(canonical)),
        Some(canonical(&nested))
    );
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn restart_ignores_prior_process_exit(cx: &mut TestAppContext) {
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(shell("printf 'started\\n'; exec sleep 30"), cx)
    });
    wait_for(cx, &session, |session| output(session).contains("started"));
    let first_terminal = session.read_with(cx, |session, _| session.terminal().unwrap().clone());
    session.update(cx, |session, cx| session.restart(cx));
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Running)
            && output(session).contains("started")
            && !std::sync::Arc::ptr_eq(&first_terminal, session.terminal().unwrap())
    });
    // A negative check: the killed first process reports its exit from its own
    // thread, and that must not change the new session's status.
    thread::sleep(Duration::from_millis(100));
    settle(cx);
    assert!(session.read_with(cx, |session, _| {
        matches!(session.status(), TerminalStatus::Running)
    }));
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn restart_carries_prior_output_into_the_new_session(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let counter = temp.path().join("run");
    fs::write(&counter, "1").unwrap();
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(
            shell(&format!(
                "printf 'run-%s-done\\n' \"$(cat '{}')\"; exit 0",
                counter.display()
            )),
            cx,
        )
    });
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
            && output(session).contains("run-1-done")
    });
    fs::write(&counter, "2").unwrap();
    session.update(cx, |session, cx| session.restart(cx));
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
            && output(session).contains("run-2-done")
    });
    session.read_with(cx, |session, _| {
        let text = output(session);
        let first = text
            .find("run-1-done")
            .expect("prior output survives restart");
        let divider = text
            .find("--- terminal restarted ---")
            .expect("restart divider separates the sessions");
        let second = text.find("run-2-done").expect("new output follows restart");
        assert!(
            first < divider && divider < second,
            "divider sits between carried and new output"
        );
    });
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn sustained_output_keeps_foreground_updates_responsive(cx: &mut TestAppContext) {
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(
            shell(
                "IFS= read -r line; i=0; while [ \"$i\" -lt 4000 ]; do printf 'stream-%05d\\n' \"$i\"; i=$((i + 1)); if [ $((i % 500)) -eq 0 ]; then sleep 0.001; fi; done; printf 'stream-complete\\n'",
            ),
            cx,
        )
    });
    session.update(cx, |session, _| session.send(b"go\r".to_vec()));
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Running) && output(session).contains("stream-")
    });

    let started = Instant::now();
    for _ in 0..200 {
        session.update(cx, |session, _| {
            let _ = session.status();
        });
    }
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "foreground updates stalled during PTY output"
    );
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
            && output(session).contains("stream-complete")
    });
}

#[gpui::test]
fn paste_command_delivers_plain_and_bracketed_clipboard_bytes(cx: &mut TestAppContext) {
    use crate::app::commands::dispatch::CommandClaim;
    use knot_protocol::CommandOutcome;
    for bracketed in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let destination = temp.path().join("input.hex");
        let clipboard = "café\r\nnext\x1b";
        let expected = if bracketed {
            "\x1b[200~café\r\nnext\x1b[201~"
        } else {
            "café\rnext\x1b"
        };
        let enable = if bracketed {
            "printf '\\033[?2004h';"
        } else {
            ""
        };
        let script = format!(
            "stty raw -echo; {enable} printf ready; dd bs=1 count={} 2>/dev/null | od -An -tx1 > '{}'",
            expected.len(),
            destination.display()
        );
        let session = cx.new(|cx| TerminalSession::new_with_options(shell(&script), cx));
        let view = cx.new(|cx| TerminalView::new(session.clone(), cx));
        wait_for(cx, &session, |session| output(session).contains("ready"));
        session.read_with(cx, |session, _| {
            let mut terminal = lock(session.terminal().unwrap());
            terminal.write("history\r\n".repeat(50).as_bytes());
            terminal.scroll_viewport(Scroll::Top);
            assert!(terminal.scrollbar().rows_below() > 0);
        });
        cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(clipboard.into())));
        let claim = view.update(cx, |view, cx| {
            view.execute_terminal_command(super::view::TerminalCommand::Paste, cx)
        });
        assert!(matches!(
            claim,
            CommandClaim::Finished(CommandOutcome::Completed)
        ));
        assert_eq!(
            session.read_with(cx, |session, _| session
                .with_terminal(|terminal| terminal.scrollbar().rows_below())
                .unwrap()),
            0
        );
        wait_for(cx, &session, |session| {
            matches!(session.status(), TerminalStatus::Exited(_))
        });
        let bytes: Vec<u8> = fs::read_to_string(destination)
            .unwrap()
            .split_whitespace()
            .map(|hex| u8::from_str_radix(hex, 16).unwrap())
            .collect();
        assert_eq!(bytes, expected.as_bytes());
        view.update(cx, |view, cx| view.detach(cx));
        session.update(cx, |session, cx| session.close(cx));
    }
}

/// Drag `paths` in from another application and drop them on the window.
fn drop_files(cx: &mut gpui::VisualTestContext, paths: &[&str]) {
    let position = gpui::point(gpui::px(50.), gpui::px(50.));
    cx.simulate_event(gpui::FileDropEvent::Entered {
        position,
        paths: gpui::ExternalPaths(paths.iter().map(Into::into).collect()),
    });
    cx.simulate_event(gpui::FileDropEvent::Submit { position });
}

#[cfg(unix)]
#[gpui::test]
fn dropped_files_paste_their_quoted_paths(cx: &mut TestAppContext) {
    for bracketed in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let destination = temp.path().join("input.hex");
        let expected = if bracketed {
            "\x1b[200~'/tmp/a b' /tmp/c \x1b[201~"
        } else {
            "'/tmp/a b' /tmp/c "
        };
        let enable = if bracketed {
            "printf '\\033[?2004h';"
        } else {
            ""
        };
        let script = format!(
            "stty raw -echo; {enable} printf ready; dd bs=1 count={} 2>/dev/null | od -An -tx1 > '{}'",
            expected.len(),
            destination.display()
        );
        let session = cx.new(|cx| TerminalSession::new_with_options(shell(&script), cx));
        wait_for(cx, &session, |session| output(session).contains("ready"));
        let (view, mut visual) = window_view(|_, cx| TerminalView::new(session.clone(), cx), cx);
        drop_files(&mut visual, &["/tmp/a b", "/tmp/c"]);
        visual.update(|window, cx| {
            assert!(gpui::Focusable::focus_handle(view.read(cx), cx).is_focused(window));
        });
        wait_for(cx, &session, |session| {
            matches!(session.status(), TerminalStatus::Exited(_))
        });
        let bytes: Vec<u8> = fs::read_to_string(destination)
            .unwrap()
            .split_whitespace()
            .map(|hex| u8::from_str_radix(hex, 16).unwrap())
            .collect();
        assert_eq!(bytes, expected.as_bytes());
        session.update(cx, |session, cx| session.close(cx));
    }
}

#[gpui::test]
fn stopped_terminal_takes_no_dropped_files(cx: &mut TestAppContext) {
    let session = cx.new(|cx| TerminalSession::new_with_options(shell("printf done"), cx));
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    let (view, mut visual) = window_view(|_, cx| TerminalView::new(session.clone(), cx), cx);
    drop_files(&mut visual, &["/tmp/c"]);
    visual.update(|window, cx| {
        assert!(!gpui::Focusable::focus_handle(view.read(cx), cx).is_focused(window));
    });
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn emulator_queries_deliver_ordered_replies_to_the_child_pty(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let destination = temp.path().join("replies.hex");
    let expected =
        b"\x1b[0n\x1b[1;1R\x1b[?62;22c\x1b[8;24;80t\x1b[4;432;720t\x1b]11;rgb:2b2b/2d2d/3030\x1b\\";
    let script = format!(
        "stty raw -echo; printf ready; dd bs=1 count=1 >/dev/null 2>&1; printf '\\033[H\\033[5n\\033[6n\\033[c\\033[18t\\033[14t\\033]11;?\\033\\\\'; dd bs=1 count={} 2>/dev/null | od -An -tx1 > '{}'",
        expected.len(),
        destination.display()
    );
    let session = cx.new(|cx| TerminalSession::new_with_options(shell(&script), cx));
    wait_for(cx, &session, |session| output(session).contains("ready"));
    session.update(cx, |session, _| {
        session.resize(TerminalSize {
            columns: 80,
            rows: 24,
            cell_width: 9,
            cell_height: 18,
        });
        session.send(b"!".to_vec());
    });
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    let bytes: Vec<u8> = fs::read_to_string(destination)
        .unwrap()
        .split_whitespace()
        .map(|hex| u8::from_str_radix(hex, 16).unwrap())
        .collect();
    assert_eq!(bytes, expected);
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn focus_reports_follow_gpui_focus_activation_and_detachment(cx: &mut TestAppContext) {
    use gpui::Focusable;
    let temp = tempfile::tempdir().unwrap();
    let destination = temp.path().join("focus.hex");
    let expected = b"\x1b[I\x1b[O\x1b[I\x1b[O\x1b[I\x1b[O";
    let script = format!(
        "stty raw -echo; printf '\\033[?1004hready'; dd bs=1 count={} 2>/dev/null | od -An -tx1 > '{}'",
        expected.len(),
        destination.display()
    );
    let session = cx.new(|cx| TerminalSession::new_with_options(shell(&script), cx));
    wait_for(cx, &session, |session| output(session).contains("ready"));
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.update(|window, cx| {
        window.activate_window();
        view.read(cx).focus_handle(cx).focus(window, cx);
    });
    settle(cx);
    // Repaint and repeated focus do not describe a new focus transition.
    cx.refresh().unwrap();
    cx.update(|window, cx| {
        let focus = view.read(cx).focus_handle(cx).clone();
        focus.focus(window, cx);
    });
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    settle(cx);
    cx.update(|window, cx| window.blur(cx));
    settle(cx);
    cx.update(|window, cx| {
        let focus = view.read(cx).focus_handle(cx).clone();
        focus.focus(window, cx);
    });
    settle(cx);
    cx.update(|_, cx| view.update(cx, |view, cx| view.detach(cx)));
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    let bytes: Vec<u8> = fs::read_to_string(destination)
        .unwrap()
        .split_whitespace()
        .map(|hex| u8::from_str_radix(hex, 16).unwrap())
        .collect();
    assert_eq!(bytes, expected);
    cx.update(|_, cx| session.update(cx, |session, cx| session.close(cx)));
}

#[gpui::test]
fn focus_handoff_reports_each_owner_once_and_detached_keys_are_ignored(cx: &mut TestAppContext) {
    use gpui::Focusable;
    let temp = tempfile::tempdir().unwrap();
    let destination = temp.path().join("handoff.hex");
    let expected = b"\x1b[I\x1b[O\x1b[I\x1b[OX";
    let script = format!(
        "stty raw -echo; printf '\\033[?1004hready'; dd bs=1 count={} 2>/dev/null | od -An -tx1 > '{}'",
        expected.len(),
        destination.display()
    );
    let session = cx.new(|cx| TerminalSession::new_with_options(shell(&script), cx));
    wait_for(cx, &session, |session| output(session).contains("ready"));
    let (source, mut cx) = window_view(|_, cx| TerminalView::new(session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let source_window = cx.update(|window, cx| {
        window.activate_window();
        source.read(cx).focus_handle(cx).focus(window, cx);
        window.window_handle()
    });
    settle(cx);
    cx.update(|_, cx| source.update(cx, |view, cx| view.detach(cx)));
    let (target, mut cx) = window_view(|_, cx| TerminalView::new(session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.update(|window, cx| {
        window.activate_window();
        target.read(cx).focus_handle(cx).focus(window, cx);
    });
    settle(cx);
    cx.cx.simulate_keystrokes(source_window, "ctrl-z");
    cx.update(|_, cx| target.update(cx, |view, cx| view.detach(cx)));
    cx.update(|_, cx| session.read(cx).send(b"X".to_vec()));
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    let bytes: Vec<u8> = fs::read_to_string(destination)
        .unwrap()
        .split_whitespace()
        .map(|hex| u8::from_str_radix(hex, 16).unwrap())
        .collect();
    assert_eq!(bytes, expected);
    cx.update(|_, cx| session.update(cx, |session, cx| session.close(cx)));
}

#[gpui::test]
fn old_parser_and_input_generation_cannot_write_to_restarted_pty(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let destination = temp.path().join("restart.hex");
    let script = format!(
        "stty raw -echo; printf ready; dd bs=1 count=1 2>/dev/null | od -An -tx1 > '{}'",
        destination.display()
    );
    let session = cx.new(|cx| TerminalSession::new_with_options(shell(&script), cx));
    wait_for(cx, &session, |session| output(session).contains("ready"));
    let attachment = session.update(cx, |session, _| session.attach().unwrap());
    let generation = session.read_with(cx, |session, _| session.generation());
    let old_terminal = session.read_with(cx, |session, _| session.terminal().unwrap().clone());
    session.update(cx, |session, cx| session.restart(cx));
    wait_for(cx, &session, |session| output(session).contains("ready"));
    lock(&old_terminal).write(b"\x1b[5n\x1b[14t\x1b]11;?\x1b\\");
    session.update(cx, |session, _| {
        session.send_input(&attachment, generation, b"stale".to_vec());
        session.send_input(&attachment, session.generation(), b"X".to_vec());
    });
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    assert_eq!(fs::read_to_string(destination).unwrap().trim(), "58");
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn keys_reach_the_program_in_its_keyboard_modes_without_a_window(cx: &mut TestAppContext) {
    let temp = tempfile::tempdir().unwrap();
    let destination = temp.path().join("keyboard.hex");
    let expected = "\x1bOA\x1b[1;2D\x1b[15~\x1bb\0éx".as_bytes();
    let script = format!(
        "stty raw -echo; printf '\\033[?1hready'; dd bs=1 count={} 2>/dev/null | od -An -tx1 > '{}'",
        expected.len(),
        destination.display()
    );
    let session = cx.new(|cx| TerminalSession::new_with_options(shell(&script), cx));
    wait_for(cx, &session, |session| output(session).contains("ready"));
    let view = cx.new(|cx| TerminalView::new(session.clone(), cx));
    view.update(cx, |view, cx| {
        for key in ["up", "shift-left", "f5", "alt-b", "ctrl-space"] {
            assert!(view.key_down(&Keystroke::parse(key).unwrap(), cx), "{key}");
        }
        let accented = Keystroke {
            key: "é".into(),
            key_char: Some("é".into()),
            ..Default::default()
        };
        assert!(view.key_down(&accented, cx));
        // A key with no encoding is left to the caller.
        assert!(!view.key_down(&Keystroke::parse("cmd-k").unwrap(), cx));
        view.insert_text("x", cx);
    });
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    let bytes: Vec<u8> = fs::read_to_string(destination)
        .unwrap()
        .split_whitespace()
        .map(|hex| u8::from_str_radix(hex, 16).unwrap())
        .collect();
    assert_eq!(bytes, expected);
    cx.update(|cx| session.update(cx, |session, cx| session.close(cx)));
}

#[gpui::test]
fn stopped_terminal_keeps_copy_and_declines_paste_and_detached_commands(cx: &mut TestAppContext) {
    use crate::app::commands::dispatch::CommandClaim;
    use knot_protocol::CommandOutcome;
    let session = cx.new(|cx| TerminalSession::new_with_options(shell("printf 'copy me'"), cx));
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    let view = cx.new(|cx| TerminalView::new(session.clone(), cx));
    session.read_with(cx, |session, _| {
        lock(session.terminal().unwrap())
            .select(Point { column: 0, row: 0 }, Point { column: 6, row: 0 });
    });
    assert!(matches!(
        view.update(cx, |view, cx| view
            .execute_terminal_command(super::view::TerminalCommand::Copy, cx)),
        CommandClaim::Finished(CommandOutcome::Completed)
    ));
    cx.update(|cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("copy me")
        )
    });
    assert!(matches!(
        view.update(cx, |view, cx| view
            .execute_terminal_command(super::view::TerminalCommand::Paste, cx)),
        CommandClaim::Declined
    ));
    view.update(cx, |view, cx| view.detach(cx));
    assert!(matches!(
        view.update(cx, |view, cx| view
            .execute_terminal_command(super::view::TerminalCommand::Copy, cx)),
        CommandClaim::Declined
    ));
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn vim_fixture_enters_alternate_screen_edits_and_exits(cx: &mut TestAppContext) {
    Command::new("vim")
        .arg("--version")
        .output()
        .expect("this test needs vim on PATH");
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("fixture.txt");
    fs::write(&file, "before-vim\n").unwrap();
    let script = format!(
        "TERM=xterm-256color vim -Nu NONE -n -i NONE '{}'",
        file.display()
    );
    let session = cx.new(|cx| TerminalSession::new_with_options(shell(&script), cx));
    wait_for(cx, &session, |session| {
        output(session).contains("before-vim")
    });
    assert!(session.read_with(cx, |session, _| {
        session
            .with_terminal(|terminal| terminal.alternate_screen())
            .unwrap()
    }));
    session.update(cx, |session, _| {
        session.send(b"gg0iinserted-\x1b:wq\r".to_vec())
    });
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    assert_eq!(fs::read_to_string(file).unwrap(), "inserted-before-vim\n");
    assert!(!session.read_with(cx, |session, _| {
        session
            .with_terminal(|terminal| terminal.alternate_screen())
            .unwrap()
    }));
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn less_fixture_pages_to_end_and_restores_the_primary_screen(cx: &mut TestAppContext) {
    Command::new("less")
        .arg("--version")
        .output()
        .expect("this test needs less on PATH");
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("fixture.txt");
    fs::write(
        &file,
        (1..=100)
            .map(|line| format!("fixture-line-{line:03}\n"))
            .collect::<String>(),
    )
    .unwrap();
    let script = format!("TERM=xterm-256color LESS= less '{}'", file.display());
    let session = cx.new(|cx| TerminalSession::new_with_options(shell(&script), cx));
    wait_for(cx, &session, |session| {
        output(session).contains("fixture-line-001")
    });
    assert!(session.read_with(cx, |session, _| {
        session
            .with_terminal(|terminal| terminal.alternate_screen())
            .unwrap()
    }));
    session.update(cx, |session, _| session.send(b" G".to_vec()));
    wait_for(cx, &session, |session| {
        output(session).contains("fixture-line-100")
    });
    session.update(cx, |session, _| session.send(b"q".to_vec()));
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    assert!(!session.read_with(cx, |session, _| {
        session
            .with_terminal(|terminal| terminal.alternate_screen())
            .unwrap()
    }));
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn mouse_reporting_default_off_starts_quiet_but_toggle_still_flips(cx: &mut TestAppContext) {
    use crate::app::settings::{
        ApplicationSettings, SettingsScope, TERMINAL_MOUSE_REPORTING_ENABLED,
    };

    cx.update(|cx| {
        cx.set_global(ApplicationSettings::default());
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(
                TERMINAL_MOUSE_REPORTING_ENABLED.key(),
                false.into(),
                SettingsScope::default(),
            )
            .unwrap();
    });
    let session = cx.new(|cx| TerminalSession::new_with_options(shell("sleep 30"), cx));
    assert!(!session.read_with(cx, |session, _| session.mouse_reporting_enabled()));
    session.update(cx, |session, cx| session.toggle_mouse_reporting(cx));
    assert!(session.read_with(cx, |session, _| session.mouse_reporting_enabled()));
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn cursor_style_setting_shapes_new_sessions_but_the_program_still_wins(cx: &mut TestAppContext) {
    use crate::app::settings::{
        ApplicationSettings, SettingsScope, TERMINAL_CURSOR_STYLE, terminal_cursor_style,
    };
    use knot_terminal::{CursorStyle, RenderState};

    cx.update(|cx| {
        cx.set_global(ApplicationSettings::default());
        assert_eq!(terminal_cursor_style(cx), CursorStyle::Block);
        // Unknown text falls back to the block default.
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(
                TERMINAL_CURSOR_STYLE.key(),
                "sideways".into(),
                SettingsScope::default(),
            )
            .unwrap();
        assert_eq!(terminal_cursor_style(cx), CursorStyle::Block);
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(
                TERMINAL_CURSOR_STYLE.key(),
                "bar".into(),
                SettingsScope::default(),
            )
            .unwrap();
        assert_eq!(terminal_cursor_style(cx), CursorStyle::Bar);
    });
    let session = cx.new(|cx| TerminalSession::new_with_options(shell("sleep 30"), cx));
    let cursor_style = |session: &Entity<TerminalSession>, cx: &TestAppContext| {
        session.read_with(cx, |session, _| {
            let terminal = session
                .terminal()
                .expect("a running session has a terminal")
                .clone();
            let mut state = RenderState::new();
            state.update(&terminal);
            state.cursor().style
        })
    };
    assert_eq!(cursor_style(&session, cx), CursorStyle::Bar);
    session.update(cx, |session, _| {
        session
            .with_terminal(|terminal| terminal.write(b"\x1b[4 q"))
            .expect("a running session has a terminal");
    });
    assert_eq!(cursor_style(&session, cx), CursorStyle::Underline);
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn program_titles_label_the_session_until_cleared_or_renamed(cx: &mut TestAppContext) {
    let session = cx.new(|cx| TerminalSession::new_with_options(shell("exec sleep 30"), cx));
    let default = session.read_with(cx, |session, _| session.label().to_owned());
    let set_title = |cx: &mut TestAppContext, bytes: &[u8]| {
        session.read_with(cx, |session, _| session.with_terminal(|t| t.write(bytes)));
    };

    set_title(cx, b"\x1b]2;user@host: ~/src\x07");
    wait_for(cx, &session, |session| {
        session.label() == "user@host: ~/src"
    });
    session.read_with(cx, |session, _| assert_eq!(session.name(), default));

    set_title(cx, b"\x1b]2;\x07");
    wait_for(cx, &session, |session| session.label() == default);

    set_title(cx, b"\x1b]0;again\x07");
    wait_for(cx, &session, |session| session.label() == "again");
    session.update(cx, |session, _| session.rename("build".into()));
    set_title(cx, b"\x1b]2;later\x07");
    settle(cx);
    session.read_with(cx, |session, _| {
        assert_eq!(session.label(), "build");
        assert_eq!(session.explicit_name(), Some("build"));
    });
    session.update(cx, |session, cx| session.close(cx));
}

fn command_session(
    program: &str,
    args: &[&str],
    environment: Vec<(String, String)>,
    name: Option<&str>,
    cx: &mut TestAppContext,
) -> Entity<TerminalSession> {
    let spec = CommandSpec {
        program: program.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        environment,
        name: name.map(str::to_owned),
        key: None,
        append: false,
        windows_verbatim_args: false,
    };
    cx.new(|cx| TerminalSession::new_command(None, spec, cx))
}

#[gpui::test]
fn a_command_session_runs_in_the_given_environment(cx: &mut TestAppContext) {
    let environment = vec![
        ("PATH".to_owned(), "/bin:/usr/bin".to_owned()),
        ("GREETING".to_owned(), "hello".to_owned()),
    ];
    let session = command_session(
        "sh",
        &["-c", "echo $GREETING-${HOME:-nohome}; exit 3"],
        environment,
        None,
        cx,
    );
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Exited(_))
    });
    session.read_with(cx, |session, _| {
        // The program is found on the given `PATH`, and the editor's own
        // environment does not leak in.
        assert!(output(session).contains("hello-nohome"));
        assert!(output(session).contains("exited with code 3"));
        assert!(session.runs_command());
    });
}

#[gpui::test]
fn restarting_a_command_runs_it_again_as_opened(cx: &mut TestAppContext) {
    for append in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().canonicalize().unwrap();
        let spec = CommandSpec {
            program: "/bin/sh".to_owned(),
            // The directory change must not carry into the next run.
            args: [
                "-c",
                "echo x >> runs; echo $GREETING-$(wc -l < runs); cd /; exit 3",
            ]
            .map(str::to_owned)
            .to_vec(),
            environment: vec![
                ("PATH".to_owned(), "/bin:/usr/bin".to_owned()),
                ("GREETING".to_owned(), "hello".to_owned()),
            ],
            name: Some("job".to_owned()),
            key: None,
            append,
            windows_verbatim_args: false,
        };
        let session = cx.new(|cx| TerminalSession::new_command(Some(directory.clone()), spec, cx));
        let ended =
            |session: &TerminalSession| matches!(session.status(), TerminalStatus::Exited(_));
        wait_for(cx, &session, ended);
        session.update(cx, |session, cx| {
            session.restart(cx);
            assert_eq!(session.status(), TerminalStatus::Running);
            assert_eq!(session.succeeded(), None);
        });
        wait_for(cx, &session, ended);
        session.read_with(cx, |session, _| {
            let text = output(session).replace(' ', "");
            assert!(text.contains("hello-2"), "{text:?}");
            assert_eq!(text.contains("hello-1"), append, "{text:?}");
            assert_eq!(session.working_directory(), Some(directory.as_path()));
            assert_eq!(session.succeeded(), Some(false));
        });
    }
}

#[gpui::test]
fn a_missing_command_shows_as_failed(cx: &mut TestAppContext) {
    let environment = vec![("PATH".to_owned(), "/bin:/usr/bin".to_owned())];
    let session = command_session("no-such-program-anywhere", &[], environment, None, cx);
    wait_for(cx, &session, |session| {
        matches!(session.status(), TerminalStatus::Failed(_))
    });
    session.read_with(cx, |session, _| {
        assert!(
            output(session).contains("no-such-program-anywhere"),
            "{:?}",
            output(session)
        );
    });
}

#[gpui::test]
fn a_command_session_is_labelled_by_its_program_or_explicit_name(cx: &mut TestAppContext) {
    let environment = vec![("PATH".to_owned(), "/bin:/usr/bin".to_owned())];
    let set_title = |cx: &mut TestAppContext, session: &Entity<TerminalSession>| {
        session.read_with(cx, |session, _| {
            session.with_terminal(|t| t.write(b"\x1b]2;from-program\x07"))
        });
    };

    let plain = command_session("/bin/sleep", &["30"], environment.clone(), None, cx);
    plain.read_with(cx, |session, _| assert_eq!(session.label(), "sleep"));
    set_title(cx, &plain);
    wait_for(cx, &plain, |session| session.label() == "from-program");

    let named = command_session("/bin/sleep", &["30"], environment, Some("Build"), cx);
    set_title(cx, &named);
    settle(cx);
    named.read_with(cx, |session, _| assert_eq!(session.label(), "Build"));
    for session in [plain, named] {
        session.update(cx, |session, cx| session.close(cx));
    }
}

/// The state the session's program shows, with its percentage.
fn reported(session: &TerminalSession) -> Option<(State, Option<u8>)> {
    session
        .program_status()
        .summary()
        .map(|record| (record.state, record.percent))
}

#[gpui::test]
fn a_prompt_or_the_end_of_the_process_leaves_only_results(cx: &mut TestAppContext) {
    let script = r"
        printf '\033]7501;id=a:state=done\007\033]7501;id=b:state=working:progress=42\007'
        IFS= read -r line
        printf '\033]133;A\007'
        IFS= read -r line
        printf '\033]7501;id=b:state=blocked\007'
        IFS= read -r line";
    let session = cx.new(|cx| TerminalSession::new_with_options(shell(script), cx));
    let next = |cx: &mut TestAppContext| {
        session.update(cx, |session, _| session.send(b"\r".to_vec()));
    };
    let working = Some((State::Working, Some(42)));
    wait_for(cx, &session, |session| reported(session) == working);
    next(cx);
    wait_for(cx, &session, |session| {
        reported(session) == Some((State::Done, None))
    });
    next(cx);
    wait_for(cx, &session, |session| {
        reported(session) == Some((State::Blocked, None))
    });
    next(cx);
    wait_for(cx, &session, |session| {
        reported(session) == Some((State::Done, None))
    });

    // A restart forgets results too.
    session.update(cx, |session, cx| {
        session.restart(cx);
        assert_eq!(reported(session), None);
        session.close(cx);
    });
}

#[gpui::test]
fn progress_shows_until_the_program_removes_it(cx: &mut TestAppContext) {
    let script = r"
        printf '\033]9;4;4;30\007'
        IFS= read -r line
        printf '\033]9;4;0\007'
        IFS= read -r line";
    let session = cx.new(|cx| TerminalSession::new_with_options(shell(script), cx));
    wait_for(cx, &session, |session| {
        reported(session) == Some((State::Paused, Some(30)))
    });
    session.update(cx, |session, _| session.send(b"\r".to_vec()));
    wait_for(cx, &session, |session| reported(session).is_none());
    session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn a_killed_program_stops_working_once_its_shell_is_quiet(cx: &mut TestAppContext) {
    let program = r"printf '\''\033]7501;state=working\007'\''; read -r line; kill -9 $$";
    let program = program.replace(r"'\''", "\"");
    // Job control runs the program as the foreground group.
    let script = format!("set -m; /bin/sh -c '{program}'; echo back; read -r line");
    let session = cx.new(|cx| TerminalSession::new_with_options(shell(&script), cx));
    let working = Some((State::Working, None));
    wait_for(cx, &session, |session| reported(session) == working);
    fall_quiet(cx, &session);
    session.read_with(cx, |session, _| {
        assert_eq!(reported(session), working, "a quiet program still works");
    });

    session.update(cx, |session, _| session.send(b"\r".to_vec()));
    wait_for(cx, &session, |session| output(session).contains("back"));
    fall_quiet(cx, &session);
    session.read_with(cx, |session, _| assert_eq!(reported(session), None));
    session.update(cx, |session, cx| session.close(cx));
}
