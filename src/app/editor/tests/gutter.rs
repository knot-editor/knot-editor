use crate::app::driver::window_view;
use crate::test_support::settle;
use knot_model::buffer::fixture_owner;
use std::{cell::RefCell, rc::Rc};

use gpui::{
    AppContext, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point,
    TestAppContext, VisualTestContext, point, px,
};

use super::super::{
    Buffer, BufferModel, EditorContributionAction, EditorView, GutterLayout, gutter::GutterLane,
};
use crate::app::settings::{
    ApplicationSettings, EDITOR_FOLDING, EDITOR_LINE_NUMBERS, EDITOR_SHOW_FOLDING_CONTROLS,
    Folding, LineNumbers, SettingsScope,
};
use knot_model::editor::Annotation;
use knot_protocol::{ByteRange, EditorContribution, GutterMark, GutterStyle};
use knot_protocol::{ExtensionId, ExtensionKey, ExtensionLifecycleId};

fn set_line_numbers(cx: &mut VisualTestContext, value: &str, view: Option<&str>) {
    cx.update(|_, cx| {
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(
                EDITOR_LINE_NUMBERS.key(),
                value.into(),
                SettingsScope {
                    language: None,
                    view: view.map(Into::into),
                    document: None,
                    path: None,
                    resource: None,
                },
            )
            .unwrap();
    });
    settle(cx);
}

fn gutter(cx: &mut VisualTestContext, editor: &Entity<EditorView>) -> GutterLayout {
    cx.read(|cx| editor.read(cx).gutter)
}

#[gpui::test]
fn line_numbers_follow_the_setting_for_the_view(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("a\nb\nc")));
    let (editor_view, mut cx) = window_view(|_, cx| EditorView::new(model.clone(), cx), cx);
    let cx = &mut cx;
    settle(cx);
    let on = gutter(cx, &editor_view);
    assert_eq!(on.line_numbers, LineNumbers::On);

    // A value scoped to another view leaves this one alone.
    set_line_numbers(cx, "off", Some("example.frame"));
    assert_eq!(gutter(cx, &editor_view), on);

    set_line_numbers(cx, "off", Some("editor"));
    let off = gutter(cx, &editor_view);
    assert_eq!(off.line_numbers, LineNumbers::Off);
    assert!(off.width < on.width);
    cx.read(|cx| {
        let view = editor_view.read(cx);
        let bounds = view.interaction_bounds();
        assert_eq!(view.text_bounds().origin.x - bounds.origin.x, px(off.width));
    });

    set_line_numbers(cx, "relative", Some("editor"));
    let relative = gutter(cx, &editor_view);
    assert_eq!(relative.line_numbers, LineNumbers::Relative);
    assert_eq!(relative.width, on.width);

    // Unknown text numbers lines as "on" does.
    set_line_numbers(cx, "sometimes", Some("editor"));
    assert_eq!(gutter(cx, &editor_view), on);
}

#[gpui::test]
fn the_number_lane_widens_with_the_line_count(cx: &mut TestAppContext) {
    let text = "x\n".repeat(98);
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text.as_str())));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model.clone(), cx), cx);
    let cx = &mut cx;
    settle(cx);
    let two_digits = gutter(cx, &editor);
    assert_eq!(cx.read(|cx| model.read(cx).line_count()), 99);

    model.update(cx, |model, cx| {
        let end = model.len();
        model.replace(end..end, "\n").unwrap();
        cx.notify();
    });
    settle(cx);
    let three_digits = gutter(cx, &editor);
    assert!(three_digits.width > two_digits.width);
    assert!(
        (three_digits.width
            - two_digits.width
            - (three_digits.numbers_end - two_digits.numbers_end))
            .abs()
            < 1e-3
    );
}

#[gpui::test]
fn numbers_and_the_line_highlight_follow_the_cursor(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("a\nb\nc\nd\ne")));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model.clone(), cx), cx);
    let cx = &mut cx;
    settle(cx);
    cx.update(|_, cx| {
        editor
            .read(cx)
            .editor()
            .clone()
            .update(cx, |editor, cx| editor.place_for_test((2, 0), (2, 0), cx))
    });
    let numbers = |cx: &mut VisualTestContext| {
        cx.read(|cx| {
            let view = editor.read(cx);
            view.gutter_numbers(view.editor().read(cx), 0..5)
        })
    };
    let highlighted = |cx: &mut VisualTestContext| {
        cx.read(|cx| editor.read(cx).editor().read(cx).highlighted_line())
    };
    assert_eq!(
        numbers(cx),
        [
            (0, 1, false),
            (1, 2, false),
            (2, 3, true),
            (3, 4, false),
            (4, 5, false)
        ]
    );
    assert_eq!(highlighted(cx), Some(2));

    set_line_numbers(cx, "relative", None);
    assert_eq!(
        numbers(cx),
        [
            (0, 2, false),
            (1, 1, false),
            (2, 3, true),
            (3, 1, false),
            (4, 2, false)
        ]
    );

    // A selection hides the line highlight but keeps the active number.
    cx.update(|_, cx| {
        editor.read(cx).editor().clone().update(cx, |editor, cx| {
            let caret = editor.caret();
            editor.place_for_test((1, 0), caret, cx)
        })
    });
    assert_eq!(highlighted(cx), None);
    assert!(numbers(cx).contains(&(2, 3, true)));

    set_line_numbers(cx, "off", None);
    assert!(numbers(cx).is_empty());
}

/// Where a click in `lane` lands on `line`.
fn lane_point(
    cx: &mut VisualTestContext,
    editor: &Entity<EditorView>,
    lane: GutterLane,
    line: usize,
) -> Point<Pixels> {
    cx.read(|cx| {
        let view = editor.read(cx);
        let bounds = view.interaction_bounds();
        let x = match lane {
            GutterLane::Markers => 4.,
            GutterLane::Annotations => view.gutter.markers_width + 2.,
            GutterLane::Numbers => view.gutter.annotations_end + 2.,
            GutterLane::Bars => view.gutter.bars_start + 2.,
            GutterLane::Folds => view.gutter.folds_start + 2.,
        };
        point(
            bounds.origin.x + px(x),
            bounds.origin.y + px(line as f32 * view.metrics.line_height + 5.),
        )
    })
}

fn press(
    cx: &mut VisualTestContext,
    editor: &Entity<EditorView>,
    position: Point<Pixels>,
    shift: bool,
) -> Option<std::ops::Range<usize>> {
    press_with(
        cx,
        editor,
        position,
        Modifiers {
            shift,
            ..Modifiers::default()
        },
    )
}

fn press_with(
    cx: &mut VisualTestContext,
    editor: &Entity<EditorView>,
    position: Point<Pixels>,
    modifiers: Modifiers,
) -> Option<std::ops::Range<usize>> {
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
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
            view.editor().read(cx).selected_byte_range(cx)
        })
    })
}

fn drag_to(
    cx: &mut VisualTestContext,
    editor: &Entity<EditorView>,
    position: Point<Pixels>,
) -> Option<std::ops::Range<usize>> {
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            view.on_mouse_move(
                &MouseMoveEvent {
                    position,
                    modifiers: Modifiers::default(),
                    pressed_button: Some(MouseButton::Left),
                },
                window,
                cx,
            );
            view.editor().read(cx).selected_byte_range(cx)
        })
    })
}

#[gpui::test]
fn line_numbers_select_whole_lines(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("one\ntwo\nthree")));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let number =
        |cx: &mut VisualTestContext, line| lane_point(cx, &editor, GutterLane::Numbers, line);

    // A click selects the line with its line break, or to the end of text.
    let at = number(cx, 1);
    assert_eq!(press(cx, &editor, at, false), Some(4..8));
    let at = number(cx, 2);
    assert_eq!(press(cx, &editor, at, false), Some(8..13));

    // Shift extends from the selection's anchor by lines.
    let at = number(cx, 0);
    assert_eq!(press(cx, &editor, at, false), Some(0..4));
    let at = number(cx, 2);
    assert_eq!(press(cx, &editor, at, true), Some(0..13));

    // A drag extends by whole lines either way and keeps the clicked line.
    let at = number(cx, 1);
    assert_eq!(press(cx, &editor, at, false), Some(4..8));
    let at = number(cx, 2);
    assert_eq!(drag_to(cx, &editor, at), Some(4..13));
    let at = number(cx, 0);
    assert_eq!(drag_to(cx, &editor, at), Some(0..8));
}

#[gpui::test]
fn the_marker_lane_runs_the_top_marker_command_and_selects_nothing(cx: &mut TestAppContext) {
    let model = cx.new(|_| {
        let mut model = BufferModel::from_text("one\ntwo\nthree");
        let marker = |start, key: &str, command: Option<&str>| EditorContribution {
            range: ByteRange {
                start_byte_offset: start,
                end_byte_offset: start + 1,
            },
            decoration: None,
            gutter: Some(GutterMark::new(key, GutterStyle::Dot)),
            command: command.map(Into::into),
            change: None,
            virtual_text: None,
        };
        model
            .replace_contributions(
                fixture_owner(),
                &[
                    marker(0, "error", Some("fixture.error")),
                    marker(1, "info", Some("fixture.info")),
                    marker(4, "warning", None),
                ],
                0,
            )
            .unwrap();
        Buffer::new(model)
    });
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let commands = Rc::new(RefCell::new(Vec::new()));
    let seen = commands.clone();
    cx.update(|_, cx| {
        cx.subscribe(&editor, move |_, action: &EditorContributionAction, _| {
            seen.borrow_mut().push(action.command.name.clone());
        })
        .detach();
    });

    let at = lane_point(cx, &editor, GutterLane::Markers, 0);
    assert_eq!(press(cx, &editor, at, false), None);
    settle(cx);
    assert_eq!(*commands.borrow(), ["fixture.error"]);

    // A marker without a command, or no marker, leaves the selection alone.
    let at = lane_point(cx, &editor, GutterLane::Numbers, 2);
    assert_eq!(press(cx, &editor, at, false), Some(8..13));
    for line in [1, 2] {
        let at = lane_point(cx, &editor, GutterLane::Markers, line);
        assert_eq!(press(cx, &editor, at, false), Some(8..13));
        let at = lane_point(cx, &editor, GutterLane::Numbers, 0);
        assert_eq!(drag_to(cx, &editor, at), Some(8..13));
    }
    assert_eq!(commands.borrow().len(), 1);
}

fn set_setting(cx: &mut VisualTestContext, key: &str, value: serde_json::Value) {
    cx.update(|_, cx| {
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(key, value, SettingsScope::default())
            .unwrap();
    });
    settle(cx);
}

const NESTED: &str = "a\n  b\n    c\n      d\n    e\n  f\ng";

#[gpui::test]
fn the_fold_lane_toggles_folds(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(NESTED)));
    let (view, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let folds = |cx: &mut VisualTestContext| cx.read(|cx| view.read(cx).editor().read(cx).folds());
    let chevron = |cx: &mut VisualTestContext, line| lane_point(cx, &view, GutterLane::Folds, line);
    let click = |cx: &mut VisualTestContext, line, alt| {
        let at = chevron(cx, line);
        press_with(
            cx,
            &view,
            at,
            Modifiers {
                alt,
                ..Modifiers::default()
            },
        );
        cx.refresh().unwrap();
    };

    // A click collapses the region on the line, a second one expands it, and
    // neither selects text.
    click(cx, 0, false);
    assert_eq!(folds(cx), vec![0..6]);
    cx.read(|cx| {
        assert!(
            view.read(cx)
                .editor()
                .read(cx)
                .selected_byte_range(cx)
                .is_none()
        )
    });
    click(cx, 0, false);
    assert!(folds(cx).is_empty());

    // Alt-click collapses the nested regions too, and expands them again.
    click(cx, 0, true);
    assert_eq!(folds(cx), [0..6, 1..5, 2..4]);
    click(cx, 0, true);
    assert!(folds(cx).is_empty());

    // A line that starts no region does nothing.
    click(cx, 3, false);
    assert!(folds(cx).is_empty());

    // The placeholder of a collapsed fold expands it.
    click(cx, 1, false);
    assert_eq!(folds(cx), vec![1..5]);
    let (bounds, line) = cx.read(|cx| view.read(cx).fold_placeholders[0]);
    assert_eq!(line, 1);
    press(cx, &view, bounds.center(), false);
    assert!(folds(cx).is_empty());
}

#[gpui::test]
fn fold_marks_list_visible_foldable_lines(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(NESTED)));
    let (view, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let marks = |cx: &mut VisualTestContext| {
        cx.read(|cx| view.read(cx).editor().read(cx).fold_marks(0..7, cx))
    };
    assert_eq!(marks(cx), [(0, false), (1, false), (2, false)]);
    cx.update(|_, cx| {
        view.read(cx)
            .editor()
            .clone()
            .update(cx, |editor, cx| editor.fold(1..5, cx));
    });
    // The collapsed fold's nested region is hidden.
    assert_eq!(marks(cx), [(0, false), (1, true)]);
}

#[gpui::test]
fn folding_settings_shape_the_fold_lane(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(NESTED)));
    let (view, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    assert_eq!(gutter(cx, &view).folding, Folding::Mouseover);
    let with_lane = gutter(cx, &view).width;

    set_setting(cx, EDITOR_SHOW_FOLDING_CONTROLS.key(), "always".into());
    assert_eq!(gutter(cx, &view).folding, Folding::Always);

    set_setting(cx, EDITOR_FOLDING.key(), false.into());
    let off = gutter(cx, &view);
    assert_eq!(off.folding, Folding::Off);
    assert!(off.width < with_lane);
    assert_eq!(off.lane_at(off.numbers_end), Some(GutterLane::Bars));
}

#[gpui::test]
fn the_pointer_over_the_gutter_is_tracked(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(NESTED)));
    let (view, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let hover = |cx: &mut VisualTestContext, position| {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.on_mouse_move(
                    &MouseMoveEvent {
                        position,
                        modifiers: Modifiers::default(),
                        pressed_button: None,
                    },
                    window,
                    cx,
                );
                view.gutter_hovered
            })
        })
    };
    let in_gutter = lane_point(cx, &view, GutterLane::Numbers, 0);
    assert!(hover(cx, in_gutter));
    let in_text = cx.read(|cx| view.read(cx).text_bounds().center());
    assert!(!hover(cx, in_text));
}

fn bar(start: usize, end: usize, style: GutterStyle, command: Option<&str>) -> EditorContribution {
    EditorContribution {
        range: ByteRange {
            start_byte_offset: start,
            end_byte_offset: end,
        },
        decoration: None,
        gutter: Some(GutterMark::new("diff.added", style)),
        command: command.map(Into::into),
        change: None,
        virtual_text: None,
    }
}

fn marked_model(text: &str, marks: &[EditorContribution]) -> BufferModel {
    let mut model = BufferModel::from_text(text);
    model
        .replace_contributions(fixture_owner(), marks, 0)
        .unwrap();
    model
}

/// The rows each bar-lane mark paints in, for the rows `visible`.
fn bar_spans(
    cx: &mut VisualTestContext,
    editor: &Entity<EditorView>,
    visible: Option<std::ops::Range<usize>>,
) -> Vec<(std::ops::Range<usize>, GutterStyle, bool)> {
    cx.read(|cx| {
        let state = editor.read(cx).editor().read(cx);
        let visible = visible.unwrap_or(0..state.wrap().row_count());
        super::super::gutter::bar_marks(state, &visible)
            .into_iter()
            .map(|(span, mark)| (span, mark.style, mark.below))
            .collect()
    })
}

#[gpui::test]
fn bars_cover_wrapped_rows_and_wedges_land_on_boundaries(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut settings = ApplicationSettings::default();
        settings
            .0
            .set(
                crate::app::settings::EDITOR_SOFT_WRAP.key(),
                true.into(),
                SettingsScope::default(),
            )
            .unwrap();
        cx.set_global(settings);
    });
    let long = (0..60)
        .map(|word| format!("w{word:02}"))
        .collect::<Vec<_>>()
        .join(" ");
    let text = format!("{long}\nshort\nlast");
    let (long_end, last) = (long.len(), long.len() + 7);
    let model = cx.new(|_| {
        Buffer::new(marked_model(
            &text,
            &[
                bar(0, long_end + 1 + 5, GutterStyle::Bar, None),
                bar(last, last, GutterStyle::Deletion, None),
                bar(text.len(), text.len(), GutterStyle::Deletion, None),
            ],
        ))
    });
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.simulate_resize(gpui::size(px(400.), px(300.)));
    settle(cx);
    let rows = cx.read(|cx| editor.read(cx).editor().read(cx).wrap().rows(0).len());
    assert!(rows > 2);

    // The bar paints every wrapped row of its lines. The wedge on "last"
    // shares that line with the wedge below the text, and the later one wins.
    let all = bar_spans(cx, &editor, None);
    let bars = all
        .iter()
        .filter(|(_, style, _)| *style == GutterStyle::Bar)
        .map(|(span, ..)| span.clone())
        .collect::<Vec<_>>();
    assert_eq!(bars, [0..rows, rows..rows + 1]);
    let wedges = all
        .iter()
        .filter(|(_, style, _)| *style == GutterStyle::Deletion)
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(wedges, [(rows + 1..rows + 2, GutterStyle::Deletion, true)]);

    // Rows outside the viewport paint nothing.
    let scrolled = bar_spans(cx, &editor, Some(1..rows));
    assert_eq!(scrolled.len(), 1);
    assert_eq!(scrolled[0].0, 1..rows);
}

#[gpui::test]
fn bars_skip_hidden_lines(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| {
        Buffer::new(marked_model(
            NESTED,
            &[bar(0, NESTED.len(), GutterStyle::Bar, None)],
        ))
    });
    let (view, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    assert_eq!(bar_spans(cx, &view, None).len(), 7);
    let at = lane_point(cx, &view, GutterLane::Folds, 0);
    press_with(cx, &view, at, Modifiers::default());
    cx.refresh().unwrap();
    let spans = bar_spans(cx, &view, None)
        .into_iter()
        .map(|(span, ..)| span)
        .collect::<Vec<_>>();
    // The folded lines take no rows and paint nothing.
    assert_eq!(spans, [0..1, 1..2]);
}

#[gpui::test]
fn the_bar_lane_runs_a_mark_command_and_selects_nothing(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| {
        Buffer::new(marked_model(
            "one\ntwo\nthree",
            &[
                bar(0, 7, GutterStyle::Bar, Some("fixture.bar")),
                bar(8, 8, GutterStyle::Deletion, Some("fixture.wedge")),
            ],
        ))
    });
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let commands = Rc::new(RefCell::new(Vec::new()));
    let seen = commands.clone();
    cx.update(|_, cx| {
        cx.subscribe(&editor, move |_, action: &EditorContributionAction, _| {
            seen.borrow_mut()
                .push((action.command.name.clone(), action.range));
        })
        .detach();
    });
    for line in [1, 2] {
        let at = lane_point(cx, &editor, GutterLane::Bars, line);
        assert_eq!(press(cx, &editor, at, false), None);
        settle(cx);
    }
    let range = |start, end| ByteRange {
        start_byte_offset: start,
        end_byte_offset: end,
    };
    assert_eq!(
        *commands.borrow(),
        [
            ("fixture.bar".to_string(), range(0, 7)),
            ("fixture.wedge".to_string(), range(8, 8)),
        ]
    );

    // A line without a mark leaves the selection alone.
    let at = lane_point(cx, &editor, GutterLane::Numbers, 2);
    assert_eq!(press(cx, &editor, at, false), Some(8..13));
    assert_eq!(commands.borrow().len(), 2);
}

fn with_hover(mut mark: EditorContribution, hover: &str) -> EditorContribution {
    mark.gutter.as_mut().unwrap().hover = Some(hover.into());
    mark
}

/// The messages of the hover areas, with the lane each lies in.
fn hover_cells(
    cx: &mut VisualTestContext,
    editor: &Entity<EditorView>,
) -> Vec<(Option<GutterLane>, String)> {
    cx.read(|cx| {
        let view = editor.read(cx);
        view.gutter_hover_cells(cx)
            .into_iter()
            .map(|(bounds, message)| {
                let x = f32::from(bounds.center().x);
                (view.gutter.lane_at(x), message.to_string())
            })
            .collect()
    })
}

#[gpui::test]
fn hover_areas_follow_the_messages_of_the_painted_marks(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let text = "one\ntwo\nthree\nfour";
    let marks = [
        with_hover(bar(0, 7, GutterStyle::Bar, None), "bar"),
        // The same line and lane: the later mark of equal severity wins.
        with_hover(bar(4, 7, GutterStyle::Bar, None), "later bar"),
        with_hover(bar(8, 8, GutterStyle::Deletion, None), "wedge"),
        bar(14, 18, GutterStyle::Bar, None),
        with_hover(bar(14, 14, GutterStyle::Dot, None), "dot"),
    ];
    let model = cx.new(|_| Buffer::new(marked_model(text, &marks)));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    // Line 0: bar; line 1: the later bar; line 2: the wedge shares a line
    // with no bar; line 3: a bar without a message.
    assert_eq!(
        hover_cells(cx, &editor),
        [
            (Some(GutterLane::Markers), "dot".to_string()),
            (Some(GutterLane::Bars), "bar".to_string()),
            (Some(GutterLane::Bars), "later bar".to_string()),
            (Some(GutterLane::Bars), "wedge".to_string()),
        ]
    );
}

#[gpui::test]
fn hover_areas_skip_folded_lines_and_a_click_still_reaches_the_gutter(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| {
        Buffer::new(marked_model(
            NESTED,
            &[with_hover(
                bar(0, NESTED.len(), GutterStyle::Bar, Some("fixture.bar")),
                "everything",
            )],
        ))
    });
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    assert_eq!(hover_cells(cx, &editor).len(), 7);

    let commands = Rc::new(RefCell::new(0));
    let seen = commands.clone();
    cx.update(|_, cx| {
        cx.subscribe(&editor, move |_, _: &EditorContributionAction, _| {
            *seen.borrow_mut() += 1;
        })
        .detach();
    });
    let at = lane_point(cx, &editor, GutterLane::Bars, 1);
    assert_eq!(press(cx, &editor, at, false), None);
    settle(cx);
    assert_eq!(*commands.borrow(), 1);

    let at = lane_point(cx, &editor, GutterLane::Folds, 0);
    press_with(cx, &editor, at, Modifiers::default());
    cx.refresh().unwrap();
    assert_eq!(hover_cells(cx, &editor).len(), 2);
}

fn annotation(lines: std::ops::Range<usize>, text: &str, hover: Option<&str>) -> Annotation {
    Annotation {
        lines,
        text: text.into(),
        color: None,
        background: Some("vcs.blame.age1".into()),
        hover: hover.map(Into::into),
        command: None,
    }
}

fn set_annotations(
    cx: &mut VisualTestContext,
    editor: &Entity<EditorView>,
    items: Vec<Annotation>,
) {
    cx.update(|_, cx| {
        editor.update(cx, |view, cx| {
            let owner = ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1));
            view.editor
                .update(cx, |editor, cx| editor.set_annotations(owner, items, cx));
        })
    });
    cx.refresh().unwrap();
}

#[gpui::test]
fn the_annotation_lane_exists_only_while_there_are_annotations(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("one\ntwo\nthree")));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let before = gutter(cx, &editor);
    assert_eq!(before.annotations_end, before.markers_width);

    set_annotations(cx, &editor, vec![annotation(0..2, "Ann, 3 days ago", None)]);
    let with = gutter(cx, &editor);
    assert!(with.annotations_end > with.markers_width);
    assert!(with.width > before.width);

    set_annotations(cx, &editor, Vec::new());
    assert_eq!(gutter(cx, &editor), before);
}

#[gpui::test]
fn annotation_hovers_cover_every_row_of_a_run(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("one\ntwo\nthree\nfour\nfive")));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    set_annotations(
        cx,
        &editor,
        vec![
            annotation(0..2, "first", Some("two lines")),
            annotation(2..3, "second", None),
            annotation(3..5, "third", Some("last")),
        ],
    );
    assert_eq!(
        hover_cells(cx, &editor),
        [
            (Some(GutterLane::Annotations), "two lines".to_string()),
            (Some(GutterLane::Annotations), "two lines".to_string()),
            (Some(GutterLane::Annotations), "last".to_string()),
            (Some(GutterLane::Annotations), "last".to_string()),
        ]
    );
    cx.read(|cx| {
        let view = editor.read(cx);
        let line_height = view.metrics.line_height;
        let heights = view
            .gutter_hover_cells(cx)
            .iter()
            .map(|(bounds, _)| (f32::from(bounds.origin.y), f32::from(bounds.size.height)))
            .collect::<Vec<_>>();
        assert_eq!(
            heights,
            [
                (0., line_height),
                (line_height, line_height),
                (3. * line_height, line_height),
                (4. * line_height, line_height)
            ]
        );
    });
}

#[gpui::test]
fn annotation_runs_fill_every_row_of_wrapped_lines_and_skip_folded_ones(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(NESTED)));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    let lines = NESTED.lines().count();
    set_annotations(
        cx,
        &editor,
        vec![annotation(0..lines, "all", Some("everything"))],
    );
    let rows = |cx: &mut VisualTestContext| {
        cx.read(|cx| {
            let editor = editor.read(cx).editor.read(cx);
            super::super::gutter::annotation_runs(editor, &editor.visible_rows())
                .into_iter()
                .map(|(span, _)| span)
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(rows(cx), vec![0..lines]);

    let at = lane_point(cx, &editor, GutterLane::Folds, 0);
    press_with(cx, &editor, at, Modifiers::default());
    cx.refresh().unwrap();
    let folded = rows(cx);
    assert_eq!(folded.len(), 1);
    assert!(folded[0].len() < lines);
    let cells = cx.read(|cx| editor.read(cx).gutter_hover_cells(cx));
    assert_eq!(cells.len(), folded[0].len());
}

#[gpui::test]
fn a_click_in_the_annotation_lane_selects_nothing(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("one\ntwo\nthree")));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    set_annotations(cx, &editor, vec![annotation(0..3, "run", Some("hover"))]);
    let at = lane_point(cx, &editor, GutterLane::Annotations, 1);
    assert_eq!(press(cx, &editor, at, false), None);
    settle(cx);
    let caret = cx.read(|cx| editor.read(cx).editor.read(cx).caret());
    assert_eq!(caret, (0, 0));
}
