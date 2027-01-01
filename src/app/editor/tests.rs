use crate::app::driver::window_view;
use crate::test_support::{advance, settle, wait_until, wait_until_eq};
use gpui::{
    AppContext, EntityInputHandler, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    ScrollDelta, ScrollEvent, TestAppContext, point, px,
};
use knot_model::buffer::fixture_owner;
use knot_model::perf::testing::TraceCounts;

use super::{
    Buffer, BufferModel, Editor, EditorView, EditorViewState, Reveal,
    layout::{HighlightSpan, runs_for, shape_editor_line, x_for_index_dir},
};
use crate::app::convert::ThemePaint as _;
use crate::app::scrollbar::Axis;
use crate::app::style::{Color, FontStyle, HighlightStyle};
use std::sync::Arc;

use crate::app::{
    languages::{self, LanguageDefinition},
    settings::{
        ApplicationSettings, EDITOR_TAB_SIZE, FONT_FAMILY, FONT_FEATURES, FONT_LINE_HEIGHT,
        FONT_SIZE, SettingsScope,
    },
    syntax::{SyntaxLanguage, SyntaxState},
    theme::{Appearance, Highlight, Theme, color, native_color_definitions, theme},
};
use knot_protocol::{
    ByteRange, Decoration, DecorationStyle, EditorContribution, ExtensionId, ExtensionKey,
    ExtensionLifecycleId, FontFace, GutterMark, GutterStyle, LanguageInfo,
};

impl Editor {
    fn text(&self, cx: &gpui::App) -> String {
        self.model.read(cx).text()
    }
}

impl EditorView {
    /// Select a source byte range, reveal its caret, and transfer focus here.
    fn select_reveal_and_focus(
        &mut self,
        range: ByteRange,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        self.focus.focus(window, cx);
        self.editor.update(cx, |editor, cx| {
            editor.set_selection(
                range.start_byte_offset,
                range.end_byte_offset,
                Reveal::Nearest,
                cx,
            )
        });
    }
}

#[gpui::test]
fn font_size_sets_line_height_visible_lines_hit_testing_and_gutter(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let text = (0..100)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let measure = |cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            editor.update(cx, |view, cx| {
                let state = view.editor.read(cx);
                let origin = view.text_bounds().origin;
                let hit = view.hit_test(
                    state,
                    point(
                        origin.x + px(1.),
                        origin.y + px(3.5 * view.metrics.line_height),
                    ),
                    window,
                    cx,
                );
                (view.metrics, state.viewport(), hit, view.gutter.width)
            })
        })
    };
    let (small, small_lines, small_hit, small_gutter) = measure(cx);
    assert_eq!((small.font_size, small.line_height), (14., 22.));
    assert_eq!(small_hit.0, 3);

    // A setting for another view kind leaves documents alone.
    let set = |cx: &mut gpui::VisualTestContext, view: Option<&str>| {
        cx.update(|_, cx| {
            cx.global_mut::<ApplicationSettings>()
                .0
                .set(
                    FONT_SIZE.key(),
                    28.into(),
                    SettingsScope {
                        view: view.map(Into::into),
                        ..Default::default()
                    },
                )
                .unwrap();
        });
        settle(cx);
    };
    set(cx, Some("terminal"));
    cx.update(|_, cx| {
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(
                FONT_LINE_HEIGHT.key(),
                1.into(),
                SettingsScope {
                    view: Some("terminal".into()),
                    ..Default::default()
                },
            )
            .unwrap();
    });
    settle(cx);
    assert_eq!(measure(cx).0, small);

    set(cx, None);
    let (large, large_lines, large_hit, large_gutter) = measure(cx);
    assert_eq!((large.font_size, large.line_height), (28., 44.));
    assert_eq!(large_hit.0, 3);
    let count = |(_, rows): (usize, usize)| rows;
    assert_eq!(count(large_lines), count(small_lines) / 2);
    assert!(large_gutter > small_gutter);
}

#[gpui::test]
fn size_and_line_height_changes_keep_the_top_line(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let text = (0..100)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let view = cx.new(|cx| EditorView::new(model, cx));
    let editor = cx.read(|cx| view.read(cx).editor().clone());
    editor.update(cx, |editor, _| {
        editor.set_viewport_rows_for_test(10.);
        editor.scroll_to_for_test(30.);
    });
    // The test font is 1.3 em tall, so 21px text is 27.3px before the factor.
    for (key, value, line_height) in [
        (FONT_SIZE.key(), serde_json::json!(21), 33.),
        (FONT_LINE_HEIGHT.key(), serde_json::json!(1), 28.),
        (FONT_LINE_HEIGHT.key(), serde_json::json!(2.5), 69.),
    ] {
        cx.update(|cx| {
            cx.global_mut::<ApplicationSettings>()
                .0
                .set(key, value, SettingsScope::default())
                .unwrap();
        });
        settle(cx);
        cx.read(|cx| {
            assert_eq!(view.read(cx).metrics.line_height, line_height);
            assert_eq!(editor.read(cx).scroll_top(), 30.);
        });
    }
}

#[gpui::test]
fn font_settings_reach_the_editor_font(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("a -> b")));
    let view = cx.new(|cx| EditorView::new(model, cx));
    cx.read(|cx| {
        assert_eq!(
            view.read(cx).font.family.as_ref(),
            knot_model::typography::DEFAULT_FAMILY
        )
    });
    cx.update(|cx| {
        let store = &mut cx.global_mut::<ApplicationSettings>().0;
        store
            .set(FONT_FAMILY.key(), "Monaco".into(), SettingsScope::default())
            .unwrap();
        store
            .set(
                FONT_FEATURES.key(),
                serde_json::json!(["ss01"]),
                SettingsScope {
                    view: Some("editor".into()),
                    ..Default::default()
                },
            )
            .unwrap();
    });
    settle(cx);
    cx.read(|cx| {
        let font = &view.read(cx).font;
        assert_eq!(font.family.as_ref(), "Monaco");
        assert_eq!(font.features.tag_value_list(), [("ss01".to_owned(), 1)]);
    });
}

#[gpui::test]
fn tabs_hit_testing_and_horizontal_reveal_share_geometry(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(format!("\tx{}", "z".repeat(300)))));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let state = cx.read(|cx| editor.read(cx).editor().clone());
    state.update(cx, |state, cx| state.place_for_test((0, 1), (0, 1), cx));
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            let state = view.editor.read(cx);
            let tab_x = view.caret_x(state, window, cx);
            assert!(f32::from(tab_x) > 20.);
            assert_eq!(
                view.hit_test(
                    state,
                    point(
                        view.text_bounds().origin.x + tab_x,
                        view.bounds.origin.y + px(5.)
                    ),
                    window,
                    cx
                ),
                (0, 1)
            );
        })
    });
    state.update(cx, |state, cx| {
        state.execute_editing_command("editor.move-line-end", cx)
    });
    cx.refresh().unwrap();
    cx.read(|cx| assert!(state.read(cx).scroll_x() > 0.));
    state.update(cx, |state, cx| {
        state.execute_editing_command("editor.move-line-start", cx)
    });
    cx.refresh().unwrap();
    cx.read(|cx| assert_eq!(state.read(cx).scroll_x(), 0.));
}

#[gpui::test]
fn tab_stops_follow_the_settings_for_each_open_view(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(ApplicationSettings::default());
        let rust = LanguageDefinition {
            info: LanguageInfo {
                id: "rust".into(),
                name: "Rust".into(),
                grammar: "rust".into(),
                file_extensions: Vec::new(),
                file_names: Vec::new(),
                interpreters: Vec::new(),
            },
            queries: languages::LanguageQueries {
                highlights: "(identifier) @variable".into(),
                injections: String::new(),
                indents: String::new(),
                folds: String::new(),
                symbols: String::new(),
                textobjects: String::new(),
            },
            editing: Default::default(),
            settings: Default::default(),
        };
        let owner = ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1));
        languages::register(owner, rust.compile().unwrap(), cx);
    });
    let text = "\tab\tc";
    let rust_model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    cx.update(|cx| languages::set_language(&rust_model, "rust".into(), cx));
    let plain_model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let plain = cx.new(|cx| EditorView::new(plain_model, cx));
    let (rust, mut cx) = window_view(|_, cx| EditorView::new(rust_model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();

    // The caret after the leading tab, in widths of one column, and the
    // shaped width of the line.
    let geometry = |cx: &mut gpui::VisualTestContext, editor: &gpui::Entity<EditorView>| {
        cx.update(|window, cx| {
            let view = editor.read(cx);
            let model = view.model.read(cx);
            let column = |col| {
                f32::from(x_for_index_dir(
                    &view.shape_line(0, text, window, cx),
                    col,
                    text,
                    view.editor.read(cx).tab_size(model, cx),
                ))
            };
            let width = column(2) - column(1);
            let shaped = view.shape_line(0, text, window, cx).width;
            (
                (column(1) / width).round() as usize,
                (f32::from(shaped) / width).round() as usize,
            )
        })
    };
    let caret_columns = |cx: &mut gpui::VisualTestContext, editor: &gpui::Entity<EditorView>| {
        cx.update(|window, cx| {
            editor.update(cx, |view, cx| {
                let a = view.caret_x_at(1, window, cx);
                let b = view.caret_x_at(2, window, cx);
                (f32::from(a) / f32::from(b - a)).round() as usize
            })
        })
    };
    assert_eq!(geometry(cx, &rust), (4, 9));
    assert_eq!(geometry(cx, &plain), (4, 9));

    let set = |cx: &mut gpui::VisualTestContext, value: i64, language: Option<&str>| {
        cx.update(|_, cx| {
            cx.global_mut::<ApplicationSettings>()
                .0
                .set(
                    EDITOR_TAB_SIZE.key(),
                    value.into(),
                    SettingsScope {
                        language: language.map(Into::into),
                        view: None,
                        document: None,
                        path: None,
                        resource: None,
                    },
                )
                .unwrap();
        });
        settle(cx);
    };
    let counts = TraceCounts::start();
    set(cx, 8, None);
    set(cx, 2, Some("rust"));
    let view = rust.entity_id().as_u64();
    assert!(counts.count_with("paint", "view", view) > 0);
    assert_eq!(geometry(cx, &rust), (2, 7));
    assert_eq!(caret_columns(cx, &rust), 2);
    assert_eq!(geometry(cx, &plain), (8, 17));
    assert_eq!(caret_columns(cx, &plain), 8);
}

#[gpui::test]
fn mouse_selection_keeps_press_anchor_across_reversal_and_ignores_foreign_drags(
    cx: &mut TestAppContext,
) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("alpha beta\nnext")));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            let position = |view: &mut EditorView, col, cx: &mut gpui::App| {
                point(
                    view.text_bounds().origin.x + view.caret_x_at(col, window, cx),
                    view.bounds.origin.y + px(5.),
                )
            };
            let start = position(view, 3, cx);
            let end = position(view, 8, cx);
            let before = position(view, 1, cx);
            view.on_mouse_move(
                &MouseMoveEvent {
                    position: end,
                    modifiers: Modifiers::default(),
                    pressed_button: Some(MouseButton::Left),
                },
                window,
                cx,
            );
            assert!(!view.editor.read(cx).has_selection());
            view.on_mouse_down(
                &MouseDownEvent {
                    position: start,
                    modifiers: Modifiers::default(),
                    button: MouseButton::Left,
                    click_count: 1,
                    first_mouse: false,
                },
                window,
                cx,
            );
            for p in [end, start, before] {
                view.on_mouse_move(
                    &MouseMoveEvent {
                        position: p,
                        modifiers: Modifiers::default(),
                        pressed_button: Some(MouseButton::Left),
                    },
                    window,
                    cx,
                );
            }
            assert_eq!(view.editor.read(cx).selected_byte_range(cx), Some(1..3));
            view.on_mouse_down(
                &MouseDownEvent {
                    position: start,
                    modifiers: Modifiers::default(),
                    button: MouseButton::Left,
                    click_count: 2,
                    first_mouse: false,
                },
                window,
                cx,
            );
            assert_eq!(view.editor.read(cx).selected_byte_range(cx), Some(0..5));
            view.on_mouse_down(
                &MouseDownEvent {
                    position: start,
                    modifiers: Modifiers::default(),
                    button: MouseButton::Left,
                    click_count: 3,
                    first_mouse: false,
                },
                window,
                cx,
            );
            assert_eq!(view.editor.read(cx).selected_byte_range(cx), Some(0..11));
        })
    });
}

#[gpui::test]
fn editing_a_large_buffer_never_reads_the_whole_text(cx: &mut TestAppContext) {
    let counts = TraceCounts::start();
    let text = (0..100_000)
        .map(|line| format!("line {line} with some words"))
        .collect::<Vec<_>>()
        .join("\n");
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model.clone(), cx), cx);
    let cx = &mut cx;
    let (other, mut cx) = window_view(|_, cx| EditorView::new(model.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            view.focus.focus(window, cx);
            let state = view.editor.clone();
            state.update(cx, |state, cx| {
                state.restore_view_state(
                    EditorViewState {
                        anchor: 50_000,
                        caret: 50_000,
                        top: 49_000,
                        scroll_x: 0.,
                        folds: Vec::new(),
                    },
                    cx,
                )
            });
            for command in [
                "editor.move-word-right",
                "editor.move-word-left",
                "editor.move-down",
                "editor.move-page-down",
                "editor.move-line-end",
                "editor.select-left",
                "editor.select-up",
                "editor.delete-backward",
                "editor.delete-forward",
                "editor.insert-newline",
                "editor.undo",
                "editor.redo",
            ] {
                assert!(
                    state.update(cx, |state, cx| state.execute_editing_command(command, cx)),
                    "{command}"
                );
            }
            view.replace_text_in_range(None, "typed", window, cx);
            view.replace_and_mark_text_in_range(None, "に", Some(1..1), window, cx);
            let selection = view.selected_text_range(false, window, cx).unwrap();
            view.text_for_range(selection.range, &mut None, window, cx);
            view.replace_text_in_range(None, "日", window, cx);
        })
    });
    cx.simulate_event(ScrollEvent {
        position: cx.read(|cx| editor.read(cx).interaction_bounds().center()),
        delta: ScrollDelta::Pixels(point(px(-30.), px(-200.))),
        ..Default::default()
    });
    cx.refresh().unwrap();
    settle(cx);

    cx.read(|cx| {
        let view = other.entity_id().as_u64();
        assert!(counts.count_with("paint", "view", view) > 0);
        let model = model.read(cx);
        let reads = || counts.count_with("whole text read", "buffer", model.instance_id());
        assert_eq!(reads(), 0);
        model.text();
        assert_eq!(reads(), 1, "the count sees this buffer's reads");
    });
}

#[gpui::test]
fn horizontal_scroll_is_bounded_by_the_widest_shaped_line(cx: &mut TestAppContext) {
    let text = format!("{}\nshort", "x".repeat(400));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.simulate_event(ScrollEvent {
        position: cx.read(|cx| editor.read(cx).interaction_bounds().center()),
        delta: ScrollDelta::Pixels(point(px(-100_000.), px(0.))),
        ..Default::default()
    });
    let long_width = cx.read(|cx| {
        let view = editor.read(cx);
        let limit = view.max_line_width + 2. - f32::from(view.text_bounds().size.width);
        assert!(limit > 0.);
        assert_eq!(view.editor.read(cx).scroll_x(), limit);
        view.max_line_width
    });

    model.update(cx, |model, cx| {
        model.replace(0..400, "x").unwrap();
        cx.notify();
    });
    settle(cx);
    // Text changes forget widths; the repaint measures the remaining lines.
    cx.read(|cx| assert!(editor.read(cx).max_line_width < long_width / 10.));
}

#[gpui::test]
fn virtual_text_paints_after_the_content_and_at_the_right_edge(cx: &mut TestAppContext) {
    use knot_protocol::{VirtualText, VirtualTextPlacement};
    let long = "w".repeat(400);
    let texts = [
        (0, "eol", VirtualTextPlacement::EndOfLine),
        (0, "right", VirtualTextPlacement::RightAligned),
        (1, long.as_str(), VirtualTextPlacement::EndOfLine),
        (1, "pushed", VirtualTextPlacement::RightAligned),
    ];
    let model = cx.new(|_| {
        let mut model = BufferModel::from_text("short\nab");
        let contributions = texts.map(|(line, text, placement)| EditorContribution {
            range: ByteRange {
                start_byte_offset: line * 6,
                end_byte_offset: line * 6 + 1,
            },
            decoration: None,
            gutter: None,
            command: None,
            change: None,
            virtual_text: Some(VirtualText {
                text: text.into(),
                styles: Vec::new(),
                placement,
                hover: None,
            }),
        });
        model
            .replace_contributions(fixture_owner(), &contributions, 0)
            .unwrap();
        Buffer::new(model)
    });
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.read(|cx| {
        let view = editor.read(cx);
        let text = view.text_bounds();
        let cell = px(view.cell_width);
        let painted = &view.virtual_text_bounds;
        let at = |line, index| {
            painted
                .iter()
                .find(|(_, l, i)| (*l, *i) == (line, index))
                .unwrap()
                .0
        };
        assert_eq!(painted.len(), 4);
        // "short" is five cells, then a cell apart.
        let eol = at(0, 0);
        assert!((eol.origin.x - (text.origin.x + cell * 6.)).abs() < px(1.));
        assert_eq!(
            at(0, 1).right(),
            text.right() - px(super::layout::WRAP_MARGIN)
        );
        // Right-aligned text follows content that reaches the edge.
        let long = at(1, 0);
        assert!(long.right() > text.right());
        assert!((at(1, 1).origin.x - (long.right() + cell)).abs() < px(1.));
    });
}

#[gpui::test]
fn virtual_text_shows_its_hover_and_a_click_runs_its_command(cx: &mut TestAppContext) {
    use knot_protocol::{VirtualText, VirtualTextPlacement};
    let model = cx.new(|_| {
        let mut model = BufferModel::from_text("short\nab");
        let contributions =
            [(0, Some("fixture.blame")), (6, None)].map(|(start, command)| EditorContribution {
                range: ByteRange {
                    start_byte_offset: start,
                    end_byte_offset: start + 1,
                },
                decoration: None,
                gutter: None,
                command: command.map(Into::into),
                change: None,
                virtual_text: Some(VirtualText {
                    text: "note".into(),
                    styles: Vec::new(),
                    placement: VirtualTextPlacement::EndOfLine,
                    hover: command.map(|_| "who wrote this".into()),
                }),
            });
        model
            .replace_contributions(fixture_owner(), &contributions, 0)
            .unwrap();
        Buffer::new(model)
    });
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let commands = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = commands.clone();
    cx.update(|_, cx| {
        cx.subscribe(
            &editor,
            move |_, action: &super::EditorContributionAction, _| {
                seen.borrow_mut().push(action.command.name.clone());
            },
        )
        .detach();
    });
    let (first, second) = cx.read(|cx| {
        let view = editor.read(cx);
        let bounds = |line| {
            view.virtual_text_bounds
                .iter()
                .find(|(_, l, _)| *l == line)
                .unwrap()
                .0
        };
        // Only the text with a hover gets a cell, in the view's coordinates.
        let cells = view.virtual_text_hover_cells(cx);
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].0.origin, bounds(0).origin - view.bounds.origin);
        assert_eq!(cells[0].1.as_ref(), "who wrote this");
        (bounds(0).center(), bounds(1).center())
    });
    let click = |cx: &mut gpui::VisualTestContext, position| {
        cx.update(|window, cx| {
            editor.update(cx, |editor, cx| {
                editor.on_mouse_down(
                    &MouseDownEvent {
                        position,
                        modifiers: Modifiers::default(),
                        button: MouseButton::Left,
                        click_count: 1,
                        first_mouse: false,
                    },
                    window,
                    cx,
                );
                editor.on_mouse_up(window, cx);
            });
        });
        settle(cx);
        cx.read(|cx| editor.read(cx).editor.read(cx).caret())
    };

    // A click on the text runs its command and leaves the caret alone.
    assert_eq!(click(cx, first), (0, 0));
    assert_eq!(*commands.borrow(), ["fixture.blame"]);
    // Without a command, it is a click past the line's end.
    assert_eq!(click(cx, second), (1, 2));
    assert_eq!(commands.borrow().len(), 1);
}

#[gpui::test]
fn action_click_pointer_jitter_does_not_start_text_selection(cx: &mut TestAppContext) {
    let model = cx.new(|_| {
        let mut model = BufferModel::from_read_only_text("result");
        model
            .replace_contributions(
                fixture_owner(),
                &[EditorContribution {
                    range: ByteRange {
                        start_byte_offset: 0,
                        end_byte_offset: 6,
                    },
                    decoration: None,
                    gutter: None,
                    command: Some("fixture.action".into()),
                    change: None,
                    virtual_text: None,
                }],
                0,
            )
            .unwrap();
        Buffer::new(model)
    });
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let click = cx.read(|cx| {
        let editor = editor.read(cx);
        let text = editor.text_bounds();
        point(text.origin.x + px(4.), text.origin.y + px(10.))
    });

    cx.update(|window, cx| {
        editor.update(cx, |editor, cx| {
            editor.on_mouse_down(
                &MouseDownEvent {
                    position: click,
                    modifiers: Modifiers::default(),
                    button: MouseButton::Left,
                    click_count: 1,
                    first_mouse: false,
                },
                window,
                cx,
            );
            editor.on_mouse_move(
                &MouseMoveEvent {
                    position: point(click.x + px(3.), click.y),
                    modifiers: Modifiers::default(),
                    pressed_button: Some(MouseButton::Left),
                },
                window,
                cx,
            );
            assert_eq!(editor.editor.read(cx).selected_byte_range(cx), None);
        });
    });
}

#[gpui::test]
fn read_only_text_keeps_normal_selection_copy_and_scroll_behavior(cx: &mut TestAppContext) {
    let text = (0..100)
        .map(|line| format!("result {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let model = cx.new(|_| Buffer::new(BufferModel::from_read_only_text(text.clone())));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();

    cx.update(|window, cx| {
        editor.update(cx, |editor, cx| {
            editor.select_reveal_and_focus(
                ByteRange {
                    start_byte_offset: 0,
                    end_byte_offset: 8,
                },
                window,
                cx,
            );
            let selection = editor.selected_text_range(false, window, cx).unwrap();
            assert_eq!(selection.range, 0..8);
            assert_eq!(
                editor.text_for_range(selection.range, &mut None, window, cx),
                Some("result 0".into())
            );

            editor.replace_text_in_range(None, "changed", window, cx);
        });
    });
    cx.simulate_event(ScrollEvent {
        position: cx.read(|cx| editor.read(cx).interaction_bounds().center()),
        delta: ScrollDelta::Lines(point(0., -5.)),
        ..Default::default()
    });
    settle(cx);

    cx.read(|cx| {
        let editor = editor.read(cx);
        assert_eq!(editor.model().read(cx).text(), text);
        assert!(editor.editor.read(cx).scroll_top() > 0.);
    });
}

/// Set `editor.gutter` to false in the scope of the view `view`.
fn hide_gutter_in(view: &str, cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut settings = ApplicationSettings::default();
        settings
            .0
            .set(
                crate::app::settings::EDITOR_GUTTER.key(),
                false.into(),
                SettingsScope {
                    view: Some(view.to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
        cx.set_global(settings);
    });
}

#[gpui::test]
fn views_share_model_state_and_keep_presentation_state_independent(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("one\ntwo\nthree")));
    hide_gutter_in("embedded", cx);
    let first = cx.new(|cx| EditorView::new(model.clone(), cx));
    let second = cx.new(|cx| {
        let mut view = EditorView::new(model.clone(), cx);
        view.set_settings_view(Some("embedded".into()), cx);
        view
    });

    let views = (first.clone(), second.clone());
    let first = cx.read(|cx| first.read(cx).editor().clone());
    let second = cx.read(|cx| second.read(cx).editor().clone());
    first.update(cx, |view, cx| {
        view.scroll_to_for_test(1.);
        view.place_for_test((0, 1), (1, 2), cx);
    });
    second.update(cx, |view, cx| {
        view.scroll_to_for_test(2.);
        view.place_for_test((2, 3), (2, 3), cx);
    });

    model.update(cx, |model, cx| {
        assert!(model.replace(0..0, "shared\n").unwrap());
        let revision = model.revision();
        model
            .replace_contributions(
                fixture_owner(),
                &[EditorContribution {
                    range: ByteRange {
                        start_byte_offset: 0,
                        end_byte_offset: 6,
                    },
                    decoration: Some(Decoration::new("warning", DecorationStyle::Wavy)),
                    gutter: Some(GutterMark::new("warning", GutterStyle::Dot)),
                    command: None,
                    change: None,
                    virtual_text: None,
                }],
                revision,
            )
            .unwrap();
        cx.notify();
    });
    settle(cx);

    cx.read(|cx| {
        let first = first.read(cx);
        let second = second.read(cx);

        assert_eq!(first.model, second.model);
        assert_eq!(first.text(cx), "shared\none\ntwo\nthree");
        assert_eq!(first.decorations().len(), 1);
        assert_eq!(first.decorations().len(), second.decorations().len());
        assert_eq!(first.gutter_markers().len(), second.gutter_markers().len());

        assert_eq!((first.caret().0, first.caret().1), (2, 2));
        assert_eq!((second.caret().0, second.caret().1), (3, 3));
        assert!(first.has_selection());
        assert!(!second.has_selection());
        assert_eq!(first.scroll_top(), 1.);
        assert_eq!(second.scroll_top(), 2.);
        let (first, second) = (views.0.read(cx), views.1.read(cx));
        assert!(first.shows_gutter(cx));
        assert!(!second.shows_gutter(cx));
        assert_ne!(first.focus, second.focus);
    });
}

#[gpui::test]
fn selection_tracks_a_deletion_from_another_view(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("0123456789")));
    let first = cx.new(|cx| Editor::new(model.clone(), crate::app::EDITOR_KEY_CONTEXT, cx));
    let second = cx.new(|cx| Editor::new(model.clone(), crate::app::EDITOR_KEY_CONTEXT, cx));

    second.update(cx, |view, cx| view.place_for_test((0, 4), (0, 7), cx));
    model.update(cx, |model, cx| {
        assert!(model.replace(1..2, "").unwrap());
        cx.notify();
    });
    settle(cx);

    cx.read(|cx| {
        let first = first.read(cx);
        let second = second.read(cx);
        assert_eq!(first.text(cx), "023456789");
        assert_eq!((second.anchor().0, second.anchor().1), (0, 3));
        assert_eq!((second.caret().0, second.caret().1), (0, 6));
        assert!(second.has_selection());
    });
}

/// `range` styled as `test_theme` styles capture `name`.
/// The text runs `view` paints `text`, line `line`'s content, with.
fn line_runs(
    view: &gpui::Entity<EditorView>,
    line: usize,
    text: &str,
    cx: &gpui::App,
) -> Vec<gpui::TextRun> {
    let view = view.read(cx);
    view.line_runs(view.editor.read(cx), line, text, cx)
}

fn span(range: std::ops::Range<usize>, name: &str) -> HighlightSpan {
    HighlightSpan {
        range,
        style: test_theme().highlight_style(Highlight::named(name)),
    }
}

/// Each run as `(len, color, underline color)`.
fn run_styles(runs: &[gpui::TextRun]) -> Vec<(usize, gpui::Hsla, Option<gpui::Hsla>)> {
    runs.iter()
        .map(|run| {
            let underline = run.underline.and_then(|underline| underline.color);
            (run.len, run.color, underline)
        })
        .collect()
}

/// A theme styling the captures these tests paint.
fn test_theme() -> Theme {
    let style = |hex: u32| HighlightStyle::color(Color::rgb(hex));
    Theme::new(
        Appearance::Dark,
        &std::collections::HashMap::new(),
        &native_color_definitions(),
        &[
            (
                "comment",
                HighlightStyle {
                    font_style: Some(FontStyle::Italic),
                    ..style(0x111111)
                },
            ),
            ("keyword", style(0x222222)),
            ("string", style(0x333333)),
            ("type", style(0x444444)),
            ("variable", style(0x555555)),
        ],
    )
}

#[test]
fn layered_runs_apply_layers_in_order_and_fill_gaps() {
    let theme = test_theme();
    let color = |name| theme.highlight_style(Highlight::named(name)).color.unwrap();
    let error = Some(theme.paint_color(color::ERROR));
    let fg = theme.paint_color(color::EDITOR_FOREGROUND);
    let text = "let x = \"é\";";
    let syntax = [
        span(0..3, "keyword"),
        span(4..5, "variable"),
        span(8..12, "string"),
    ];
    let semantic = [span(0..3, "type")];
    let decorations = [HighlightSpan {
        range: 6..11,
        style: theme.decoration_style(color::ERROR, DecorationStyle::Wavy, FontFace::default()),
    }];

    let runs = runs_for(
        text,
        &[&syntax, &semantic, &decorations],
        &theme,
        &test_font(),
    );
    assert_eq!(
        run_styles(&runs),
        [
            (3, color("type"), None),
            (1, fg, None),
            (1, color("variable"), None),
            (1, fg, None),
            (2, fg, error),
            (3, color("string"), error),
            (1, color("string"), None),
            (1, fg, None),
        ]
    );
    assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), text.len());
}

#[test]
fn layered_runs_merge_equal_styles_and_clip_to_the_line() {
    let theme = test_theme();
    let keyword = theme
        .highlight_style(Highlight::named("keyword"))
        .color
        .unwrap();
    let layer = [
        span(0..2, "keyword"),
        span(2..4, "keyword"),
        span(5..99, "keyword"),
    ];
    assert_eq!(
        run_styles(&runs_for("abcd e", &[&layer], &theme, &test_font())),
        [
            (4, keyword, None),
            (1, theme.paint_color(color::EDITOR_FOREGROUND), None),
            (1, keyword, None)
        ]
    );
    assert!(runs_for("", &[&layer], &theme, &test_font()).is_empty());
    assert_eq!(
        run_styles(&runs_for("plain", &[], &theme, &test_font())),
        [(5, theme.paint_color(color::EDITOR_FOREGROUND), None)]
    );

    let comment = [span(0..5, "comment")];
    let runs = runs_for("plain", &[&comment], &theme, &test_font());
    assert_eq!(runs[0].font.style, gpui::FontStyle::Italic);
}

#[gpui::test]
fn layered_runs_keep_tab_and_rtl_geometry(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("")));
    let (_, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    let theme = test_theme();
    cx.update(|window, _| {
        for text in ["\tfoo\tbar(baz)\t", "مرحبا بالعالم", "\tשלום world"] {
            let layer: Vec<HighlightSpan> = text
                .char_indices()
                .map(|(start, ch)| span(start..start + ch.len_utf8(), "string"))
                .collect();
            let plain = shape_editor_line(
                window,
                text.into(),
                px(14.),
                &runs_for(text, &[], &theme, &test_font()),
                4,
            );
            let layered = shape_editor_line(
                window,
                text.into(),
                px(14.),
                &runs_for(text, &[&layer], &theme, &test_font()),
                4,
            );
            assert_eq!(layered.width, plain.width, "{text:?}");
            for (index, _) in text.char_indices() {
                assert_eq!(
                    x_for_index_dir(&layered, index, text, 4),
                    x_for_index_dir(&plain, index, text, 4),
                    "{text:?} at {index}"
                );
            }
        }
    });
}

#[gpui::test]
fn overlapping_decorations_underline_with_the_most_severe(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("abcdefgh")));
    let editor = cx.new(|cx| EditorView::new(model.clone(), cx));
    let decoration = |range: std::ops::Range<usize>, token| EditorContribution {
        range: ByteRange {
            start_byte_offset: range.start,
            end_byte_offset: range.end,
        },
        decoration: Some(Decoration::new(token, DecorationStyle::Wavy)),
        gutter: None,
        command: None,
        change: None,
        virtual_text: None,
    };
    model.update(cx, |model, cx| {
        let revision = model.revision();
        model
            .replace_contributions(
                fixture_owner(),
                &[
                    decoration(0..4, "warning"),
                    decoration(1..3, "warning"),
                    decoration(2..6, "error"),
                ],
                revision,
            )
            .unwrap();
        cx.notify();
    });
    settle(cx);

    cx.read(|cx| {
        let theme = theme(cx);
        let underline = |key| Some(theme.paint_color(key));
        let fg = theme.paint_color(color::EDITOR_FOREGROUND);
        assert_eq!(
            run_styles(&line_runs(&editor, 0, "abcdefgh", cx)),
            [
                (2, fg, underline(color::WARNING)),
                (4, fg, underline(color::ERROR)),
                (2, fg, None),
            ]
        );
    });
}

#[gpui::test]
fn underline_styles_paint_as_separate_layers(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("abcdefgh")));
    let editor = cx.new(|cx| EditorView::new(model.clone(), cx));
    let decoration = |range: std::ops::Range<usize>, key, style| EditorContribution {
        range: ByteRange {
            start_byte_offset: range.start,
            end_byte_offset: range.end,
        },
        decoration: Some(Decoration::new(key, style)),
        gutter: None,
        command: None,
        change: None,
        virtual_text: None,
    };
    model.update(cx, |model, cx| {
        let revision = model.revision();
        model
            .replace_contributions(
                fixture_owner(),
                &[
                    decoration(0..4, "diff.add", DecorationStyle::Underline),
                    decoration(2..6, "diff.add", DecorationStyle::Wavy),
                    decoration(6..8, "diff.add", DecorationStyle::Background),
                    decoration(0..8, "diff.add", DecorationStyle::Line),
                ],
                revision,
            )
            .unwrap();
        cx.notify();
    });
    settle(cx);

    cx.read(|cx| {
        let color = Some(theme(cx).paint_color("diff.add"));
        let runs = line_runs(&editor, 0, "abcdefgh", cx);
        let underlines = runs
            .iter()
            .map(|run| {
                let underline = run.underline.map(|u| (u.color, u.wavy, u.thickness));
                (run.len, underline)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            underlines,
            [
                (2, Some((color, false, px(1.)))),
                (4, Some((color, true, px(1.5)))),
                (2, None),
            ]
        );
    });
}

#[gpui::test]
fn text_decorations_color_the_characters_in_their_font_face(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("abcdefgh")));
    let editor = cx.new(|cx| EditorView::new(model.clone(), cx));
    let decoration = |range: std::ops::Range<usize>, style, font| EditorContribution {
        range: ByteRange {
            start_byte_offset: range.start,
            end_byte_offset: range.end,
        },
        decoration: Some(Decoration {
            font,
            ..Decoration::new("diff.add", style)
        }),
        gutter: None,
        command: None,
        change: None,
        virtual_text: None,
    };
    let bold = FontFace {
        weight: Some(700),
        italic: false,
    };
    let italic = FontFace {
        weight: None,
        italic: true,
    };
    model.update(cx, |model, cx| {
        let revision = model.revision();
        model
            .replace_contributions(
                fixture_owner(),
                &[
                    decoration(0..3, DecorationStyle::Text, bold),
                    decoration(2..6, DecorationStyle::Underline, italic),
                ],
                revision,
            )
            .unwrap();
        cx.notify();
    });
    settle(cx);

    cx.read(|cx| {
        let theme = theme(cx);
        let (color, plain) = (
            theme.paint_color("diff.add"),
            theme.paint_color(color::EDITOR_FOREGROUND),
        );
        let (upright, slanted) = (gpui::FontStyle::Normal, gpui::FontStyle::Italic);
        let runs = line_runs(&editor, 0, "abcdefgh", cx)
            .iter()
            .map(|run| {
                (
                    run.len,
                    run.color,
                    run.font.weight,
                    run.font.style,
                    run.underline.is_some(),
                )
            })
            .collect::<Vec<_>>();
        // The underline's layer lays its slant over the text layer's weight.
        assert_eq!(
            runs,
            [
                (2, color, gpui::FontWeight::BOLD, upright, false),
                (1, color, gpui::FontWeight::BOLD, slanted, true),
                (3, plain, gpui::FontWeight::NORMAL, slanted, true),
                (2, plain, gpui::FontWeight::NORMAL, upright, false),
            ]
        );
    });
}

#[gpui::test]
fn the_gutter_reserves_its_lanes_beside_the_text(cx: &mut TestAppContext) {
    hide_gutter_in("embedded", cx);
    for show_gutter in [true, false] {
        let model = cx.new(|_| Buffer::new(BufferModel::from_text("abc")));
        let (editor, mut cx) = window_view(
            |_, cx| {
                let mut view = EditorView::new(model, cx);
                if !show_gutter {
                    view.set_settings_view(Some("embedded".into()), cx);
                }
                view
            },
            cx,
        );
        let cx = &mut cx;
        cx.refresh().unwrap();
        cx.update(|window, cx| {
            editor.update(cx, |view, cx| {
                let bounds = view.interaction_bounds();
                let text = view.text_bounds();
                let gutter = px(view.gutter.width);
                assert_eq!(gutter > px(16.), show_gutter);
                assert!(gutter > px(0.));
                assert_eq!(view.gutter_lane_at(bounds.origin).is_some(), show_gutter);
                assert_eq!(text.origin.x - bounds.origin.x, gutter);
                assert_eq!(text.size.width, bounds.size.width - gutter);
                let x = view.caret_x_at(1, window, cx);
                let y = bounds.origin.y + px(5.);
                let state = view.editor.read(cx);
                assert_eq!(
                    view.hit_test(state, point(text.origin.x + x, y), window, cx),
                    (0, 1)
                );
                assert_eq!(
                    view.hit_test(state, point(bounds.origin.x, y), window, cx),
                    (0, 0)
                );
            })
        });
    }
}

#[gpui::test]
fn syntax_highlights_paint_beneath_decorations(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("fn ab() {}\nlet c;")));
    let editor = cx.new(|cx| EditorView::new(model.clone(), cx));
    model.update(cx, |model, cx| {
        let highlights = "\"fn\" @keyword\n(function_item name: (identifier) @function)\n";
        let language = SyntaxLanguage::new("rust", highlights, "").unwrap();
        model.set_syntax(
            Some(SyntaxState::new(Arc::new(language), Arc::new(|_| None))),
            cx,
        );
        let warning = EditorContribution {
            range: ByteRange {
                start_byte_offset: 0,
                end_byte_offset: 5,
            },
            decoration: Some(Decoration::new("warning", DecorationStyle::Wavy)),
            gutter: None,
            command: None,
            change: None,
            virtual_text: None,
        };
        let revision = model.revision();
        model
            .replace_contributions(fixture_owner(), &[warning], revision)
            .unwrap();
        cx.notify();
    });
    settle(cx);

    let runs = |cx: &mut TestAppContext| {
        cx.read(|cx| {
            let view = editor.read(cx);
            let model = model.read(cx);
            view.cache_syntax(model, 0..model.line_count());
            run_styles(&view.line_runs(
                view.editor.read(cx),
                0,
                &model.read(model.line_range(0)),
                cx,
            ))
        })
    };
    let (keyword, function, warning, fg) = cx.read(|cx| {
        let theme = theme(cx);
        let color = |name| theme.highlight_style(Highlight::named(name)).color.unwrap();
        (
            color("keyword"),
            color("function"),
            Some(theme.paint_color(color::WARNING)),
            theme.paint_color(color::EDITOR_FOREGROUND),
        )
    });
    assert_eq!(
        runs(cx),
        [
            (2, keyword, warning),
            (1, fg, warning),
            (2, function, warning),
            (5, fg, None),
        ]
    );

    // An edit changes the syntax generation, so the cached visible range is
    // not reused for the new text. The anchored warning grows with it.
    model.update(cx, |model, cx| {
        model.replace(3..5, "abcd").unwrap();
        cx.notify();
    });
    settle(cx);
    assert_eq!(
        runs(cx),
        [
            (2, keyword, warning),
            (1, fg, warning),
            (4, function, warning),
            (5, fg, None),
        ]
    );
}

#[gpui::test]
fn caret_geometry_and_painting_share_one_syntax_query(cx: &mut TestAppContext) {
    let counts = TraceCounts::start();
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("fn f() {}\n".repeat(200))));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model.clone(), cx), cx);
    let cx = &mut cx;
    model.update(cx, |model, cx| {
        // A reparse that overruns the foreground budget on a slow machine
        // finishes in the background and queries again.
        model.set_syntax_budget(std::time::Duration::from_secs(60));
        let language = SyntaxLanguage::new("rust", "\"fn\" @keyword\n", "").unwrap();
        model.set_syntax(
            Some(SyntaxState::new(Arc::new(language), Arc::new(|_| None))),
            cx,
        );
    });
    settle(cx);
    let buffer = cx.read(|cx| model.read(cx).instance_id());
    let queries = || counts.count_with("syntax query", "buffer", buffer);

    // An edit invalidates the cache; caret geometry before the next paint
    // queries the visible lines, and painting reuses that query.
    let before = queries();
    cx.update(|window, cx| {
        model.update(cx, |model, cx| {
            model.replace(0..0, "// ").unwrap();
            cx.notify();
        });
        let view = editor.read(cx);
        view.caret_x(view.editor.read(cx), window, cx);
    });
    cx.refresh().unwrap();
    settle(cx);
    assert_eq!(queries(), before + 1);

    // Scrolling by a line stays within the overscan.
    let state = cx.read(|cx| editor.read(cx).editor().clone());
    state.update(cx, |state, cx| {
        let top = state.scroll_top();
        state.scroll_to_for_test(top + 1.);
        cx.notify();
    });
    settle(cx);
    assert_eq!(queries(), before + 1);
}

#[gpui::test]
fn the_caret_blinks_while_focused_and_shows_again_after_typing(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("")));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model.clone(), cx), cx);
    let cx = &mut cx;
    let visible =
        |cx: &mut gpui::VisualTestContext| cx.read(|cx| editor.read(cx).caret_blink.visible);
    let blinking =
        |cx: &mut gpui::VisualTestContext| cx.read(|cx| editor.read(cx).caret_blink.key.is_some());
    cx.update(|window, cx| {
        let focus = editor.read(cx).focus.clone();
        focus.focus(window, cx);
    });
    settle(cx);
    assert!(visible(cx));
    advance(cx, super::CARET_BLINK_INTERVAL);
    assert!(!visible(cx));

    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            view.replace_text_in_range(None, "a", window, cx)
        });
    });
    settle(cx);
    assert!(visible(cx));
    advance(cx, super::CARET_BLINK_INTERVAL);
    assert!(!visible(cx));
    advance(cx, super::CARET_BLINK_INTERVAL);
    assert!(visible(cx));

    cx.update(|window, cx| window.blur(cx));
    settle(cx);
    assert!(!blinking(cx));
}

type Position = (usize, usize);

mod blocks;
mod gaps;
mod gutter;
mod indentation;
mod inline_text;
mod popovers;
mod rulers;
mod wrap;
mod zones;

fn press(
    view: &mut EditorView,
    at: gpui::Point<gpui::Pixels>,
    clicks: usize,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<EditorView>,
) {
    view.on_mouse_down(
        &MouseDownEvent {
            position: at,
            modifiers: Modifiers::default(),
            button: MouseButton::Left,
            click_count: clicks,
            first_mouse: false,
        },
        window,
        cx,
    );
}

fn drag(
    view: &mut EditorView,
    to: gpui::Point<gpui::Pixels>,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<EditorView>,
) {
    view.on_mouse_move(
        &MouseMoveEvent {
            position: to,
            modifiers: Modifiers::default(),
            pressed_button: Some(MouseButton::Left),
        },
        window,
        cx,
    );
}

fn selection(view: &EditorView, cx: &gpui::App) -> (Position, Position) {
    let editor = view.editor.read(cx);
    (
        (editor.anchor().0, editor.anchor().1),
        (editor.caret().0, editor.caret().1),
    )
}

#[gpui::test]
fn dragging_after_a_double_or_triple_click_extends_by_words_or_lines(cx: &mut TestAppContext) {
    let model = cx.new(|_| {
        Buffer::new(BufferModel::from_text(
            "alpha beta gamma\nsecond line\nthird",
        ))
    });
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            let [beta, gamma, alpha, inside, second, third, first] =
                [(0, 7), (0, 13), (0, 2), (0, 8), (1, 3), (2, 1), (0, 4)].map(|(line, col)| {
                    view.editor.update(cx, |editor, cx| {
                        editor.place_for_test((line, col), (line, col), cx)
                    });
                    point(
                        view.text_bounds().origin.x
                            + view.caret_x(view.editor.read(cx), window, cx),
                        view.bounds.origin.y + px(5. + view.metrics.line_height * line as f32),
                    )
                });

            // Words: forward to the end of the hovered word, back to the start
            // of one before, keeping "beta" selected.
            press(view, beta, 2, window, cx);
            assert_eq!(selection(view, cx), ((0, 6), (0, 10)));
            drag(view, gamma, window, cx);
            assert_eq!(selection(view, cx), ((0, 6), (0, 16)));
            drag(view, alpha, window, cx);
            assert_eq!(selection(view, cx), ((0, 10), (0, 0)));
            drag(view, inside, window, cx);
            assert_eq!(selection(view, cx), ((0, 6), (0, 10)));

            // Lines: whole lines in both directions from the clicked one.
            press(view, second, 3, window, cx);
            assert_eq!(selection(view, cx), ((1, 0), (2, 0)));
            drag(view, third, window, cx);
            assert_eq!(selection(view, cx), ((1, 0), (2, 5)));
            drag(view, first, window, cx);
            assert_eq!(selection(view, cx), ((2, 0), (0, 0)));

            // A single click drags by characters again.
            press(view, beta, 1, window, cx);
            drag(view, gamma, window, cx);
            assert_eq!(selection(view, cx), ((0, 7), (0, 13)));
        })
    });
}

#[gpui::test]
fn double_click_and_word_movement_stop_at_separators(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("a.some_thing(x)  end")));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            let [inside, paren] = [5, 12].map(|col| {
                point(
                    view.text_bounds().origin.x + view.caret_x_at(col, window, cx),
                    view.bounds.origin.y + px(5.),
                )
            });
            press(view, inside, 2, window, cx);
            assert_eq!(selection(view, cx), ((0, 2), (0, 12)));
            press(view, paren, 2, window, cx);
            assert_eq!(selection(view, cx), ((0, 12), (0, 13)));

            let editor = view.editor.clone();
            let mut run = |command| {
                editor.update(cx, |editor, cx| {
                    editor.execute_editing_command(command, cx);
                    editor.caret().1
                })
            };
            run("editor.move-document-start");
            let stops = (0..7)
                .map(|_| run("editor.move-word-right"))
                .collect::<Vec<_>>();
            assert_eq!(stops, [1, 2, 12, 13, 14, 15, 20]);
            let stops = (0..7)
                .map(|_| run("editor.move-word-left"))
                .collect::<Vec<_>>();
            assert_eq!(stops, [17, 14, 13, 12, 2, 1, 0]);
        })
    });
}

#[gpui::test]
fn reset_state_starts_over_on_the_same_buffer(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let text = (0..20)
        .map(|line| format!("line {line}\n"))
        .collect::<String>()
        .trim_end()
        .to_owned();
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let editor = cx.new(|cx| Editor::new(model.clone(), crate::app::EDITOR_KEY_CONTEXT, cx));
    let owner = ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1));
    editor.update(cx, |editor, cx| {
        editor.set_key_context(owner, "vim.normal", true);
        editor.lay_out_for_test(5., 100, cx);
        assert!(editor.fold(2..5, cx));
        editor.set_selection(10, 15, Reveal::Nearest, cx);
        editor.scroll_by_rows(5, cx);
        assert_eq!(editor.folds().len(), 1);
        assert_ne!(editor.viewport().0, 0);
    });

    editor.update(cx, |editor, cx| editor.reset_state(cx));
    cx.read(|cx| {
        let editor = editor.read(cx);
        assert!(editor.folds().is_empty(), "folds do not survive a reset");
        assert_eq!(editor.selection(cx), (0, 0), "selection starts over");
        assert_eq!(editor.viewport().0, 0, "scroll starts over");
        assert_eq!(
            editor.key_contexts(),
            ["vim.normal"],
            "lifecycle presentation stays with the extension"
        );
        assert_eq!(editor.model(), &model, "the buffer entity is kept");
    });
}

fn test_font() -> gpui::Font {
    crate::app::typography::font(&Default::default())
}

fn link_modifiers() -> Modifiers {
    Modifiers {
        platform: cfg!(target_os = "macos"),
        control: !cfg!(target_os = "macos"),
        ..Modifiers::default()
    }
}

#[gpui::test]
fn link_modifier_click_opens_a_url_and_a_plain_click_places_the_caret(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("see https://example.test/a now")));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            let sink = opened.clone();
            view.open_link = std::rc::Rc::new(move |uri, _| sink.borrow_mut().push(uri.to_owned()));
            let position = |view: &mut EditorView, col, cx: &mut gpui::Context<EditorView>| {
                point(
                    view.text_bounds().origin.x + view.caret_x_at(col, window, cx),
                    view.bounds.origin.y + px(5.),
                )
            };
            let on_url = position(view, 10, cx);
            let off_url = position(view, 1, cx);
            let click = |view: &mut EditorView,
                         position,
                         modifiers,
                         window: &mut gpui::Window,
                         cx: &mut gpui::Context<EditorView>| {
                view.on_mouse_down(
                    &MouseDownEvent {
                        position,
                        modifiers,
                        button: MouseButton::Left,
                        click_count: 1,
                        first_mouse: false,
                    },
                    window,
                    cx,
                );
            };
            view.on_mouse_move(
                &MouseMoveEvent {
                    position: on_url,
                    modifiers: link_modifiers(),
                    pressed_button: None,
                },
                window,
                cx,
            );
            assert_eq!(
                view.link_hover.as_ref().map(|hover| hover.range.clone()),
                Some(4..26)
            );
            view.on_mouse_move(
                &MouseMoveEvent {
                    position: on_url,
                    modifiers: Modifiers::default(),
                    pressed_button: None,
                },
                window,
                cx,
            );
            assert!(view.link_hover.is_none());

            click(view, on_url, Modifiers::default(), window, cx);
            assert!(opened.borrow().is_empty());
            assert_eq!(view.editor.read(cx).caret(), (0, 10));
            click(view, off_url, link_modifiers(), window, cx);
            assert!(opened.borrow().is_empty());
            assert_eq!(view.editor.read(cx).caret(), (0, 1));
            click(view, on_url, link_modifiers(), window, cx);
            assert_eq!(*opened.borrow(), ["https://example.test/a"]);
            assert_eq!(view.editor.read(cx).caret(), (0, 1));
        });
    });
}

type OpenedFiles = std::rc::Rc<std::cell::RefCell<Vec<(String, Option<u32>, Option<u32>)>>>;

/// A view of `text` whose file links resolve through the local file system,
/// recording the files it opens.
fn file_link_editor(
    text: &str,
    cx: &mut TestAppContext,
) -> (
    gpui::Entity<EditorView>,
    gpui::VisualTestContext,
    OpenedFiles,
) {
    cx.update(|cx| {
        cx.background_executor().allow_parking();
        let mut filesystems = knot_model::filesystem::FileSystemProviderRegistry::default();
        filesystems
            .register(
                "file",
                Arc::new(knot_model::filesystem::LocalFileSystemProvider::unrestricted()),
            )
            .unwrap();
        cx.set_global(crate::app::product::ApplicationFileSystems(Arc::new(
            filesystems,
        )));
    });
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let (editor, mut visual) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut visual;
    cx.refresh().unwrap();
    let opened = OpenedFiles::default();
    editor.update(cx, |view, _| {
        let sink = opened.clone();
        view.open_files = std::rc::Rc::new(move |_, locations, _, _| {
            for location in locations {
                sink.borrow_mut()
                    .push((location.uri.to_string(), location.line, location.column));
            }
        });
    });
    (editor, visual, opened)
}

/// Where the pointer is over column `col` of the first line.
fn first_line_point(
    editor: &gpui::Entity<EditorView>,
    col: usize,
    cx: &mut gpui::VisualTestContext,
) -> gpui::Point<gpui::Pixels> {
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            point(
                view.text_bounds().origin.x + view.caret_x_at(col, window, cx),
                view.bounds.origin.y + px(5.),
            )
        })
    })
}

fn hover(
    editor: &gpui::Entity<EditorView>,
    position: gpui::Point<gpui::Pixels>,
    cx: &mut gpui::VisualTestContext,
) {
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            view.on_mouse_move(
                &MouseMoveEvent {
                    position,
                    modifiers: link_modifiers(),
                    pressed_button: None,
                },
                window,
                cx,
            )
        })
    });
}

/// Waits for the hovered file location to resolve.
fn wait_resolved(editor: &gpui::Entity<EditorView>, cx: &mut gpui::VisualTestContext) {
    wait_until(cx, |cx| {
        cx.read(|cx| {
            editor
                .read(cx)
                .file_hover
                .as_ref()
                .is_some_and(|hover| hover.locations.is_some())
        })
    });
}

#[gpui::test]
fn link_modifier_hover_underlines_existing_files_and_click_opens_them(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("main.rs");
    std::fs::write(&file, "fn main() {}\n").unwrap();
    let missing = directory.path().join("missing.rs");
    let found = format!("{}:3:5", file.display());
    let text = format!("{found} and {}:7", missing.display());
    let (editor, mut cx, opened) = file_link_editor(&text, cx);
    let cx = &mut cx;
    let on_file = first_line_point(&editor, 2, cx);
    let on_missing = first_line_point(&editor, found.len() + 7, cx);

    hover(&editor, on_file, cx);
    cx.read(|cx| assert!(editor.read(cx).link_hover.is_none(), "not resolved yet"));
    wait_resolved(&editor, cx);
    cx.read(|cx| {
        assert_eq!(
            editor
                .read(cx)
                .link_hover
                .as_ref()
                .map(|hover| hover.range.clone()),
            Some(0..found.len())
        )
    });
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            let caret = view.editor.read(cx).caret();
            view.on_mouse_down(
                &MouseDownEvent {
                    position: on_file,
                    modifiers: link_modifiers(),
                    button: MouseButton::Left,
                    click_count: 1,
                    first_mouse: false,
                },
                window,
                cx,
            );
            assert_eq!(view.editor.read(cx).caret(), caret, "the caret stays");
        })
    });
    let uri = url::Url::from_file_path(&file).unwrap().to_string();
    assert_eq!(*opened.borrow(), [(uri, Some(3), Some(5))]);

    // A location naming no file stays plain text.
    hover(&editor, on_missing, cx);
    wait_resolved(&editor, cx);
    cx.read(|cx| assert!(editor.read(cx).link_hover.is_none()));
}

#[gpui::test]
fn an_edit_drops_the_file_link_resolved_for_the_old_text(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("main.rs");
    std::fs::write(&file, "").unwrap();
    let text = format!("{}:3", file.display());
    let (editor, mut cx, _) = file_link_editor(&text, cx);
    let cx = &mut cx;
    let model = cx.read(|cx| editor.read(cx).model.clone());
    let on_file = first_line_point(&editor, 2, cx);
    hover(&editor, on_file, cx);
    let (line, revision, link) = cx.read(|cx| {
        let hover = editor.read(cx).file_hover.as_ref().unwrap();
        (hover.line, hover.revision, hover.link.clone())
    });

    model.update(cx, |model, cx| {
        let end = model.len();
        model.replace(end..end, " ").unwrap();
        cx.notify();
    });
    settle(cx);
    cx.read(|cx| assert!(editor.read(cx).file_hover.is_none()));

    // A resolution finished for the old text changes nothing.
    let location = crate::app::terminal::links::FileLocation {
        uri: knot_model::resource::ResourceUri::parse("file:///tmp/main.rs").unwrap(),
        line: Some(3),
        column: None,
    };
    editor.update(cx, |view, cx| {
        view.file_hover = Some(super::view::FileHover {
            line,
            revision,
            link: link.clone(),
            locations: None,
            _task: gpui::Task::ready(()),
        });
        view.finish_file_hover(line, revision, &link, vec![location], cx);
        assert!(view.link_hover.is_none());
    });

    // Hovering again resolves against the new text.
    hover(&editor, on_file, cx);
    wait_resolved(&editor, cx);
    cx.read(|cx| {
        let view = editor.read(cx);
        assert_ne!(view.file_hover.as_ref().unwrap().revision, revision);
        assert!(view.link_hover.is_some());
    });
}

/// Puts the caret at column `col` of the first line and follows the link
/// there; false when there is none.
fn follow_at_caret(
    editor: &gpui::Entity<EditorView>,
    col: usize,
    external: bool,
    cx: &mut gpui::VisualTestContext,
) -> bool {
    let at = first_line_point(editor, col, cx);
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            view.on_mouse_down(
                &MouseDownEvent {
                    position: at,
                    modifiers: Modifiers::default(),
                    button: MouseButton::Left,
                    click_count: 1,
                    first_mouse: false,
                },
                window,
                cx,
            );
            view.open_link_at_caret(external, window, cx)
        })
    })
}

#[gpui::test]
fn caret_commands_follow_the_url_or_file_under_the_caret(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("main.rs");
    std::fs::write(&file, "").unwrap();
    let missing = directory.path().join("missing.rs");
    let found = format!("{}:3:5", file.display());
    let text = format!("https://example.test/a {found} {}:7", missing.display());
    let (editor, mut cx, opened) = file_link_editor(&text, cx);
    let cx = &mut cx;
    let urls = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let external = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    cx.update(|_, cx| {
        let sink = external.clone();
        cx.set_global(crate::app::link_open::ExternalOpener(std::rc::Rc::new(
            move |url, _| sink.borrow_mut().push(url.to_owned()),
        )));
    });
    editor.update(cx, |view, _| {
        let sink = urls.clone();
        view.open_link = std::rc::Rc::new(move |uri, _| sink.borrow_mut().push(uri.to_owned()));
    });
    let file_col = 24 + 3;
    let missing_col = 24 + found.len() + 4;

    assert!(follow_at_caret(&editor, 3, false, cx));
    assert!(follow_at_caret(&editor, 3, true, cx));
    assert_eq!(*urls.borrow(), ["https://example.test/a"]);
    assert_eq!(*external.borrow(), ["https://example.test/a"]);

    assert!(follow_at_caret(&editor, file_col, false, cx));
    let uri = url::Url::from_file_path(&file).unwrap().to_string();
    wait_until_eq(
        cx,
        |_| opened.borrow().clone(),
        [(uri.clone(), Some(3), Some(5))],
    );

    assert!(follow_at_caret(&editor, file_col, true, cx));
    wait_until_eq(
        cx,
        |_| external.borrow().clone(),
        ["https://example.test/a".to_owned(), uri],
    );

    // A location naming no file, and plain text, do nothing.
    assert!(follow_at_caret(&editor, missing_col, false, cx));
    settle(cx);
    // A negative check: a location that names no file reports nothing once its
    // lookup ends, so give a wrong open time to happen.
    std::thread::sleep(std::time::Duration::from_millis(100));
    settle(cx);
    assert_eq!(opened.borrow().len(), 1);
    assert_eq!(external.borrow().len(), 2);
}

#[gpui::test]
fn dragging_a_scrollbar_thumb_scrolls_its_axis(cx: &mut TestAppContext) {
    let text = (0..300)
        .map(|n| format!("{n} {}", "x".repeat(400)))
        .collect::<Vec<_>>()
        .join("\n");
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    cx.refresh().unwrap();
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            let bar = |view: &EditorView, axis| {
                let bar = view.scrollbars.bar(axis);
                (bar.bounds, bar.scroll)
            };
            let drag = |view: &mut EditorView,
                        from: gpui::Point<gpui::Pixels>,
                        to: gpui::Point<gpui::Pixels>,
                        cx: &mut gpui::Context<EditorView>,
                        window: &mut gpui::Window| {
                view.on_mouse_down(
                    &MouseDownEvent {
                        position: from,
                        modifiers: Modifiers::default(),
                        button: MouseButton::Left,
                        click_count: 1,
                        first_mouse: false,
                    },
                    window,
                    cx,
                );
                view.on_mouse_move(
                    &MouseMoveEvent {
                        position: to,
                        modifiers: Modifiers::default(),
                        pressed_button: Some(MouseButton::Left),
                    },
                    window,
                    cx,
                );
            };

            // Grab the horizontal thumb at its middle and drag it far right.
            let (text, _) = bar(view, Axis::Horizontal);
            let grab = point(
                text.origin.x + px(10.),
                text.origin.y + text.size.height - px(6.),
            );
            drag(view, grab, grab + point(px(100_000.), px(0.)), cx, window);
            let limit = view.max_line_width + 2. - f32::from(text.size.width);
            assert_eq!(view.editor.read(cx).scroll_x(), limit);
            assert_eq!(view.editor.read(cx).scroll_top(), 0.);
            assert!(view.scrollbars.dragging());
            assert!(
                view.editor.read(cx).caret() == (0, 0),
                "a drag never moves the caret"
            );

            // Vertical, from the right edge, to the bottom and back.
            let (pane, scroll) = bar(view, Axis::Vertical);
            let grab = point(
                pane.origin.x + pane.size.width - px(6.),
                pane.origin.y + px(5.),
            );
            view.scrollbars.release();
            drag(view, grab, grab + point(px(0.), px(100_000.)), cx, window);
            let editor = view.editor.read(cx);
            assert_eq!(
                editor.scroll_top() * view.metrics.line_height,
                scroll.total - scroll.visible
            );
            assert_eq!(editor.scroll_x(), limit);
            drag(view, grab, grab, cx, window);
            assert_eq!(view.editor.read(cx).scroll_top(), 0.);

            // The bar shows stronger under the pointer, and not away from it.
            let hover = |view: &mut EditorView,
                         position,
                         cx: &mut gpui::Context<EditorView>,
                         window: &mut gpui::Window| {
                view.scrollbars.release();
                view.on_mouse_move(
                    &MouseMoveEvent {
                        position,
                        modifiers: Modifiers::default(),
                        pressed_button: None,
                    },
                    window,
                    cx,
                );
                view.scrollbars.hovered()
            };
            assert_eq!(hover(view, grab, cx, window), Some(Axis::Vertical));
            assert_eq!(hover(view, pane.center(), cx, window), None);
        });
    });
}

#[gpui::test]
fn typing_traces_the_key_then_a_paint_of_the_new_revision(cx: &mut TestAppContext) {
    use std::sync::{Arc, Mutex};
    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Captured {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    knot_model::perf::testing::keep_callsites_visible_to_scoped_subscribers();
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("abc")));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let captured = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer({
            let captured = captured.clone();
            move || captured.clone()
        })
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        cx.update(|window, cx| {
            editor.update(cx, |view, cx| {
                view.replace_text_in_range(None, "x", window, cx)
            })
        });
        cx.refresh().unwrap();
    });
    let revision = cx.read(|cx| model.read(cx).revision());
    let log = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    let key = log.find("key").expect(&log);
    let paint = log.find(&format!("revision={revision} ")).expect(&log);
    assert!(log.contains("source=\"insert_text\""), "{log}");
    assert!(key < paint, "{log}");
}
