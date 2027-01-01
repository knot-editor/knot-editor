use super::{TerminalSession, TerminalStatus, TerminalView};
use crate::app::driver::{install_test_shell, window_view};
use crate::app::terminal::session::lock;
use crate::test_support::{settle, wait_until};
use gpui::{
    App, AppContext, Entity, Modifiers, MouseButton, MouseDownEvent, Pixels, Point, ScrollDelta,
    ScrollEvent, TestAppContext, point, px,
};
use knot_terminal::{PtyOptions, Scroll, Shell};
use std::fs;

struct Fixture {
    _directory: tempfile::TempDir,
    capture: std::path::PathBuf,
    session: Entity<TerminalSession>,
}

#[track_caller]
fn wait(cx: &mut TestAppContext, condition: impl Fn(&App) -> bool) {
    wait_until(cx, |cx| cx.read(&condition));
}

fn sh(script: String) -> PtyOptions {
    PtyOptions {
        shell: Some(Shell::new("/bin/sh", vec!["-c".into(), script])),
        ..PtyOptions::default()
    }
}

fn new_session(options: PtyOptions, cx: &mut TestAppContext) -> Entity<TerminalSession> {
    cx.update(install_test_shell);
    cx.new(|cx| TerminalSession::new_with_options(options, cx))
}

/// The screen and its scrollback as text.
fn text(session: &Entity<TerminalSession>, cx: &App) -> String {
    session
        .read(cx)
        .with_terminal(|terminal| terminal.text())
        .unwrap_or_default()
}

fn fixture(cx: &mut TestAppContext, modes: &str, byte_count: usize) -> Fixture {
    let directory = tempfile::tempdir().unwrap();
    let capture = directory.path().join("mouse.hex");
    let script = format!(
        "stty raw -echo; printf '{modes}ready'; dd bs=1 count={} 2>/dev/null | od -An -v -tx1 > '{}'",
        byte_count + 1,
        capture.display()
    );
    let session = new_session(sh(script), cx);
    wait(cx, |cx| text(&session, cx).contains("ready"));
    Fixture {
        _directory: directory,
        capture,
        session,
    }
}

fn cell(view: &Entity<TerminalView>, cx: &App, column: usize, row: usize) -> Point<Pixels> {
    let view = view.read(cx);
    view.layout
        .unwrap()
        .origin(view.interaction_bounds, column, row)
        + point(px(0.1), px(0.1))
}

/// Near the right edge of a cell: a selection dragged forward to the cell
/// includes it only once the pointer is past its middle.
fn cell_end(view: &Entity<TerminalView>, cx: &App, column: usize, row: usize) -> Point<Pixels> {
    let width = view.read(cx).layout.unwrap().cell_width;
    cell(view, cx, column, row) + point(width * 0.8, px(0.))
}

fn parse(fixture: &Fixture, bytes: &[u8], cx: &App) {
    lock(fixture.session.read(cx).terminal().unwrap()).write(bytes);
}

/// Writes `bytes` as program output would arrive, repainting the view.
fn show(fixture: &Fixture, bytes: &[u8], cx: &mut gpui::VisualTestContext) {
    cx.update(|_, cx| {
        parse(fixture, bytes, cx);
        fixture.session.update(cx, |_, cx| cx.notify());
    });
    settle(cx);
}

fn selection(fixture: &Fixture, cx: &App) -> Option<String> {
    lock(fixture.session.read(cx).terminal().unwrap()).selection_text()
}

/// The first row of the viewport, counted from the oldest scrollback row.
fn viewport_offset(fixture: &Fixture, cx: &App) -> u64 {
    lock(fixture.session.read(cx).terminal().unwrap())
        .scrollbar()
        .offset
}

fn scroll_to_top(fixture: &Fixture, cx: &App) {
    lock(fixture.session.read(cx).terminal().unwrap()).scroll_viewport(Scroll::Top);
}

fn shift() -> Modifiers {
    Modifiers {
        shift: true,
        ..Default::default()
    }
}

fn finish(fixture: &Fixture, expected: &[u8], cx: &mut TestAppContext) {
    fixture
        .session
        .read_with(cx, |session, _| session.send(b"X".to_vec()));
    wait(cx, |cx| {
        matches!(fixture.session.read(cx).status(), TerminalStatus::Exited(_))
    });
    let bytes: Vec<u8> = fs::read_to_string(&fixture.capture)
        .unwrap()
        .split_whitespace()
        .map(|hex| u8::from_str_radix(hex, 16).unwrap())
        .collect();
    assert_eq!(bytes, [expected, b"X"].concat());
    fixture.session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn click_tracking_reports_buttons_and_wheels_without_selection_or_motion(cx: &mut TestAppContext) {
    let expected = b"\x1b[<0;3;2M\x1b[<0;4;2m\x1b[<1;3;2M\x1b[<1;3;2m\x1b[<26;3;2M\x1b[<26;3;2m\x1b[<64;3;2M\x1b[<65;3;2M\x1b[<66;3;2M\x1b[<67;3;2M";
    let fixture = fixture(cx, "\\033[?1000h\\033[?1006h", expected.len());
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let start = cx.read(|cx| cell(&view, cx, 2, 1));
    let moved = cx.read(|cx| cell(&view, cx, 3, 1));
    cx.simulate_mouse_move(start, None, Modifiers::default());
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(moved, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(moved, MouseButton::Left, Modifiers::default());
    for button in [MouseButton::Middle, MouseButton::Right] {
        let modifiers = if button == MouseButton::Right {
            Modifiers {
                control: true,
                alt: true,
                ..Default::default()
            }
        } else {
            Modifiers::default()
        };
        cx.simulate_mouse_down(start, button, modifiers);
        cx.simulate_mouse_up(start, button, modifiers);
    }
    for delta in [point(0., 1.), point(0., -1.), point(1., 0.), point(-1., 0.)] {
        cx.simulate_event(ScrollEvent {
            position: start,
            delta: ScrollDelta::Lines(delta),
            ..Default::default()
        });
    }
    cx.read(|cx| {
        assert!(
            !fixture
                .session
                .read(cx)
                .with_terminal(|terminal| terminal.has_selection())
                .unwrap()
        )
    });
    finish(&fixture, expected, cx);
}

#[gpui::test]
fn the_cell_grid_starts_after_the_left_inset(cx: &mut TestAppContext) {
    let fixture = fixture(cx, "\\033[?1000h\\033[?1006h", 18);
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let (bounds, first) = cx.read(|cx| (view.read(cx).interaction_bounds, cell(&view, cx, 0, 0)));
    assert_eq!(
        bounds.origin.x,
        px(crate::app::design_system::chrome::TEXT_INSET)
    );
    assert!(first.x > bounds.origin.x);
    cx.simulate_mouse_down(first, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(first, MouseButton::Left, Modifiers::default());
    finish(&fixture, b"\x1b[<0;1;1M\x1b[<0;1;1m", cx);
}

#[gpui::test]
fn drag_tracking_owns_release_outside_bounds_and_ignores_foreign_drags(cx: &mut TestAppContext) {
    let fixture = fixture(cx, "\\033[?1002h\\033[?1006h", 200);
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let (start, moved, outside, grid) = cx.read(|cx| {
        let bounds = view.read(cx).interaction_bounds;
        (
            cell(&view, cx, 1, 0),
            cell(&view, cx, 2, 1),
            bounds.origin + point(bounds.size.width + px(20.), bounds.size.height + px(20.)),
            fixture.session.read(cx).size(),
        )
    });
    let expected = format!(
        "\x1b[<0;2;1M\x1b[<32;3;2M\x1b[<32;{};{}M\x1b[<4;{};{}m",
        grid.columns, grid.rows, grid.columns, grid.rows
    );
    cx.simulate_mouse_move(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        start + point(px(0.2), px(0.2)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_move(moved, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(outside, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(
        outside,
        MouseButton::Left,
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    // Complete the fixed byte-count capture with padding, then inspect only actual reports.
    fixture.session.read_with(cx, |session, _| {
        session.send(vec![b'X'; 201 - expected.len()])
    });
    wait(cx, |cx| {
        matches!(fixture.session.read(cx).status(), TerminalStatus::Exited(_))
    });
    let bytes: Vec<u8> = fs::read_to_string(&fixture.capture)
        .unwrap()
        .split_whitespace()
        .map(|hex| u8::from_str_radix(hex, 16).unwrap())
        .collect();
    assert_eq!(&bytes[..expected.len()], expected.as_bytes());
    assert!(bytes[expected.len()..].iter().all(|byte| *byte == b'X'));
    fixture.session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn all_motion_legacy_reports_use_viewport_cells_and_deduplicate(cx: &mut TestAppContext) {
    let expected = b"\x1b[MC#\"\x1b[M #\"\x1b[M@%\"\x1b[M#%\"";
    let fixture = fixture(cx, "\\033[?1003h", expected.len());
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let start = cx.read(|cx| cell(&view, cx, 2, 1));
    let moved = cx.read(|cx| cell(&view, cx, 4, 1));
    cx.simulate_mouse_move(start, None, Modifiers::default());
    cx.simulate_mouse_move(start + point(px(0.2), px(0.2)), None, Modifiers::default());
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(moved, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(moved, MouseButton::Left, Modifiers::default());
    finish(&fixture, expected, cx);
}

#[gpui::test]
fn shift_selection_and_scrolling_stay_local_in_tracking_scrollback(cx: &mut TestAppContext) {
    use crate::app::commands::dispatch::CommandClaim;
    use knot_protocol::CommandOutcome;
    let expected = b"\x1b[<0;2;1M\x1b[<0;2;1m\x1b[<65;2;1M";
    let fixture = fixture(cx, "\\033[?1002h\\033[?1006h", expected.len());
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.update(|_, cx| {
        parse(
            &fixture,
            format!(
                "\x1b[2J\x1b[3J\x1b[H{}",
                "history-A界e\u{301}\r\n"
                    .repeat(usize::from(fixture.session.read(cx).size().rows) + 30)
            )
            .as_bytes(),
            cx,
        );
        scroll_to_top(&fixture, cx);
    });
    let start = cx.read(|cx| cell(&view, cx, 0, 0));
    let end = cx.read(|cx| cell_end(&view, cx, 3, 0));
    let reported = cx.read(|cx| cell(&view, cx, 1, 0));
    cx.simulate_mouse_down(start, MouseButton::Left, shift());
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    cx.update(|_, cx| {
        assert_eq!(selection(&fixture, cx).as_deref(), Some("hist"));
        assert!(matches!(
            view.update(cx, |view, cx| view
                .execute_terminal_command(super::TerminalCommand::Copy, cx)),
            CommandClaim::Finished(CommandOutcome::Completed)
        ));
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("hist")
        );
    });
    // Shift scrolls the viewport locally; the selection stays on its text.
    let offset = cx.read(|cx| viewport_offset(&fixture, cx));
    cx.simulate_event(ScrollEvent {
        position: start,
        delta: ScrollDelta::Lines(point(0., -1.)),
        modifiers: shift(),
        ..Default::default()
    });
    cx.read(|cx| {
        assert_eq!(viewport_offset(&fixture, cx), offset + 1);
        assert_eq!(selection(&fixture, cx).as_deref(), Some("hist"));
    });
    // Without Shift, presses and the wheel report to the program.
    cx.simulate_mouse_down(reported, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(reported, MouseButton::Left, Modifiers::default());
    cx.simulate_event(ScrollEvent {
        position: reported,
        delta: ScrollDelta::Lines(point(0., -1.)),
        ..Default::default()
    });
    cx.read(|cx| assert_eq!(viewport_offset(&fixture, cx), offset + 1));
    finish(&fixture, expected, cx);
}

#[gpui::test]
fn plain_drag_selects_and_scrolling_mid_drag_keeps_the_anchor(cx: &mut TestAppContext) {
    let fixture = fixture(cx, "", 0);
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.update(|_, cx| {
        let rows = usize::from(fixture.session.read(cx).size().rows);
        let lines: String = (0..rows + 10)
            .map(|line| format!("line{line:02}\r\n"))
            .collect();
        parse(
            &fixture,
            format!("\x1b[2J\x1b[3J\x1b[H{lines}").as_bytes(),
            cx,
        );
        scroll_to_top(&fixture, cx);
    });
    let (first, second) = cx.read(|cx| (cell(&view, cx, 2, 1), cell_end(&view, cx, 3, 1)));
    // A click without a drag selects nothing and clears the old selection.
    cx.simulate_mouse_down(first, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(second, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(second, MouseButton::Left, Modifiers::default());
    cx.read(|cx| assert_eq!(selection(&fixture, cx).as_deref(), Some("ne")));
    cx.simulate_mouse_down(first, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(first, MouseButton::Left, Modifiers::default());
    cx.read(|cx| assert_eq!(selection(&fixture, cx), None));

    cx.simulate_mouse_down(first, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(second, MouseButton::Left, Modifiers::default());
    cx.simulate_event(ScrollEvent {
        position: second,
        delta: ScrollDelta::Lines(point(0., -2.)),
        ..Default::default()
    });
    cx.simulate_mouse_move(second, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(second, MouseButton::Left, Modifiers::default());
    cx.read(|cx| {
        assert_eq!(
            selection(&fixture, cx).as_deref(),
            Some("ne01\nline02\nline")
        )
    });
    finish(&fixture, b"", cx);
}

#[gpui::test]
fn wheel_accumulation_and_alternate_scroll_use_one_current_route(cx: &mut TestAppContext) {
    let expected = b"\x1b[<64;2;1M\x1bOA\x1bOA\x1bOD\x1b[A";
    let fixture = fixture(cx, "\\033[?1000h\\033[?1006h", expected.len());
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let position = cx.read(|cx| cell(&view, cx, 1, 0));
    let height = cx.read(|cx| view.read(cx).layout.unwrap().cell_height);
    for _ in 0..4 {
        cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), height / 4.)),
            ..Default::default()
        });
    }
    cx.update(|_, cx| parse(&fixture, b"\x1b[?1000l\x1b[?1049h\x1b[?1h", cx));
    for delta in [point(0., 2.), point(1., 0.)] {
        cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Lines(delta),
            ..Default::default()
        });
    }
    // Shift and disabling alternate scroll never emit synthetic cursor input.
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Lines(point(0., 1.)),
        modifiers: Modifiers {
            shift: true,
            ..Default::default()
        },
        ..Default::default()
    });
    cx.update(|_, cx| parse(&fixture, b"\x1b[?1007l", cx));
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Lines(point(0., 1.)),
        ..Default::default()
    });
    cx.update(|_, cx| parse(&fixture, b"\x1b[?1007h\x1b[?1l", cx));
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Lines(point(0., 1.)),
        ..Default::default()
    });
    finish(&fixture, expected, cx);
}

#[gpui::test]
fn mode_changes_clear_old_drags(cx: &mut TestAppContext) {
    let expected = b"\x1b[<0;2;1M\x1b[<2;2;1M\x1b[<2;2;1m";
    let fixture = fixture(cx, "\\033[?1002h\\033[?1006h", expected.len());
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let position = cx.read(|cx| cell(&view, cx, 1, 0));
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
    cx.update(|_, cx| parse(&fixture, b"\x1b[?1002l\x1b[?1000h", cx));
    cx.simulate_mouse_move(
        position + point(px(30.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::default());
    finish(&fixture, expected, cx);
}

#[gpui::test]
fn detach_balances_reported_buttons_before_new_attachment_and_ignores_stale_events(
    cx: &mut TestAppContext,
) {
    let expected = b"\x1b[<0;2;1M\x1b[<0;2;1m\x1b[<2;2;1M\x1b[<2;2;1m";
    let fixture = fixture(cx, "\\033[?1002h\\033[?1006h", expected.len());
    let (source, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let position = cx.read(|cx| cell(&source, cx, 1, 0));
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
    cx.update(|_, cx| source.update(cx, |view, cx| view.detach(cx)));
    cx.simulate_mouse_move(
        position + point(px(30.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    let (target, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let position = cx.read(|cx| cell(&target, cx, 1, 0));
    cx.simulate_mouse_move(position, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::default());
    finish(&fixture, expected, cx);
}

#[gpui::test]
fn restart_cannot_deliver_old_mouse_release_to_the_new_pty(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let marker = directory.path().join("first-process");
    let capture = directory.path().join("restart.hex");
    let script = format!(
        "stty raw -echo; if [ -e '{}' ]; then printf '\\033[?1002h\\033[?1006hready'; dd bs=1 count=1 2>/dev/null | od -An -v -tx1 > '{}'; else touch '{}'; printf '\\033[?1002h\\033[?1006hready'; exec sleep 30; fi",
        marker.display(),
        capture.display(),
        marker.display()
    );
    let session = new_session(sh(script), cx);
    let fixture = Fixture {
        _directory: directory,
        capture,
        session,
    };
    wait(cx, |cx| text(&fixture.session, cx).contains("ready"));
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let position = cx.read(|cx| cell(&view, cx, 1, 0));
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
    cx.update(|_, cx| view.update(cx, |view, cx| view.restart(cx)));
    wait(cx, |cx| text(&fixture.session, cx).contains("ready"));
    cx.simulate_mouse_move(
        position + point(px(30.), px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    finish(&fixture, b"", cx);
}

#[gpui::test]
fn native_mouse_fixture_decodes_gpui_reports_and_restores_modes_on_quit(cx: &mut TestAppContext) {
    if std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("Python mouse fixture unavailable on this host");
        return;
    }
    for encoding in ["sgr", "legacy", "utf8"] {
        let script = format!(
            "python3 '{}/scripts/terminal-mouse-fixture.py' --encoding {encoding}",
            env!("CARGO_MANIFEST_DIR")
        );
        let session = new_session(sh(script), cx);
        let text = |cx: &App| text(&session, cx);
        wait(cx, |cx| text(cx).contains("Mouse fixture:"));
        let (view, mut window_cx) = window_view(|_, cx| TerminalView::new(session.clone(), cx), cx);
        let window_cx = &mut window_cx;
        window_cx.simulate_resize(gpui::size(px(4000.), px(300.)));
        window_cx.refresh().unwrap();
        let position = window_cx.read(|cx| cell(&view, cx, 100, 0));
        for button in [
            MouseButton::Left,
            MouseButton::Navigate(gpui::NavigationDirection::Back),
        ] {
            window_cx.simulate_mouse_down(position, button, Modifiers::default());
            window_cx.simulate_mouse_up(position, button, Modifiers::default());
        }
        let release_code = if encoding == "sgr" { 128 } else { 3 };
        wait(window_cx, |cx| {
            text(cx).contains(&format!("4: release code={release_code} cell=101,1"))
        });
        window_cx.update(|_, cx| session.read(cx).send(b"q".to_vec()));
        wait(window_cx, |cx| {
            matches!(session.read(cx).status(), TerminalStatus::Exited(_))
        });
        window_cx.read(|cx| {
            assert!(
                !session
                    .read(cx)
                    .with_terminal(|terminal| terminal.mouse_tracking())
                    .unwrap()
            )
        });
        window_cx.update(|_, cx| session.update(cx, |session, cx| session.close(cx)));
    }
}

#[gpui::test]
fn wide_spacer_mouse_coordinates_stay_distinct_and_shift_selection_expands_the_glyph(
    cx: &mut TestAppContext,
) {
    let expected = b"\x1b[<0;3;1M\x1b[<0;3;1m";
    let fixture = fixture(cx, "\\033[?1000h\\033[?1006h", expected.len());
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.update(|_, cx| parse(&fixture, "\x1b[2J\x1b[3J\x1b[HA界e\u{301}Z".as_bytes(), cx));
    let spacer = cx.read(|cx| cell(&view, cx, 2, 0));
    let spacer_end = cx.read(|cx| cell_end(&view, cx, 2, 0));
    cx.simulate_mouse_down(spacer, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(spacer, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_down(spacer, MouseButton::Left, shift());
    cx.simulate_mouse_move(spacer_end, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(spacer_end, MouseButton::Left, Modifiers::default());
    cx.read(|cx| assert_eq!(selection(&fixture, cx).as_deref(), Some("界")));
    finish(&fixture, expected, cx);
}

#[gpui::test]
fn utf8_reporting_encodes_large_coordinates_and_extended_button_codes(cx: &mut TestAppContext) {
    let expected = "\x1b[M \u{100}!\x1b[M#\u{100}!\x1b[M\u{a0}\u{100}!\x1b[M#\u{100}!".as_bytes();
    let fixture = fixture(cx, "\\033[?1000h\\033[?1005h", expected.len());
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.simulate_resize(gpui::size(px(4000.), px(300.)));
    cx.refresh().unwrap();
    let position = cx.read(|cx| cell(&view, cx, 223, 0));
    for button in [
        MouseButton::Left,
        MouseButton::Navigate(gpui::NavigationDirection::Back),
    ] {
        cx.simulate_mouse_down(position, button, Modifiers::default());
        cx.simulate_mouse_up(position, button, Modifiers::default());
    }
    finish(&fixture, expected, cx);
}

#[gpui::test]
fn geometry_and_focus_changes_cancel_owned_reports_and_reset_releases(cx: &mut TestAppContext) {
    let expected = b"\x1b[<0;2;1M\x1b[<0;2;1m\x1b[<2;2;1M\x1b[<2;2;1m";
    let fixture = fixture(cx, "\\033[?1002h\\033[?1006h", expected.len());
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let position = cx.read(|cx| cell(&view, cx, 1, 0));
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
    cx.simulate_resize(gpui::size(px(403.5), px(257.25)));
    cx.refresh().unwrap();
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    let position = cx.read(|cx| cell(&view, cx, 1, 0));
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::default());
    cx.update(|window, cx| window.blur(cx));
    settle(cx);
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::default());
    finish(&fixture, expected, cx);
}

#[gpui::test]
fn legacy_wire_limit_ignores_unrepresentable_presses_and_balances_owned_releases(
    cx: &mut TestAppContext,
) {
    let expected = &[27, 91, 77, 32, 255, 33, 27, 91, 77, 35, 255, 33];
    let fixture = fixture(cx, "\\033[?1002h", expected.len());
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.simulate_resize(gpui::size(px(4000.), px(300.)));
    cx.refresh().unwrap();
    let valid = cx.read(|cx| cell(&view, cx, 222, 0));
    let invalid = cx.read(|cx| cell(&view, cx, 223, 0));
    cx.simulate_mouse_down(invalid, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(valid, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(valid, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_down(valid, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(invalid, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(invalid, MouseButton::Left, Modifiers::default());
    finish(&fixture, expected, cx);
}

#[gpui::test]
fn mouse_reporting_toggle_balances_drag_then_supports_ordinary_selection_and_copy(
    cx: &mut TestAppContext,
) {
    use crate::app::commands::dispatch::CommandClaim;
    use knot_protocol::CommandOutcome;
    let expected = b"\x1b[<0;2;1M\x1b[<0;2;1m\x1b[<2;2;1M\x1b[<2;2;1m";
    let fixture = fixture(cx, "\\033[?1002h\\033[?1006h", expected.len());
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let toggle = super::TerminalCommand::ToggleMouseReporting;
    let position = cx.read(|cx| cell(&view, cx, 1, 0));
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
    cx.update(|_, cx| {
        assert!(fixture.session.read(cx).mouse_reporting_enabled());
        assert!(matches!(
            view.update(cx, |view, cx| view.execute_terminal_command(toggle, cx)),
            CommandClaim::Finished(CommandOutcome::Completed)
        ));
        assert!(!fixture.session.read(cx).mouse_reporting_enabled());
        parse(&fixture, b"\x1b[2J\x1b[3J\x1b[Hcopy me", cx);
    });
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    let (start, end) = cx.read(|cx| (cell(&view, cx, 0, 0), cell_end(&view, cx, 3, 0)));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(end, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    cx.update(|_, cx| {
        assert!(matches!(
            view.update(cx, |view, cx| view
                .execute_terminal_command(super::TerminalCommand::Copy, cx)),
            CommandClaim::Finished(CommandOutcome::Completed)
        ));
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("copy")
        );
        view.update(cx, |view, cx| {
            view.execute_terminal_command(toggle, cx);
        });
        assert!(fixture.session.read(cx).mouse_reporting_enabled());
    });
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::default());
    finish(&fixture, expected, cx);
}

#[gpui::test]
fn mouse_reporting_preference_survives_view_handoff_and_restart_and_rejects_detached_toggle(
    cx: &mut TestAppContext,
) {
    use crate::app::commands::dispatch::CommandClaim;
    let fixture = fixture(cx, "\\033[?1002h\\033[?1006h", 0);
    let view = cx.new(|cx| TerminalView::new(fixture.session.clone(), cx));
    let toggle = super::TerminalCommand::ToggleMouseReporting;
    view.update(cx, |view, cx| {
        view.execute_terminal_command(toggle, cx);
        view.detach(cx);
    });
    assert!(matches!(
        view.update(cx, |view, cx| view.execute_terminal_command(toggle, cx)),
        CommandClaim::Declined
    ));
    let rebuilt = cx.new(|cx| TerminalView::new(fixture.session.clone(), cx));
    cx.read(|cx| assert!(!fixture.session.read(cx).mouse_reporting_enabled()));
    rebuilt.update(cx, |view, cx| view.restart(cx));
    cx.read(|cx| assert!(!fixture.session.read(cx).mouse_reporting_enabled()));
    fixture.session.update(cx, |session, cx| session.close(cx));
}

fn link_modifiers() -> Modifiers {
    if cfg!(target_os = "macos") {
        Modifiers {
            platform: true,
            ..Default::default()
        }
    } else {
        Modifiers {
            control: true,
            ..Default::default()
        }
    }
}

type Opened = std::rc::Rc<std::cell::RefCell<Vec<String>>>;

fn record_opened(view: &Entity<TerminalView>, cx: &mut gpui::VisualTestContext) -> Opened {
    let opened = Opened::default();
    view.update(cx, |view, _| {
        let opened = opened.clone();
        view.open_link = std::rc::Rc::new(move |uri, _| opened.borrow_mut().push(uri.to_owned()));
    });
    opened
}

#[gpui::test]
fn modifier_link_click_owns_gesture_and_opens_fresh_explicit_destination(cx: &mut TestAppContext) {
    let expected = b"\x1b[<0;2;1M\x1b[<0;2;1m";
    let fixture = fixture(cx, "\\033[?1003h\\033[?1006h", expected.len());
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let opened = record_opened(&view, cx);
    show(
        &fixture,
        b"\x1b[H\x1b]8;id=click;https://destination.test/path\x1b\\label\x1b]8;;\x1b\\",
        cx,
    );
    let position = cx.read(|cx| cell(&view, cx, 1, 0));
    cx.simulate_mouse_down(position, MouseButton::Left, link_modifiers());
    cx.simulate_mouse_move(position, MouseButton::Left, link_modifiers());
    cx.simulate_mouse_up(position, MouseButton::Left, link_modifiers());
    assert_eq!(&*opened.borrow(), &["https://destination.test/path"]);
    cx.read(|cx| assert_eq!(selection(&fixture, cx), None));
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
    assert_eq!(opened.borrow().len(), 1);
    finish(&fixture, expected, cx);
}

#[gpui::test]
fn link_click_rejects_changed_grid_and_shift_uses_local_selection(cx: &mut TestAppContext) {
    let fixture = fixture(cx, "\\033[?1002h\\033[?1006h", 0);
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let opened = record_opened(&view, cx);
    show(&fixture, b"\x1b[Hhttps://example.test/path", cx);
    let start = cx.read(|cx| cell(&view, cx, 1, 0));
    cx.simulate_mouse_down(start, MouseButton::Left, link_modifiers());
    cx.read(|cx| parse(&fixture, b"\x1b[Hhttps://changed.test/path", cx));
    cx.simulate_mouse_up(start, MouseButton::Left, link_modifiers());
    assert!(opened.borrow().is_empty());
    let shift = Modifiers {
        shift: true,
        ..link_modifiers()
    };
    let end = cx.read(|cx| cell_end(&view, cx, 5, 0));
    cx.simulate_mouse_down(start, MouseButton::Left, shift);
    cx.simulate_mouse_move(end, MouseButton::Left, shift);
    cx.simulate_mouse_up(end, MouseButton::Left, shift);
    assert!(opened.borrow().is_empty());
    cx.read(|cx| assert_eq!(selection(&fixture, cx).as_deref(), Some("ttps:")));
    finish(&fixture, b"", cx);
}

#[gpui::test]
fn detected_link_activation_and_cancelled_lifecycle_gestures(cx: &mut TestAppContext) {
    let fixture = fixture(cx, "", 0);
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let opened = record_opened(&view, cx);
    show(&fixture, b"\x1b[Hhttps://example.test/path", cx);
    let start = cx.read(|cx| cell(&view, cx, 1, 0));
    cx.simulate_mouse_move(start, None, link_modifiers());
    cx.read(|cx| {
        assert_eq!(
            view.read(cx).hovered_link.as_ref().unwrap().url(),
            Some("https://example.test/path")
        )
    });
    cx.simulate_mouse_down(start, MouseButton::Left, link_modifiers());
    cx.simulate_mouse_up(start, MouseButton::Left, link_modifiers());
    assert_eq!(&*opened.borrow(), &["https://example.test/path"]);
    opened.borrow_mut().clear();

    // Repaint/output notifications invalidate even an unchanged destination.
    cx.simulate_mouse_down(start, MouseButton::Left, link_modifiers());
    fixture.session.update(cx, |_, cx| cx.notify());
    settle(cx);
    cx.simulate_mouse_up(start, MouseButton::Left, link_modifiers());
    assert!(opened.borrow().is_empty());

    cx.simulate_mouse_down(start, MouseButton::Left, link_modifiers());
    cx.simulate_event(ScrollEvent {
        position: start,
        delta: ScrollDelta::Lines(point(0., 1.)),
        ..Default::default()
    });
    cx.simulate_mouse_up(start, MouseButton::Left, link_modifiers());
    assert!(opened.borrow().is_empty());

    // An actual drag must never become an activation.
    cx.simulate_mouse_down(start, MouseButton::Left, link_modifiers());
    let moved = cx.read(|cx| cell(&view, cx, 4, 0));
    cx.simulate_mouse_move(moved, MouseButton::Left, link_modifiers());
    cx.simulate_mouse_up(start, MouseButton::Left, link_modifiers());
    assert!(opened.borrow().is_empty());

    cx.simulate_mouse_down(start, MouseButton::Left, link_modifiers());
    view.update(cx, |view, cx| {
        let mut size = view.session.read(cx).size();
        size.columns += 1;
        view.resize(size, cx);
    });
    cx.simulate_mouse_up(start, MouseButton::Left, link_modifiers());
    assert!(opened.borrow().is_empty());

    cx.refresh().unwrap();
    cx.simulate_mouse_down(start, MouseButton::Left, link_modifiers());
    view.update(cx, |view, cx| view.detach(cx));
    cx.simulate_mouse_up(start, MouseButton::Left, link_modifiers());
    assert!(opened.borrow().is_empty());
    finish(&fixture, b"", cx);
}

#[gpui::test]
fn hyperlink_state_cannot_cross_attachment_handoff_or_process_restart(cx: &mut TestAppContext) {
    let fixture = fixture(cx, "", 0);
    let (source, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    source.update(cx, |view, _| {
        view.open_link = std::rc::Rc::new(|_, _| panic!("stale source opened"))
    });
    show(&fixture, b"\x1b[Hhttps://example.test/path", cx);
    let position = cx.read(|cx| cell(&source, cx, 1, 0));
    cx.simulate_mouse_move(position, None, link_modifiers());
    cx.simulate_mouse_down(position, MouseButton::Left, link_modifiers());
    source.update(cx, |view, cx| view.detach(cx));
    cx.simulate_mouse_up(position, MouseButton::Left, link_modifiers());
    cx.read(|cx| {
        assert!(source.read(cx).hovered_link.is_none());
        assert!(source.read(cx).armed_link.is_none());
    });
    let (target, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    target.update(cx, |view, _| {
        view.open_link = std::rc::Rc::new(|_, _| panic!("stale target opened"))
    });
    cx.refresh().unwrap();
    let position = cx.read(|cx| cell(&target, cx, 1, 0));
    cx.simulate_mouse_up(position, MouseButton::Left, link_modifiers());
    cx.simulate_mouse_down(position, MouseButton::Left, link_modifiers());
    cx.read(|cx| assert!(target.read(cx).armed_link.is_some()));
    target.update(cx, |view, cx| view.restart(cx));
    cx.simulate_mouse_up(position, MouseButton::Left, link_modifiers());
    cx.read(|cx| {
        assert!(target.read(cx).hovered_link.is_none());
        assert!(target.read(cx).armed_link.is_none());
    });
    fixture.session.update(cx, |session, cx| session.close(cx));
}

#[gpui::test]
fn modifier_click_opens_current_scrollback_url(cx: &mut TestAppContext) {
    let fixture = fixture(cx, "", 0);
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let opened = record_opened(&view, cx);
    cx.update(|_, cx| {
        let rows = usize::from(fixture.session.read(cx).size().rows);
        let output = format!(
            "\x1b[Hhttps://history.test/path\r\n{}",
            "next\r\n".repeat(rows + 3)
        );
        parse(&fixture, output.as_bytes(), cx);
        scroll_to_top(&fixture, cx);
        fixture.session.update(cx, |_, cx| cx.notify());
    });
    settle(cx);
    let position = cx.read(|cx| cell(&view, cx, 1, 0));
    cx.simulate_mouse_down(position, MouseButton::Left, link_modifiers());
    cx.read(|cx| assert!(view.read(cx).armed_link.is_some(), "press not armed"));
    cx.simulate_mouse_up(position, MouseButton::Left, link_modifiers());
    assert_eq!(&*opened.borrow(), &["https://history.test/path"]);
    cx.read(|cx| {
        let scrollbar = lock(fixture.session.read(cx).terminal().unwrap()).scrollbar();
        assert!(scrollbar.rows_below() > 0);
    });
    finish(&fixture, b"", cx);
}

/// The `click_count`th left press in a row at `position`, after the
/// earlier ones, released.
fn click(
    cx: &mut gpui::VisualTestContext,
    position: Point<Pixels>,
    click_count: usize,
    modifiers: Modifiers,
) {
    for count in 1..click_count {
        press(cx, position, count, modifiers);
        cx.simulate_mouse_up(position, MouseButton::Left, modifiers);
    }
    press(cx, position, click_count, modifiers);
}

/// A left press that is the `click_count`th in a row at `position`.
fn press(
    cx: &mut gpui::VisualTestContext,
    position: Point<Pixels>,
    click_count: usize,
    modifiers: Modifiers,
) {
    cx.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers,
        click_count,
        first_mouse: false,
    });
}

#[gpui::test]
fn double_and_triple_clicks_select_words_and_lines_and_drags_extend_them(cx: &mut TestAppContext) {
    let fixture = fixture(cx, "", 0);
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.update(|_, cx| {
        parse(
            &fixture,
            b"\x1b[2J\x1b[3J\x1b[Halpha beta gamma\r\nsecond line",
            cx,
        )
    });
    let inside = cx.read(|cx| cell(&view, cx, 7, 0));
    let later = cx.read(|cx| cell(&view, cx, 13, 0));
    let next_row = cx.read(|cx| cell(&view, cx, 3, 1));

    press(cx, inside, 1, Modifiers::default());
    cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::default());
    cx.read(|cx| assert_eq!(selection(&fixture, cx), None));

    click(cx, inside, 2, Modifiers::default());
    cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::default());
    cx.read(|cx| assert_eq!(selection(&fixture, cx).as_deref(), Some("beta")));

    // Dragging after the double click extends by whole words.
    click(cx, inside, 2, Modifiers::default());
    cx.simulate_mouse_move(later, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(later, MouseButton::Left, Modifiers::default());
    cx.read(|cx| assert_eq!(selection(&fixture, cx).as_deref(), Some("beta gamma")));

    click(cx, inside, 3, Modifiers::default());
    cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::default());
    cx.read(|cx| assert_eq!(selection(&fixture, cx).as_deref(), Some("alpha beta gamma")));

    // Dragging after the triple click extends by whole lines, and backwards.
    click(cx, next_row, 3, Modifiers::default());
    cx.simulate_mouse_move(inside, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::default());
    cx.read(|cx| {
        assert_eq!(
            selection(&fixture, cx).as_deref(),
            Some("alpha beta gamma\nsecond line")
        )
    });
    finish(&fixture, b"", cx);
}

#[gpui::test]
fn repeated_clicks_belong_to_application_reporting_until_shift_forces_local(
    cx: &mut TestAppContext,
) {
    let expected = b"\x1b[<0;8;1M\x1b[<0;8;1m\x1b[<0;8;1M\x1b[<0;8;1m";
    let fixture = fixture(cx, "\\033[?1000h\\033[?1006h", expected.len());
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.update(|_, cx| parse(&fixture, b"\x1b[2J\x1b[3J\x1b[Halpha beta gamma", cx));
    let inside = cx.read(|cx| cell(&view, cx, 7, 0));
    for count in [1, 2] {
        press(cx, inside, count, Modifiers::default());
        cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::default());
    }
    cx.read(|cx| assert_eq!(selection(&fixture, cx), None));
    click(cx, inside, 2, shift());
    cx.simulate_mouse_up(inside, MouseButton::Left, shift());
    cx.read(|cx| assert_eq!(selection(&fixture, cx).as_deref(), Some("beta")));
    finish(&fixture, expected, cx);
}

type OpenedFiles = std::rc::Rc<std::cell::RefCell<Vec<(String, Option<u32>, Option<u32>)>>>;

/// A view whose file links resolve through the local file system, recording
/// the files it opens.
fn file_link_view(
    fixture: &Fixture,
    cx: &mut TestAppContext,
) -> (Entity<TerminalView>, gpui::VisualTestContext, OpenedFiles) {
    cx.update(|cx| {
        let mut filesystems = knot_model::filesystem::FileSystemProviderRegistry::default();
        filesystems
            .register(
                "file",
                std::sync::Arc::new(
                    knot_model::filesystem::LocalFileSystemProvider::unrestricted(),
                ),
            )
            .unwrap();
        cx.set_global(crate::app::product::ApplicationFileSystems(
            std::sync::Arc::new(filesystems),
        ));
    });
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(fixture.session.clone(), cx), cx);
    cx.refresh().unwrap();
    let opened = OpenedFiles::default();
    view.update(&mut cx, |view, _| {
        let opened = opened.clone();
        view.open_file = std::rc::Rc::new(move |locations, _, _| {
            for location in locations {
                opened.borrow_mut().push((
                    location.uri.to_string(),
                    location.line,
                    location.column,
                ));
            }
        });
    });
    (view, cx, opened)
}

/// Changes the held modifiers and repaints, as the focused view does.
fn hold(view: &Entity<TerminalView>, modifiers: Modifiers, cx: &mut gpui::VisualTestContext) {
    cx.simulate_modifiers_change(modifiers);
    view.update(cx, |_, cx| cx.notify());
    settle(cx);
}

fn resolved(view: &Entity<TerminalView>, cx: &App) -> bool {
    view.read(cx).file_links.resolved.is_some()
}

#[gpui::test]
fn held_modifier_resolves_file_locations_and_click_opens_them(cx: &mut TestAppContext) {
    let fixture = fixture(cx, "", 0);
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("main.rs");
    fs::write(&file, "fn main() {}\n").unwrap();
    let missing = directory.path().join("missing.rs");
    let (view, mut cx, opened) = file_link_view(&fixture, cx);
    let cx = &mut cx;
    let output = format!(
        "\x1b[H--> {}:3:5\r\n--> {}:7:1",
        file.display(),
        missing.display()
    );
    show(&fixture, output.as_bytes(), cx);
    let found = cx.read(|cx| cell(&view, cx, 6, 0));
    let unresolved = cx.read(|cx| cell(&view, cx, 6, 1));

    // Without the modifier held, nothing resolves or arms.
    cx.read(|cx| assert!(view.read(cx).links.as_ref().unwrap().at(6, 0).is_none()));
    hold(&view, link_modifiers(), cx);
    wait(cx, |cx| resolved(&view, cx));
    cx.simulate_mouse_move(found, None, link_modifiers());
    cx.read(|cx| assert!(view.read(cx).hovered_link.is_some()));
    cx.simulate_mouse_down(found, MouseButton::Left, link_modifiers());
    cx.simulate_mouse_up(found, MouseButton::Left, link_modifiers());
    let uri = url::Url::from_file_path(&file).unwrap().to_string();
    assert_eq!(&*opened.borrow(), &[(uri, Some(3), Some(5))]);

    // A location naming no file stays plain text.
    cx.simulate_mouse_down(unresolved, MouseButton::Left, link_modifiers());
    cx.simulate_mouse_up(unresolved, MouseButton::Left, link_modifiers());
    assert_eq!(opened.borrow().len(), 1);
    cx.read(|cx| assert!(view.read(cx).links.as_ref().unwrap().at(6, 1).is_none()));

    // Releasing the modifier drops the resolution.
    hold(&view, Modifiers::default(), cx);
    cx.read(|cx| {
        assert!(!resolved(&view, cx));
        assert!(view.read(cx).links.as_ref().unwrap().at(6, 0).is_none());
    });
    finish(&fixture, b"", cx);
}

#[gpui::test]
fn stale_file_resolutions_are_ignored(cx: &mut TestAppContext) {
    let fixture = fixture(cx, "", 0);
    let (view, mut cx, _) = file_link_view(&fixture, cx);
    let cx = &mut cx;
    show(&fixture, b"\x1b[H--> /tmp/main.rs:3", cx);
    let uri = knot_model::resource::ResourceUri::parse("file:///tmp/main.rs").unwrap();
    let pending = |view: &mut TerminalView, cx: &App| {
        let generation = view.session.read(cx).generation();
        let candidates = view.links.as_ref().unwrap().file_candidates().to_vec();
        view.file_links.pending = Some((generation, candidates.clone(), gpui::Task::ready(())));
        let resolved = crate::app::terminal::links::ResolvedFiles {
            candidates,
            matches: vec![vec![uri.clone()]],
        };
        (generation, resolved)
    };
    view.update(cx, |view, cx| {
        let (generation, resolved) = pending(view, cx);
        // Output changed: the job resolved other candidates.
        let mut changed = resolved.clone();
        changed.candidates[0].line = Some(4);
        view.finish_file_links(generation, changed, cx);
        assert!(view.file_links.resolved.is_none());
        // The session restarted under the job.
        view.finish_file_links(generation + 1, resolved.clone(), cx);
        assert!(view.file_links.resolved.is_none());
        view.finish_file_links(generation, resolved, cx);
        assert!(view.file_links.resolved.is_some());
        assert!(view.links.as_ref().unwrap().at(5, 0).is_some());
    });

    // The modifier was released before the job finished.
    let (generation, resolved) = view.update(cx, |view, cx| {
        view.file_links = Default::default();
        pending(view, cx)
    });
    hold(&view, Modifiers::default(), cx);
    view.update(cx, |view, cx| {
        view.finish_file_links(generation, resolved, cx);
        assert!(view.file_links.resolved.is_none());
    });
    finish(&fixture, b"", cx);
}

#[gpui::test]
fn click_on_ambiguous_file_location_offers_every_match(cx: &mut TestAppContext) {
    let fixture = fixture(cx, "", 0);
    let (view, mut cx, opened) = file_link_view(&fixture, cx);
    let cx = &mut cx;
    show(&fixture, b"\x1b[H--> Foo.java:42", cx);
    let at = cx.read(|cx| cell(&view, cx, 6, 0));
    hold(&view, link_modifiers(), cx);
    view.update(cx, |view, cx| {
        let generation = view.session.read(cx).generation();
        let candidates = view.links.as_ref().unwrap().file_candidates().to_vec();
        view.file_links.pending = Some((generation, candidates.clone(), gpui::Task::ready(())));
        let uri = |path: &str| knot_model::resource::ResourceUri::parse(path).unwrap();
        let resolved = crate::app::terminal::links::ResolvedFiles {
            candidates,
            matches: vec![vec![uri("file:///a/Foo.java"), uri("file:///b/Foo.java")]],
        };
        view.finish_file_links(generation, resolved, cx);
    });
    cx.simulate_mouse_move(at, None, link_modifiers());
    cx.simulate_mouse_down(at, MouseButton::Left, link_modifiers());
    cx.simulate_mouse_up(at, MouseButton::Left, link_modifiers());
    assert_eq!(
        &*opened.borrow(),
        &[
            ("file:///a/Foo.java".to_owned(), Some(42), None),
            ("file:///b/Foo.java".to_owned(), Some(42), None),
        ]
    );
    finish(&fixture, b"", cx);
}
