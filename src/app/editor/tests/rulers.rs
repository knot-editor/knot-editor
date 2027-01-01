use crate::app::driver::window_view;
use crate::test_support::settle;
use gpui::{AppContext, TestAppContext, px, size};

use super::super::{Buffer, BufferModel, EditorView};
use crate::app::settings::{ApplicationSettings, EDITOR_RULERS, EDITOR_SOFT_WRAP, SettingsScope};

fn set_setting(key: &str, value: serde_json::Value, cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut settings = ApplicationSettings::default();
        settings
            .0
            .set(key, value, SettingsScope::default())
            .unwrap();
        cx.set_global(settings);
    });
}

#[gpui::test]
fn a_view_draws_the_rulers_of_its_own_view_scope(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let mut settings = ApplicationSettings::default();
        settings
            .0
            .set(
                EDITOR_RULERS.key(),
                serde_json::json!([50, 80]),
                SettingsScope::default(),
            )
            .unwrap();
        settings
            .0
            .set(
                EDITOR_RULERS.key(),
                serde_json::json!([72]),
                SettingsScope {
                    view: Some("embedded".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        cx.set_global(settings);
    });
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("text".to_owned())));
    let (view, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.read(|cx| assert_eq!(view.read(cx).ruler_columns(cx), [50, 80]));
    view.update(cx, |view, cx| {
        view.set_settings_view(Some("embedded".into()), cx)
    });
    cx.read(|cx| assert_eq!(view.read(cx).ruler_columns(cx), [72]));
    view.update(cx, |view, cx| view.set_settings_view(None, cx));
    cx.read(|cx| assert_eq!(view.read(cx).ruler_columns(cx), [50, 80]));
}

#[gpui::test]
fn no_rulers_are_drawn_by_default(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(ApplicationSettings::default()));
    let model = cx.new(|_| Buffer::new(BufferModel::from_text("text".to_owned())));
    let (view, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
    let cx = &mut cx;
    cx.read(|cx| assert!(view.read(cx).ruler_columns(cx).is_empty()));
}

#[gpui::test]
fn a_ruler_follows_the_character_width_under_zoom_scroll_and_wrapping(cx: &mut TestAppContext) {
    for wrap in [false, true] {
        set_setting(EDITOR_SOFT_WRAP.key(), wrap.into(), cx);
        let model = cx.new(|_| Buffer::new(BufferModel::from_text("text ".repeat(60))));
        let (view, mut cx) = window_view(|_, cx| EditorView::new(model, cx), cx);
        let cx = &mut cx;
        cx.simulate_resize(size(px(600.), px(300.)));
        settle(cx);
        let (cell, x) = cx.read(|cx| {
            let view = view.read(cx);
            (view.cell_width, view.ruler_x(72, 0.))
        });
        assert!(cell > 0.);
        assert_eq!(x, px(72. * cell));
        cx.read(|cx| assert_eq!(view.read(cx).ruler_x(72, 30.), px(72. * cell - 30.)));

        cx.update(|_, cx| crate::app::zoom::set_level(2, cx));
        cx.simulate_resize(size(px(600.), px(301.)));
        settle(cx);
        let zoomed = cx.read(|cx| view.read(cx).cell_width);
        assert!(zoomed > cell);
        cx.read(|cx| assert_eq!(view.read(cx).ruler_x(72, 0.), px(72. * zoomed)));
        cx.update(|_, cx| crate::app::zoom::set_level(0, cx));
    }
}
