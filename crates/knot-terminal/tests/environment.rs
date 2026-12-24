//! The environment a program inherits from the editor. A test binary of its
//! own, since it changes the process environment.

use std::{
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

use knot_terminal::{Pty, PtyEvent, PtyOptions, Shell, Terminal, TerminalSize};

#[test]
fn programs_do_not_inherit_the_editors_stripped_variables() {
    // SAFETY: this binary's only test, and no other thread reads the
    // environment yet.
    unsafe {
        std::env::set_var("EDITOR", "nvim");
        std::env::set_var("VISUAL", "nvim");
        std::env::set_var("XDG_ACTIVATION_TOKEN", "token");
        std::env::set_var("DESKTOP_STARTUP_ID", "startup");
        std::env::set_var("KNOT_INHERITED", "kept");
        std::env::set_var("KNOT_CASE_VAR", "old");
    }
    let size = TerminalSize {
        columns: 120,
        rows: 24,
        cell_width: 8,
        cell_height: 16,
    };
    let terminal = Arc::new(Mutex::new(Terminal::new(size, 100)));

    #[cfg(unix)]
    let shell = Shell::new(
        "/bin/sh",
        vec![
            "-c".into(),
            "echo \"[${EDITOR-unset},${VISUAL-unset},${XDG_ACTIVATION_TOKEN-unset},${DESKTOP_STARTUP_ID-unset},$KNOT_INHERITED,$OWN]\"".into(),
        ],
    );

    #[cfg(windows)]
    let shell = {
        let line = "set E=unset& (if defined EDITOR set E=!EDITOR!)& \
                    set V=unset& (if defined VISUAL set V=!VISUAL!)& \
                    set X=unset& (if defined XDG_ACTIVATION_TOKEN set X=!XDG_ACTIVATION_TOKEN!)& \
                    set D=unset& (if defined DESKTOP_STARTUP_ID set D=!DESKTOP_STARTUP_ID!)& \
                    echo [!E!,!V!,!X!,!D!,!KNOT_INHERITED!,!OWN!]& \
                    set knot_case_";
        Shell::new(
            "cmd.exe",
            vec![
                "/v:on".into(),
                "/d".into(),
                "/s".into(),
                "/c".into(),
                format!("\"{line}\""),
            ],
        )
        .with_verbatim_args(true)
    };

    let options = PtyOptions {
        shell: Some(shell),
        env: vec![
            ("OWN".into(), "set".into()),
            ("knot_Case_Var".into(), "new".into()),
        ],
        ..PtyOptions::default()
    };
    let (events, receiver) = mpsc::channel();
    let _pty = Pty::spawn(terminal.clone(), &options, move |event| {
        let _ = events.send(event);
    })
    .expect("spawning the program");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let event = receiver
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("the program exits");
        if matches!(event, PtyEvent::Exited(_)) {
            break;
        }
    }
    let text = terminal.lock().unwrap().text();
    assert!(
        text.contains("[unset,unset,unset,unset,kept,set]"),
        "{text}"
    );
    #[cfg(windows)]
    {
        let matches: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|line| line.to_ascii_lowercase().starts_with("knot_case_var="))
            .collect();
        assert_eq!(matches, ["knot_Case_Var=new"], "{text}");
    }
}
