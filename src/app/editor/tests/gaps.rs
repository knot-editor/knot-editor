#![allow(clippy::single_range_in_vec_init)]

use crate::app::driver::window_view;
use crate::test_support::settle;

use gpui::{
    AppContext, Entity, Modifiers, MouseButton, MouseDownEvent, Pixels, Point, TestAppContext,
    VisualTestContext, point, px, size,
};

use super::super::{Buffer, BufferModel, EditorView, gap::gap_buttons};
use crate::app::settings::{ApplicationSettings, EDITOR_FOLD_REVEAL_LINES, SettingsScope};
use knot_model::editor::FoldReveal;

/// A hundred short lines with 10 through 89 hidden.
fn hidden_view(cx: &mut TestAppContext) -> (Entity<EditorView>, VisualTestContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let text: String = (0..100).map(|line| format!("line {line}\n")).collect();
    let model = cx.new(|_| Buffer::new(BufferModel::from_text(text)));
    let (view, mut visual) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut visual;
    cx.simulate_resize(size(px(600.), px(1600.)));
    settle(cx);
    let editor = cx.read(|cx| view.read(cx).editor().clone());
    editor.update(cx, |editor, cx| {
        assert!(editor.fold_through(10, 89, true, cx))
    });
    cx.refresh().unwrap();
    settle(cx);
    (view, visual)
}

fn hidden(view: &Entity<EditorView>, cx: &mut VisualTestContext) -> Vec<std::ops::Range<usize>> {
    cx.read(|cx| view.read(cx).editor().read(cx).hidden_folds())
}

/// The point on the gap row, `x` pixels into the text area.
fn on_gap(view: &Entity<EditorView>, x: f32, cx: &mut VisualTestContext) -> Point<Pixels> {
    cx.read(|cx| {
        let view = view.read(cx);
        let text = view.text_bounds();
        let lines = view.editor().read(cx).hidden_folds()[0].clone();
        let row = view.editor().read(cx).wrap().first_row(lines.start - 1) + 1;
        point(
            text.origin.x + px(x),
            text.origin.y + px((row as f32 + 0.5) * view.metrics.line_height),
        )
    })
}

fn press(view: &Entity<EditorView>, position: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.on_mouse_down(
                &MouseDownEvent {
                    position,
                    modifiers: Modifiers::default(),
                    button: MouseButton::Left,
                    click_count: 1,
                    first_mouse: false,
                },
                window,
                cx,
            )
        })
    });
    settle(cx);
}

fn button_x(view: &Entity<EditorView>, reveal: FoldReveal, cx: &mut VisualTestContext) -> f32 {
    cx.read(|cx| {
        let view = view.read(cx);
        let editor = view.editor().read(cx);
        let buttons = gap_buttons(
            &editor.hidden_folds()[0],
            editor.line_count(),
            view.metrics.line_height,
            view.cell_width,
            view.metrics.scale(),
        );
        let button = buttons.iter().find(|b| b.reveal == reveal).unwrap();
        (button.x.start + button.x.end) / 2.
    })
}

#[gpui::test]
fn the_buttons_of_a_hidden_fold_reveal_lines_from_either_end(cx: &mut TestAppContext) {
    let (view, mut cx) = hidden_view(cx);
    let cx = &mut cx;
    // Lines 0 through 9, the row, then 90 through 99 and the empty last line.
    assert_eq!(
        cx.read(|cx| view.read(cx).editor().read(cx).wrap().row_count()),
        22
    );
    let x = button_x(&view, FoldReveal::Above, cx);
    press(&view, on_gap(&view, x, cx), cx);
    assert_eq!(hidden(&view, cx), [30..90]);
    let x = button_x(&view, FoldReveal::Below, cx);
    press(&view, on_gap(&view, x, cx), cx);
    assert_eq!(hidden(&view, cx), [30..70]);
    let x = button_x(&view, FoldReveal::All, cx);
    press(&view, on_gap(&view, x, cx), cx);
    assert!(hidden(&view, cx).is_empty());
}

#[gpui::test]
fn the_reveal_setting_sets_how_many_lines_a_button_shows(cx: &mut TestAppContext) {
    let (view, mut cx) = hidden_view(cx);
    let cx = &mut cx;
    cx.update(|_, cx| {
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(
                EDITOR_FOLD_REVEAL_LINES.key(),
                5.into(),
                SettingsScope::default(),
            )
            .unwrap();
    });
    let x = button_x(&view, FoldReveal::Below, cx);
    press(&view, on_gap(&view, x, cx), cx);
    assert_eq!(hidden(&view, cx), [10..85]);
}

#[gpui::test]
fn a_click_beside_the_buttons_puts_the_caret_below_the_row(cx: &mut TestAppContext) {
    let (view, mut cx) = hidden_view(cx);
    let cx = &mut cx;
    press(&view, on_gap(&view, 500., cx), cx);
    assert_eq!(hidden(&view, cx), [10..90]);
    cx.read(|cx| assert_eq!(view.read(cx).editor().read(cx).caret(), (90, 0)));
}
