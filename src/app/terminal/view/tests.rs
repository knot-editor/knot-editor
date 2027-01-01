#[cfg(unix)]
use crate::app::driver::window_view;
use crate::app::keys::{Keystroke, Modifiers};
#[cfg(unix)]
use crate::test_support::{settle, wait_until};
#[cfg(unix)]
use gpui::AppContext;
use gpui::TestAppContext;

use super::terminal_key_bytes;

/// The terminal's regular-style font.
#[cfg(unix)]
fn base_font(cx: &gpui::App) -> gpui::Font {
    crate::app::typography::font(&super::font_settings(cx))
}

#[cfg(unix)]
fn read_line() -> knot_terminal::PtyOptions {
    knot_terminal::PtyOptions {
        shell: Some(knot_terminal::Shell::new(
            "/bin/sh",
            vec!["-c".into(), "read line".into()],
        )),
        ..Default::default()
    }
}

#[gpui::test]
fn windows_space_key_without_key_char_reaches_terminal(_cx: &mut TestAppContext) {
    let space = Keystroke {
        key: "space".into(),
        key_char: None,
        modifiers: Modifiers::default(),
    };
    let terminal = knot_terminal::Terminal::new(
        knot_terminal::TerminalSize {
            columns: 80,
            rows: 24,
            cell_width: 8,
            cell_height: 16,
        },
        0,
    );
    assert_eq!(terminal_key_bytes(&space, &terminal), b" ");
}

#[cfg(unix)]
#[gpui::test]
fn measured_layout_drives_the_grid_and_frames_paint_cells(cx: &mut TestAppContext) {
    use super::*;

    let session = cx.new(|cx| TerminalSession::new_with_options(read_line(), cx));
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let initial = cx.read(|cx| session.read(cx).size());
    cx.simulate_resize(size(px(403.5), px(257.25)));
    cx.refresh().unwrap();
    cx.read(|cx| assert_ne!(session.read(cx).size(), initial));
    cx.update(|window, cx| {
        let view = view.read(cx);
        let layout = view.layout.unwrap();
        let measured = TerminalLayout::measure(
            window,
            &base_font(cx),
            px(14.),
            font_settings(cx).line_height,
        );
        assert_eq!(layout.cell_width, measured.cell_width);
        assert_eq!(layout.cell_height, measured.cell_height);
        assert_eq!(
            session.read(cx).size(),
            layout.grid_size(view.interaction_bounds)
        );
    });
    let palette = cx.read(|cx| TerminalPalette::new(theme(cx)));
    cx.update(|_, cx| {
        session.read(cx).with_terminal(|terminal| {
            terminal.write(
                "\x1b[2J\x1b[HA界e\u{301}Z\r\n\x1b[1;3;4;9;31mS\x1b[0;7mI\x1b[0;2mF\x1b[0;38;2;1;2;3;48;5;21mC\x1b[0m\x1b[4 q"
                    .as_bytes(),
            )
        });
        let snapshot = view.update(cx, |view, cx| TerminalSnapshot::capture(view, cx));
        let cell = |line: usize, column: usize| {
            snapshot
                .cells
                .iter()
                .find(|cell| cell.line == line && cell.column == column)
        };
        let wide = cell(0, 1).unwrap();
        assert_eq!(wide.text, "界");
        assert!(wide.wide);
        assert!(cell(0, 2).is_none(), "the wide glyph's spacer is skipped");
        assert_eq!(cell(0, 3).unwrap().text, "e\u{301}");

        let styled = cell(1, 0).unwrap();
        assert!(styled.style.bold && styled.style.italic && styled.style.strikethrough);
        assert_eq!(styled.style.underline, Underline::Single);
        assert_eq!(styled.foreground, palette.palette[1]);
        let inverse = cell(1, 1).unwrap();
        assert_eq!(
            (inverse.foreground, inverse.background),
            (palette.background, palette.foreground)
        );
        assert_eq!(cell(1, 2).unwrap().foreground, dim(palette.foreground));
        let colored = cell(1, 3).unwrap();
        assert_eq!(colored.foreground, Rgb::new(1, 2, 3));
        assert_eq!(colored.background, knot_terminal::default_palette()[21]);

        // An unfocused terminal draws a hollow cursor whatever its shape.
        let cursor = snapshot.cursor.as_ref().unwrap();
        assert_eq!((cursor.line, cursor.column), (1, 4));
        assert_eq!(cursor.style, TerminalCursor::BlockHollow);
    });

    // Dragging within a combining cell selects the whole cluster.
    let (layout, bounds) = cx.read(|cx| {
        let view = view.read(cx);
        (view.layout.unwrap(), view.interaction_bounds)
    });
    let start = layout.origin(bounds, 3, 0) + point(px(0.1), px(0.1));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(
        start + point(layout.cell_width * 0.8, px(0.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    cx.simulate_mouse_up(start, MouseButton::Left, Modifiers::default());
    cx.read(|cx| {
        assert_eq!(
            session
                .read(cx)
                .with_terminal(|terminal| terminal.selection_text())
                .flatten()
                .as_deref(),
            Some("e\u{301}")
        )
    });
    cx.update(|_, cx| session.update(cx, |session, cx| session.close(cx)));
}

#[cfg(unix)]
#[gpui::test]
fn terminal_font_size_resizes_the_grid(cx: &mut TestAppContext) {
    use super::*;
    use crate::app::settings::FONT_SIZE;

    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let session = cx.new(|cx| TerminalSession::new_with_options(read_line(), cx));
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(session.clone(), cx), cx);
    let cx = &mut cx;
    cx.simulate_resize(size(px(600.), px(400.)));
    cx.refresh().unwrap();
    let grid = |cx: &mut VisualTestContext| {
        cx.read(|cx| {
            let size = session.read(cx).size();
            (
                view.read(cx).layout.unwrap().font_size,
                size.columns,
                size.rows,
            )
        })
    };
    let (font_size, columns, lines) = grid(cx);
    assert_eq!(font_size, px(14.));

    // An editor-wide size leaves a terminal-scoped one in charge.
    cx.update(|_, cx| {
        let store = &mut cx.global_mut::<ApplicationSettings>().0;
        store
            .set(
                FONT_SIZE.key(),
                28.into(),
                SettingsScope {
                    view: Some("terminal".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        store
            .set(FONT_SIZE.key(), 10.into(), SettingsScope::default())
            .unwrap();
    });
    settle(cx);
    cx.refresh().unwrap();
    let (font_size, larger_columns, larger_lines) = grid(cx);
    assert_eq!(font_size, px(28.));
    assert!(larger_columns < columns && larger_lines < lines);
}

#[cfg(unix)]
#[gpui::test]
fn terminal_line_height_resizes_the_rows(cx: &mut TestAppContext) {
    use super::*;
    use crate::app::settings::FONT_LINE_HEIGHT;

    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let session = cx.new(|cx| TerminalSession::new_with_options(read_line(), cx));
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(session.clone(), cx), cx);
    let cx = &mut cx;
    cx.simulate_resize(size(px(600.), px(400.)));
    cx.refresh().unwrap();
    let grid = |cx: &mut VisualTestContext| {
        cx.read(|cx| {
            let size = session.read(cx).size();
            (
                view.read(cx).layout.unwrap().cell_height,
                size.columns,
                size.rows,
            )
        })
    };
    // The test font is 1.3 em tall, 18.2px at 14px; the terminal default
    // line height of 1.0 and the test window's scale factor of 2 round
    // rows to half pixels.
    let (height, columns, rows) = grid(cx);
    assert_eq!(height, px(18.5));

    cx.update(|_, cx| {
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(
                FONT_LINE_HEIGHT.key(),
                2.into(),
                SettingsScope {
                    view: Some("terminal".into()),
                    ..Default::default()
                },
            )
            .unwrap();
    });
    settle(cx);
    cx.refresh().unwrap();
    let (taller, same_columns, fewer_rows) = grid(cx);
    assert_eq!(taller, px(36.5));
    assert_eq!(same_columns, columns);
    assert!(fewer_rows < rows);
}

#[cfg(unix)]
#[gpui::test]
fn terminal_font_family_follows_the_terminal_scope(cx: &mut TestAppContext) {
    use super::*;
    use crate::app::settings::FONT_FAMILY;

    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let session = cx.new(|cx| TerminalSession::new_with_options(read_line(), cx));
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(session.clone(), cx), cx);
    let cx = &mut cx;
    cx.simulate_resize(size(px(600.), px(400.)));
    cx.refresh().unwrap();
    let family = |cx: &mut VisualTestContext| cx.read(|cx| base_font(cx).family.to_string());
    let cell_width =
        |cx: &mut VisualTestContext| cx.read(|cx| view.read(cx).layout.unwrap().cell_width);
    assert_eq!(family(cx), knot_model::typography::DEFAULT_FAMILY);
    let set_family = |cx: &mut VisualTestContext, family: &str, view: Option<&str>| {
        let family = family.to_owned();
        let view = view.map(str::to_owned);
        cx.update(|_, cx| {
            cx.global_mut::<ApplicationSettings>()
                .0
                .set(
                    FONT_FAMILY.key(),
                    family.into(),
                    SettingsScope {
                        view,
                        ..Default::default()
                    },
                )
                .unwrap();
        });
        settle(cx);
        cx.refresh().unwrap();
    };

    // An editor-scoped family leaves terminals alone.
    set_family(cx, "Times New Roman", Some("editor"));
    assert_eq!(family(cx), knot_model::typography::DEFAULT_FAMILY);

    set_family(cx, "Times New Roman", Some("terminal"));
    assert_eq!(family(cx), "Times New Roman");
    assert!(cell_width(cx) > px(0.));

    // An uninstalled family still measures.
    set_family(cx, "No Such Family 7f3a", Some("terminal"));
    assert!(cell_width(cx) > px(0.));
}

#[test]
fn restart_chip_names_a_failed_start() {
    use super::TerminalStatus;
    use super::restart_chip_label;
    assert_eq!(
        restart_chip_label(&TerminalStatus::Closed, false),
        "↻ Restart".to_owned()
    );
    assert!(restart_chip_label(&TerminalStatus::Failed("boom".into()), false).contains("boom"));
    assert_eq!(
        restart_chip_label(&TerminalStatus::Failed("boom".into()), true),
        "↻ Rerun".to_owned()
    );
}

#[cfg(unix)]
fn restart_chip_shown(
    cx: &mut TestAppContext,
    session: gpui::Entity<crate::app::terminal::session::TerminalSession>,
) -> bool {
    use crate::app::terminal::session::TerminalStatus;
    let (_view, mut cx) = window_view(|_, cx| super::TerminalView::new(session.clone(), cx), cx);
    let cx = &mut cx;
    wait_until(cx, |cx| {
        cx.read(|cx| matches!(session.read(cx).status(), TerminalStatus::Exited(_)))
    });
    cx.refresh().unwrap();
    cx.debug_bounds("restart-chip").is_some()
}

#[cfg(unix)]
#[gpui::test]
fn an_ended_plain_shell_shows_the_restart_chip(cx: &mut TestAppContext) {
    use crate::app::terminal::session::TerminalSession;
    use knot_terminal::{PtyOptions, Shell};
    let session = cx.new(|cx| {
        TerminalSession::new_with_options(
            PtyOptions {
                shell: Some(Shell::new("/bin/sh", vec!["-c".into(), "exit 0".into()])),
                ..PtyOptions::default()
            },
            cx,
        )
    });
    assert!(restart_chip_shown(cx, session));
}

#[cfg(unix)]
#[gpui::test]
fn an_ended_command_terminal_shows_the_restart_chip(cx: &mut TestAppContext) {
    use crate::app::terminal::session::{CommandSpec, TerminalSession};
    let session = cx.new(|cx| {
        TerminalSession::new_command(
            None,
            CommandSpec {
                program: "/bin/sh".into(),
                args: vec!["-c".into(), "exit 0".into()],
                environment: Vec::new(),
                name: None,
                key: None,
                append: false,
                windows_verbatim_args: false,
            },
            cx,
        )
    });
    assert!(restart_chip_shown(cx, session));
}

#[cfg(unix)]
#[gpui::test]
fn zoom_scales_the_terminal_font_size(cx: &mut TestAppContext) {
    use super::*;

    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let session = cx.new(|cx| TerminalSession::new_with_options(read_line(), cx));
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(session.clone(), cx), cx);
    let cx = &mut cx;
    cx.simulate_resize(size(px(600.), px(400.)));
    cx.refresh().unwrap();
    let columns = cx.read(|cx| session.read(cx).size().columns);
    cx.update(|_, cx| crate::app::zoom::set_level(2, cx));
    settle(cx);
    cx.refresh().unwrap();
    cx.read(|cx| {
        let font_size = f32::from(view.read(cx).layout.unwrap().font_size);
        assert!((font_size - 14. * 1.44).abs() < 1e-3);
        assert!(session.read(cx).size().columns < columns);
    });
    cx.update(|_, cx| session.update(cx, |session, cx| session.close(cx)));
}

mod shaping_runs {
    use super::super::{RenderCell, shaping_runs};
    use knot_terminal::Rgb;

    fn line(text: &str, line: usize) -> Vec<RenderCell> {
        text.chars()
            .enumerate()
            .map(|(column, char)| RenderCell {
                line,
                column,
                text: char.to_string(),
                wide: false,
                foreground: Rgb::new(255, 255, 255),
                background: Rgb::new(0, 0, 0),
                style: Default::default(),
                selected: false,
            })
            .collect()
    }

    fn runs(cells: &[RenderCell], ligatures: bool) -> Vec<String> {
        shaping_runs(cells, ligatures, |_| false)
            .into_iter()
            .map(|run| cells[run].iter().map(|cell| cell.text.as_str()).collect())
            .collect()
    }

    #[test]
    fn punctuation_runs_merge_and_letters_and_spaces_stay_single() {
        assert_eq!(
            runs(&line("a->b !== c", 0), true),
            ["a", "->", "b", " ", "!==", " ", "c"]
        );
    }

    #[test]
    fn disabled_ligatures_yield_single_cells() {
        assert_eq!(runs(&line("=>", 0), false), ["=", ">"]);
    }

    #[test]
    fn style_color_and_hover_boundaries_split_runs() {
        let mut cells = line("====", 0);
        cells[1].style.bold = true;
        cells[2].foreground = Rgb::new(1, 2, 3);
        assert_eq!(runs(&cells, true), ["=", "=", "=", "="]);

        let cells = line("<=>=", 0);
        let groups = shaping_runs(&cells, true, |cell| cell.column >= 2);
        assert_eq!(groups, [0..2, 2..4]);
    }

    #[test]
    fn wide_cells_line_breaks_and_gaps_split_runs() {
        let mut cells = line("-->", 0);
        cells[1].wide = true;
        assert_eq!(runs(&cells, true), ["-", "-", ">"]);

        let mut cells = line("->", 0);
        cells.extend(line("->", 1));
        assert_eq!(runs(&cells, true), ["->", "->"]);

        // The spacer behind a wide glyph leaves a column gap.
        let mut cells = line("-->", 0);
        cells[2].column = 3;
        assert_eq!(runs(&cells, true), ["--", ">"]);
    }

    #[test]
    fn invisible_and_multibyte_cells_stay_single() {
        let mut cells = line("--", 0);
        cells[1].style.invisible = true;
        assert_eq!(runs(&cells, true), ["-", "-"]);

        // The combining mark is two bytes, so it never joins its neighbors.
        assert_eq!(runs(&line("e\u{301}->", 0), true), ["e", "\u{301}", "->"]);
    }

    #[test]
    fn background_differences_do_not_split_runs() {
        // Backgrounds paint per cell under the text, so the run still shapes
        // together and paints with each cell's own colors.
        let mut cells = line("--", 0);
        cells[1].background = Rgb::new(1, 2, 3);
        assert_eq!(runs(&cells, true), ["--"]);
    }

    #[test]
    fn strikethrough_boundaries_split_runs() {
        let mut cells = line("--", 0);
        cells[1].style.strikethrough = true;
        assert_eq!(runs(&cells, true), ["-", "-"]);
    }
}

#[cfg(unix)]
#[gpui::test]
fn punctuation_runs_split_into_per_cell_pieces(cx: &mut TestAppContext) {
    use super::*;
    use gpui::{SharedString, TextRun};

    let session = cx.new(|cx| TerminalSession::new_with_options(read_line(), cx));
    let (_view, mut cx) = window_view(|_, cx| TerminalView::new(session.clone(), cx), cx);
    let cx = &mut cx;
    cx.update(|window, cx| {
        let font = base_font(cx);
        let run = |len: usize| TextRun {
            len,
            font: font.clone(),
            color: paint_rgb(Rgb::new(255, 255, 255)),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let cell = |column: usize, text: &str| RenderCell {
            line: 0,
            column,
            text: text.to_owned(),
            wide: false,
            foreground: Rgb::new(255, 255, 255),
            background: Rgb::new(0, 0, 0),
            style: Default::default(),
            selected: false,
        };
        let text_system = window.text_system();
        let shaped = text_system.shape_line(SharedString::from("->"), px(14.), &[run(2)], None);
        let cells = [cell(0, "-"), cell(1, ">")];
        // The test font has no `->` ligature, so the jointly-shaped run must
        // split back into one piece per cell with no gaps.
        let pieces = per_cell_pieces(&shaped, &cells);
        assert_eq!(pieces.len(), 2);
        let byte_lens: Vec<_> = pieces
            .iter()
            .map(|piece| piece.as_ref().map(|piece| piece.len()))
            .collect();
        assert_eq!(byte_lens, [Some(1), Some(1)]);
        // Each piece keeps the cell's own fixed advance instead of carrying
        // the run's proportional advances.
        let single = text_system.shape_line(SharedString::from("-"), px(14.), &[run(1)], None);
        for piece in pieces.iter().flatten() {
            let drift = f32::from(piece.width() - single.width()).abs();
            assert!(
                drift < 0.01,
                "per-cell pieces keep fixed advances, drift {drift}"
            );
        }
    });
    cx.update(|_, cx| session.update(cx, |session, cx| session.close(cx)));
}

#[cfg(unix)]
#[gpui::test]
fn dragging_the_scrollbar_thumb_scrolls_the_scrollback(cx: &mut TestAppContext) {
    use super::*;

    let session = cx.new(|cx| TerminalSession::new_with_options(read_line(), cx));
    let (view, mut cx) = window_view(|_, cx| TerminalView::new(session.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.update(|_, cx| {
        session.read(cx).with_terminal(|terminal| {
            let lines: String = (0..200).map(|n| format!("line {n}\r\n")).collect();
            terminal.write(lines.as_bytes())
        });
    });
    cx.refresh().unwrap();
    let offset = |cx: &mut VisualTestContext| {
        cx.read(|cx| {
            session
                .read(cx)
                .with_terminal(|terminal| terminal.scrollbar().offset)
                .unwrap()
        })
    };
    let bar = cx.read(|cx| view.read(cx).scrollbars.bar(Axis::Vertical));
    let (bounds, scroll) = (bar.bounds, bar.scroll);
    let max = (scroll.total - scroll.visible) as u64;
    assert_eq!(offset(cx), max);

    // Press the track above the thumb, then drag back down past the end.
    let x = bounds.origin.x + bounds.size.width - px(6.);
    let top = point(x, bounds.origin.y + px(2.));
    cx.simulate_mouse_down(top, MouseButton::Left, Modifiers::default());
    assert_eq!(offset(cx), 0);
    cx.simulate_mouse_move(
        point(x, bounds.origin.y + bounds.size.height + px(500.)),
        MouseButton::Left,
        Modifiers::default(),
    );
    assert_eq!(offset(cx), max);
    cx.simulate_mouse_up(top, MouseButton::Left, Modifiers::default());
    cx.read(|cx| assert!(!view.read(cx).scrollbars.dragging()));
    cx.update(|_, cx| session.update(cx, |session, cx| session.close(cx)));
}
