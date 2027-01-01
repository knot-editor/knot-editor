//! The scrollbars of editors, terminals, and popup lists: a thumb on a faint track along
//! the right edge, and for sideways scrolling the bottom edge, in view
//! whenever the content overflows. The pointer takes them: dragging the thumb
//! scrolls, and pressing the track moves the thumb there.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    App, Bounds, CursorStyle, DispatchPhase, Div, Hitbox, HitboxBehavior, Hsla, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Point,
    ScrollHandle, Styled as _, Window, canvas, div, fill, point, px, size,
};

use super::{
    convert::ThemePaint as _,
    theme::{color, theme},
    zoom,
};

/// The thumb's width and its gap to the right edge, at 100% zoom.
const THUMB_WIDTH: f32 = 8.;
const THUMB_GAP: f32 = 2.;
/// The extra right padding, at 100% zoom, that keeps a list's inset rows
/// clear of its scrollbar.
pub(crate) const LIST_PADDING: f32 = THUMB_WIDTH;
/// How strong a track is next to its thumb, and under the pointer.
const TRACK_OPACITY: f32 = 0.4;
const ACTIVE_TRACK_OPACITY: f32 = 0.8;
/// The shortest thumb along its axis, at 100% zoom.
const MIN_THUMB_LENGTH: f32 = 24.;

/// The direction a scrollbar scrolls in: a vertical one sits at the right
/// edge, a horizontal one at the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    Vertical,
    Horizontal,
}

/// A viewport's place in its content, in whatever unit the three share.
#[derive(Clone, Copy)]
pub(crate) struct Scroll {
    pub(crate) offset: f32,
    pub(crate) total: f32,
    pub(crate) visible: f32,
}

/// A scrollbar's measures, scaled by the zoom.
#[derive(Clone, Copy)]
struct Metrics {
    /// The shortest thumb along its axis.
    min_length: f32,
    /// The thumb's width across its axis.
    thickness: Pixels,
    /// Its distance to the edge.
    gap: Pixels,
}

impl Metrics {
    fn new(cx: &App) -> Self {
        Self {
            min_length: f32::from(zoom::scaled(MIN_THUMB_LENGTH, cx)),
            thickness: zoom::scaled(THUMB_WIDTH, cx),
            gap: zoom::scaled(THUMB_GAP, cx),
        }
    }
}

/// One scrollbar: the bounds it runs along and the place it shows.
#[derive(Clone, Copy)]
pub(crate) struct Bar {
    axis: Axis,
    pub(crate) bounds: Bounds<Pixels>,
    pub(crate) scroll: Scroll,
    metrics: Metrics,
}

/// A thumb being dragged: the bar it belongs to and where along the thumb
/// the pointer holds it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    axis: Axis,
    grab: f32,
}

/// The scrollbars of one view, as of its last paint, with the one under the
/// pointer and the thumb being dragged. The pointer methods say which offset
/// to scroll to, in the unit of the bar's [`Scroll`].
#[derive(Default)]
pub(crate) struct Scrollbars {
    bars: Vec<Bar>,
    hovered: Option<Axis>,
    drag: Option<Drag>,
}

/// What a pointer move did to the scrollbars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Moved {
    /// It dragged a thumb: scroll this axis to this offset.
    Dragged(Axis, f32),
    /// No thumb is held, so the move is the view's too. `repaint` says
    /// whether the bars look different.
    Free { repaint: bool },
}

impl Scrollbars {
    /// Take the bars that overflow. A drag ends with its bar.
    fn show(&mut self, bars: impl IntoIterator<Item = Bar>) {
        self.bars = bars.into_iter().filter(Bar::overflows).collect();
        if let Some(drag) = self.drag
            && !self.bars.iter().any(|bar| bar.axis == drag.axis)
        {
            self.drag = None;
        }
    }

    /// Show and paint `bars`, with an arrow cursor over them in `hitbox`.
    pub(crate) fn paint(
        &mut self,
        bars: impl IntoIterator<Item = Bar>,
        hitbox: &Hitbox,
        window: &mut Window,
        cx: &App,
    ) {
        self.show(bars);
        let color = theme(cx).paint_color(color::SCROLLBAR_THUMB);
        for bar in &self.bars {
            let active = self.hovered == Some(bar.axis)
                || self.drag.is_some_and(|drag| drag.axis == bar.axis);
            bar.paint(active, color, window);
            if active || bar.contains(window.mouse_position()) {
                window.set_cursor_style(CursorStyle::Arrow, hitbox);
            }
        }
    }

    /// Start dragging when the pointer at `p` is on a bar, with the axis and
    /// the offset to scroll to: the thumb stays where it is when grabbed, and
    /// a press on the track beside it centers the thumb on the pointer.
    pub(crate) fn press(&mut self, p: Point<Pixels>) -> Option<(Axis, f32)> {
        let (bar, drag) = (self.bars.iter()).find_map(|bar| Some((bar, bar.press(p)?)))?;
        self.drag = Some(drag);
        Some((bar.axis, bar.offset(drag, p)))
    }

    /// Drag the held thumb to the pointer at `p`, or follow which bar is
    /// under it. A move without the left button ends a drag whose release
    /// the view did not see.
    pub(crate) fn moved(&mut self, p: Point<Pixels>, pressed: Option<MouseButton>) -> Moved {
        if let Some(drag) = self.drag
            && pressed == Some(MouseButton::Left)
            && let Some(bar) = self.bars.iter().find(|bar| bar.axis == drag.axis)
        {
            return Moved::Dragged(bar.axis, bar.offset(drag, p));
        }
        let over = (self.bars.iter())
            .find(|bar| bar.contains(p))
            .map(|bar| bar.axis);
        let released = self.release();
        let repaint = released || over != self.hovered;
        self.hovered = over;
        Moved::Free { repaint }
    }

    /// End a drag. Returns whether there was one, which needs a repaint.
    pub(crate) fn release(&mut self) -> bool {
        self.drag.take().is_some()
    }

    #[cfg(test)]
    pub(crate) fn bar(&self, axis: Axis) -> Bar {
        *self.bars.iter().find(|bar| bar.axis == axis).unwrap()
    }

    #[cfg(test)]
    pub(crate) fn hovered(&self) -> Option<Axis> {
        self.hovered
    }

    #[cfg(test)]
    pub(crate) fn dragging(&self) -> bool {
        self.drag.is_some()
    }
}

impl Bar {
    pub(crate) fn new(axis: Axis, bounds: Bounds<Pixels>, scroll: Scroll, cx: &App) -> Self {
        Self {
            axis,
            bounds,
            scroll,
            metrics: Metrics::new(cx),
        }
    }

    fn overflows(&self) -> bool {
        self.scroll.total > self.scroll.visible && self.scroll.visible > 0.
    }

    /// The scroll offset that puts the thumb where the pointer at `p` holds
    /// it, within the content.
    fn offset(&self, drag: Drag, p: Point<Pixels>) -> f32 {
        let free = self.length() - self.thumb_length();
        if free <= 0. {
            return 0.;
        }
        let start = (self.along(p) - self.along(self.bounds.origin) - drag.grab).clamp(0., free);
        start / free * (self.scroll.total - self.scroll.visible)
    }

    fn press(&self, p: Point<Pixels>) -> Option<Drag> {
        if !self.contains(p) {
            return None;
        }
        let thumb = self.thumb();
        let grab = if thumb.contains(&p) {
            self.along(p) - self.along(thumb.origin)
        } else {
            self.thumb_length() / 2.
        };
        Some(Drag {
            axis: self.axis,
            grab,
        })
    }

    fn contains(&self, p: Point<Pixels>) -> bool {
        self.hit_bounds().contains(&p)
    }

    /// Paint a faint track with the thumb on it. The track is stronger while
    /// `active`: under the pointer or being dragged.
    fn paint(&self, active: bool, color: Hsla, window: &mut Window) {
        let opacity = if active {
            ACTIVE_TRACK_OPACITY
        } else {
            TRACK_OPACITY
        };
        let radius = self.metrics.thickness / 2.;
        window
            .paint_quad(fill(self.track(), color.opacity(color.a * opacity)).corner_radii(radius));
        window.paint_quad(fill(self.thumb(), color).corner_radii(radius));
    }

    /// The length of the track.
    fn length(&self) -> f32 {
        match self.axis {
            Axis::Vertical => f32::from(self.bounds.size.height),
            Axis::Horizontal => f32::from(self.bounds.size.width),
        }
    }

    fn thumb_length(&self) -> f32 {
        let length = self.length();
        (length * self.scroll.visible / self.scroll.total)
            .max(self.metrics.min_length)
            .min(length)
    }

    /// The position of `p` along the axis.
    fn along(&self, p: Point<Pixels>) -> f32 {
        match self.axis {
            Axis::Vertical => f32::from(p.y),
            Axis::Horizontal => f32::from(p.x),
        }
    }

    /// The track, inset by the gap from its edge.
    fn track(&self) -> Bounds<Pixels> {
        let Metrics { thickness, gap, .. } = self.metrics;
        let Bounds { origin, size: area } = self.bounds;
        match self.axis {
            Axis::Vertical => Bounds {
                origin: point(origin.x + area.width - thickness - gap, origin.y),
                size: size(thickness, area.height),
            },
            Axis::Horizontal => Bounds {
                origin: point(origin.x, origin.y + area.height - thickness - gap),
                size: size(area.width, thickness),
            },
        }
    }

    /// Where the pointer takes the bar: its track out to the edge.
    fn hit_bounds(&self) -> Bounds<Pixels> {
        let mut hit = self.track();
        match self.axis {
            Axis::Vertical => hit.size.width += self.metrics.gap,
            Axis::Horizontal => hit.size.height += self.metrics.gap,
        }
        hit
    }

    fn thumb(&self) -> Bounds<Pixels> {
        let Scroll {
            offset,
            total,
            visible,
        } = self.scroll;
        let length = self.thumb_length();
        let start = (offset / (total - visible)).clamp(0., 1.) * (self.length() - length);
        let mut thumb = self.track();
        match self.axis {
            Axis::Vertical => {
                thumb.origin.y += px(start);
                thumb.size.height = px(length);
            }
            Axis::Horizontal => {
                thumb.origin.x += px(start);
                thumb.size.width = px(length);
            }
        }
        thumb
    }
}

/// `list`, which tracks `handle`, with a vertical scrollbar over it.
/// `scrollbars` holds its state between frames.
pub(crate) fn over_list(
    list: impl IntoElement,
    handle: ScrollHandle,
    scrollbars: Rc<RefCell<Scrollbars>>,
) -> Div {
    div()
        .relative()
        .child(list)
        .child(overlay(handle, scrollbars))
}

fn overlay(handle: ScrollHandle, scrollbars: Rc<RefCell<Scrollbars>>) -> impl IntoElement {
    let laid_out = handle.clone();
    canvas(
        move |bounds, window, cx| {
            let visible = f32::from(bounds.size.height);
            let scroll = Scroll {
                offset: -f32::from(laid_out.offset().y),
                total: visible + f32::from(laid_out.max_offset().y),
                visible,
            };
            let bar = Bar::new(Axis::Vertical, bounds, scroll, cx);
            bar.overflows().then(|| {
                let hitbox =
                    window.insert_hitbox(bar.hit_bounds(), HitboxBehavior::BlockMouseExceptScroll);
                (bar, hitbox)
            })
        },
        move |_, shown, window, cx| {
            let Some((bar, hitbox)) = shown else {
                scrollbars.borrow_mut().show([]);
                return;
            };
            {
                let mut scrollbars = scrollbars.borrow_mut();
                scrollbars.hovered = hitbox.is_hovered(window).then_some(bar.axis);
                scrollbars.paint([bar], &hitbox, window, cx);
            }

            let scroll_to = |handle: &ScrollHandle, offset: f32| {
                handle.set_offset(point(handle.offset().x, px(-offset)));
            };
            window.on_mouse_event({
                let (handle, scrollbars) = (handle.clone(), scrollbars.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture
                        || event.button != MouseButton::Left
                        || !hitbox.is_hovered(window)
                    {
                        return;
                    }
                    if let Some((_, offset)) = scrollbars.borrow_mut().press(event.position) {
                        scroll_to(&handle, offset);
                        window.refresh();
                        cx.stop_propagation();
                    }
                }
            });
            window.on_mouse_event({
                let scrollbars = scrollbars.clone();
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let moved =
                        (scrollbars.borrow_mut()).moved(event.position, event.pressed_button);
                    match moved {
                        Moved::Dragged(_, offset) => {
                            scroll_to(&handle, offset);
                            window.refresh();
                            cx.stop_propagation();
                        }
                        Moved::Free { repaint: true } => window.refresh(),
                        Moved::Free { repaint: false } => {}
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture
                    && event.button == MouseButton::Left
                    && scrollbars.borrow_mut().release()
                {
                    window.refresh();
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Drag the thumb of the list that tracks `handle`, at its top in
/// `native_window`, to the end, then press the track's top to go back.
#[cfg(test)]
pub(crate) fn assert_drags(
    native_window: gpui::AnyWindowHandle,
    handle: &ScrollHandle,
    cx: &mut gpui::TestAppContext,
) {
    use gpui::Modifiers;

    cx.refresh().unwrap();
    crate::test_support::settle(cx);
    let (list, end) = (handle.bounds(), handle.max_offset().y);
    assert!(end > px(0.));
    assert_eq!(handle.offset().y, px(0.));
    let grab = point(list.right() - px(5.), list.top() + px(5.));
    let below = point(grab.x, list.bottom() + px(20.));
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    visual.simulate_mouse_down(grab, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(below, MouseButton::Left, Modifiers::default());
    assert_eq!(handle.offset().y, -end);
    visual.simulate_mouse_up(below, MouseButton::Left, Modifiers::default());
    // The released thumb no longer follows the pointer.
    visual.simulate_mouse_move(grab, None, Modifiers::default());
    assert_eq!(handle.offset().y, -end);
    visual.simulate_click(grab, Modifiers::default());
    crate::test_support::settle(&mut visual);
    assert_eq!(handle.offset().y, px(0.));
}

#[cfg(test)]
mod tests {
    use super::*;

    const METRICS: Metrics = Metrics {
        min_length: 24.,
        thickness: px(6.),
        gap: px(2.),
    };

    /// A bar along the edge of a pane at x 10..210, y 20..120.
    fn bar(axis: Axis, offset: f32, total: f32, visible: f32) -> Bar {
        Bar {
            axis,
            bounds: Bounds {
                origin: point(px(10.), px(20.)),
                size: size(px(200.), px(100.)),
            },
            scroll: Scroll {
                offset,
                total,
                visible,
            },
            metrics: METRICS,
        }
    }

    /// Both bars at the start of content twice the size of the pane. The
    /// horizontal thumb is x 10..110, y 112..118, and the vertical one
    /// x 202..208, y 20..70.
    fn shown() -> Scrollbars {
        let mut scrollbars = Scrollbars::default();
        scrollbars.show([Axis::Vertical, Axis::Horizontal].map(|axis| bar(axis, 0., 400., 200.)));
        scrollbars
    }

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    const LEFT: Option<MouseButton> = Some(MouseButton::Left);

    #[test]
    fn the_thumb_follows_the_offset_along_its_axis() {
        let across = bar(Axis::Horizontal, 100., 400., 200.).thumb();
        assert_eq!(across.origin, at(10. + 50., 20. + 100. - 8.));
        assert_eq!(across.size, size(px(100.), px(6.)));
        let down = bar(Axis::Vertical, 400., 400., 200.).thumb();
        assert_eq!(down.origin, at(10. + 200. - 8., 20. + 50.));
        assert_eq!(down.size, size(px(6.), px(50.)));
    }

    #[test]
    fn a_bar_whose_content_fits_takes_no_pointer() {
        for (total, visible) in [(200., 200.), (100., 200.), (100., 0.)] {
            let mut scrollbars = Scrollbars::default();
            scrollbars.show([bar(Axis::Horizontal, 0., total, visible)]);
            assert_eq!(scrollbars.press(at(40., 115.)), None);
            let moved = scrollbars.moved(at(40., 115.), None);
            assert_eq!(moved, Moved::Free { repaint: false });
        }
    }

    #[test]
    fn a_press_grabs_the_thumb_or_centers_it_on_the_pointer() {
        let mut scrollbars = shown();
        assert_eq!(
            scrollbars.press(at(40., 115.)),
            Some((Axis::Horizontal, 0.))
        );
        // On the track past the thumb, and in the gap below it, the thumb's
        // middle goes to the pointer.
        for y in [115., 119.] {
            assert_eq!(
                scrollbars.press(at(150., y)),
                Some((Axis::Horizontal, 180.))
            );
        }
        assert_eq!(scrollbars.press(at(205., 30.)), Some((Axis::Vertical, 0.)));
        let mut scrollbars = shown();
        for y in [105., 121.] {
            assert_eq!(scrollbars.press(at(150., y)), None);
        }
        assert!(!scrollbars.dragging());
    }

    #[test]
    fn a_drag_maps_the_thumb_onto_the_scroll_range_wherever_the_pointer_goes() {
        let mut scrollbars = shown();
        scrollbars.press(at(40., 115.)).unwrap();
        // The thumb is 100 of 200 long, so 100 px of travel covers the
        // 200 px of scroll.
        for (x, y, offset) in [
            (40., 115., 0.),
            (90., 115., 100.),
            (90., -500., 100.),
            (1000., 115., 200.),
            (-1000., 115., 0.),
        ] {
            assert_eq!(
                scrollbars.moved(at(x, y), LEFT),
                Moved::Dragged(Axis::Horizontal, offset)
            );
        }
        assert!(scrollbars.release());
        assert!(!scrollbars.release());
        assert!(matches!(
            scrollbars.moved(at(90., 115.), LEFT),
            Moved::Free { .. }
        ));
    }

    #[test]
    fn a_drag_ends_when_released_outside_or_when_its_bar_goes() {
        let mut scrollbars = shown();
        scrollbars.press(at(40., 115.)).unwrap();
        let moved = scrollbars.moved(at(500., 500.), None);
        assert_eq!(moved, Moved::Free { repaint: true });
        assert!(!scrollbars.dragging());

        scrollbars.press(at(40., 115.)).unwrap();
        scrollbars.show([bar(Axis::Horizontal, 50., 400., 200.)]);
        assert!(scrollbars.dragging());
        scrollbars.show([bar(Axis::Vertical, 0., 400., 200.)]);
        assert!(!scrollbars.dragging());
    }

    #[test]
    fn hover_repaints_only_when_the_bar_under_the_pointer_changes() {
        let mut scrollbars = shown();
        for (p, over, repaint) in [
            (at(50., 50.), None, false),
            (at(40., 115.), Some(Axis::Horizontal), true),
            (at(150., 115.), Some(Axis::Horizontal), false),
            (at(205., 30.), Some(Axis::Vertical), true),
            (at(50., 50.), None, true),
        ] {
            assert_eq!(scrollbars.moved(p, None), Moved::Free { repaint });
            assert_eq!(scrollbars.hovered(), over);
        }
    }
}
