use crate::app::driver::window_view;
use crate::test_support::settle;
use gpui::{AppContext, Entity, Pixels, TestAppContext, VisualTestContext, point, px, size};
use knot_model::buffer::fixture_owner;
use knot_protocol::{ByteRange, EditorContribution, VirtualText, VirtualTextPlacement};

use super::super::{Buffer, BufferModel, EditorView};
use crate::app::settings::{ApplicationSettings, EDITOR_SOFT_WRAP, SettingsScope};

/// Inline text `label` at the bytes `at`, with a hover.
fn hint(
    at: std::ops::Range<usize>,
    label: &str,
    placement: VirtualTextPlacement,
) -> EditorContribution {
    EditorContribution {
        range: ByteRange {
            start_byte_offset: at.start,
            end_byte_offset: at.end,
        },
        decoration: None,
        gutter: None,
        command: None,
        change: None,
        virtual_text: Some(VirtualText {
            text: label.into(),
            styles: Vec::new(),
            placement,
            hover: Some("hint".into()),
        }),
    }
}

/// Replace `model`'s contributions with `hints`.
fn contribute(model: &Entity<Buffer>, hints: &[EditorContribution], cx: &mut VisualTestContext) {
    model.update(cx, |model, cx| {
        model
            .replace_contributions(fixture_owner(), hints, 0)
            .unwrap();
        cx.notify();
    });
    settle(cx);
}

fn near(a: Pixels, b: Pixels) -> bool {
    (a - b).abs() < px(1.)
}

#[gpui::test]
fn inline_text_pushes_the_text_and_clicks_on_it_land_beside_it(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("abcd")));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    contribute(
        &model,
        &[hint(2..3, "xyz", VirtualTextPlacement::Before)],
        cx,
    );
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            let cell = px(view.cell_width);
            let text = view.text_bounds();
            // The caret shows before the hint; the text after it moves over.
            assert!(near(view.caret_x_at(2, window, cx), cell * 2.));
            assert!(near(view.caret_x_at(3, window, cx), cell * 6.));

            let state = view.editor().read(cx);
            let row = state.shown_row(view.model.read(cx), 0);
            let shown = view.shown_row(state, &row, cx);
            assert_eq!(shown.shown, "abxyzcd");
            // A span starting at the hint starts past it; one ending there
            // ends before it.
            assert_eq!((shown.index(2, false), shown.index(2, true)), (2, 5));

            let [(bounds, 0, 0)] = view.virtual_text_bounds[..] else {
                panic!("one inline text: {:?}", view.virtual_text_bounds);
            };
            assert!(near(bounds.origin.x, text.origin.x + cell * 2.));
            assert!(near(bounds.size.width, cell * 3.));
            assert_eq!(view.virtual_text_hover_cells(cx).len(), 1);

            let y = text.origin.y + px(view.metrics.line_height / 2.);
            let hit = |x: f32| view.hit_test(state, point(text.origin.x + cell * x, y), window, cx);
            // Either half of the hint is its column.
            assert_eq!(hit(3.4), (0, 2));
            assert_eq!(hit(4.6), (0, 2));
            assert_eq!(hit(6.1), (0, 3));
        })
    });
}

#[gpui::test]
fn inline_text_after_a_range_follows_its_end(cx: &mut TestAppContext) {
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("let x = 1;")));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model.clone(), cx), cx);
    let cx = &mut cx;
    cx.refresh().unwrap();
    contribute(
        &model,
        &[hint(4..5, ": i32", VirtualTextPlacement::After)],
        cx,
    );
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            let cell = px(view.cell_width);
            assert!(near(view.caret_x_at(5, window, cx), cell * 5.));
            assert!(near(view.caret_x_at(6, window, cx), cell * 11.));
            let [(bounds, 0, 0)] = view.virtual_text_bounds[..] else {
                panic!("one inline text: {:?}", view.virtual_text_bounds);
            };
            assert!(near(
                bounds.origin.x,
                view.text_bounds().origin.x + cell * 5.
            ));
        })
    });
}

#[gpui::test]
fn wrapped_inline_text_shows_on_the_row_of_its_character(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut settings = ApplicationSettings::default();
        settings
            .0
            .set(
                EDITOR_SOFT_WRAP.key(),
                true.into(),
                SettingsScope::default(),
            )
            .unwrap();
        cx.set_global(settings);
    });
    let text = (0..60)
        .map(|word| format!("w{word:02}"))
        .collect::<Vec<_>>()
        .join(" ");
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let (editor, mut cx) = window_view(|_, cx| EditorView::new(model.clone(), cx), cx);
    let cx = &mut cx;
    cx.simulate_resize(size(px(400.), px(300.)));
    settle(cx);
    let state = cx.read(|cx| editor.read(cx).editor().clone());
    let start = cx.read(|cx| {
        let state = state.read(cx);
        state.shown_row(model.read(cx), 1).range.start
    });
    contribute(
        &model,
        &[hint(start..start + 1, "xyz", VirtualTextPlacement::Before)],
        cx,
    );
    cx.update(|window, cx| {
        editor.update(cx, |view, cx| {
            let cell = px(view.cell_width);
            let text = view.text_bounds();
            let line_height = view.metrics.line_height;
            {
                let state = view.editor().read(cx);
                assert_eq!(state.shown_row(view.model.read(cx), 1).range.start, start);
            }
            // At the row's start the caret shows before the hint.
            assert!(near(view.caret_x_at(start, window, cx), px(0.)));
            assert!(near(view.caret_x_at(start + 1, window, cx), cell * 4.));

            let [(bounds, 0, 0)] = view.virtual_text_bounds[..] else {
                panic!("one inline text: {:?}", view.virtual_text_bounds);
            };
            assert!(near(bounds.origin.x, text.origin.x));
            assert!(near(bounds.origin.y, text.origin.y + px(line_height)));

            let state = view.editor().read(cx);
            let y = text.origin.y + px(line_height * 1.5);
            let hit = |x: f32| view.hit_test(state, point(text.origin.x + cell * x, y), window, cx);
            assert_eq!(hit(1.5), (0, start));
            assert_eq!(hit(4.1), (0, start + 1));
        })
    });
}
