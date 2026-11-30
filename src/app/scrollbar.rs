//! The overlay scrollbars of editors and terminals: a thin rounded thumb at
//! the right edge, and for sideways scrolling at the bottom edge, that shows
//! while its content scrolls and fades out after. Editors instead keep a
//! thumb on a faint track in view whenever their text overflows, and take
//! the pointer on it: dragging the thumb scrolls, and pressing the track
//! moves the thumb there.

use std::time::{Duration, Instant};

use gpui::{App, Bounds, Hsla, Pixels, Point, Window, fill, point, px, size};

use super::zoom;

/// How long the thumb stays fully visible after the content last moved.
const HOLD: Duration = Duration::from_millis(700);
/// How long the thumb takes to fade out after that.
const FADE: Duration = Duration::from_millis(300);
/// The thumb's width and its gap to the right edge, at 100% zoom.
const THUMB_WIDTH: f32 = 8.;
const THUMB_GAP: f32 = 2.;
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

/// When a view's content last moved, which sets the thumb's opacity.
#[derive(Debug, Default)]
pub(crate) struct ScrollFade {
    position: Option<f32>,
    moved: Option<Instant>,
}

impl ScrollFade {
    /// The thumb's opacity at `now` with the content at `position`, and
    /// whether it is still changing. The first position seen is not a move.
    fn opacity(&mut self, position: f32, now: Instant) -> (f32, bool) {
        if self.position.is_some_and(|last| last != position) {
            self.moved = Some(now);
        }
        self.position = Some(position);
        let Some(elapsed) = self.moved.map(|moved| now.saturating_duration_since(moved)) else {
            return (0., false);
        };
        if elapsed < HOLD {
            (1., true)
        } else if elapsed < HOLD + FADE {
            (
                1. - (elapsed - HOLD).as_secs_f32() / FADE.as_secs_f32(),
                true,
            )
        } else {
            (0., false)
        }
    }

    /// Paint the thumb along `axis` of `bounds` for a viewport showing
    /// `scroll`. Nothing paints while everything fits or the thumb is faded out.
    pub(crate) fn paint(
        &mut self,
        window: &mut Window,
        cx: &App,
        axis: Axis,
        bounds: Bounds<Pixels>,
        scroll: Scroll,
        color: Hsla,
    ) {
        let (opacity, animating) = self.opacity(scroll.offset, Instant::now());
        if animating {
            window.request_animation_frame();
        }
        if opacity > 0. {
            paint_thumb(
                window,
                cx,
                axis,
                bounds,
                scroll,
                color.opacity(color.a * opacity),
            );
        }
    }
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

/// A thumb being dragged: the bar it belongs to and where along the thumb
/// the pointer holds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Drag {
    pub(crate) axis: Axis,
    grab: f32,
}

impl Drag {
    /// The scroll offset that puts the thumb where the pointer at `p` holds
    /// it, within the content.
    pub(crate) fn offset(
        self,
        bounds: Bounds<Pixels>,
        scroll: Scroll,
        p: Point<Pixels>,
        cx: &App,
    ) -> f32 {
        self.offset_with(Metrics::new(cx), bounds, scroll, p)
    }

    fn offset_with(
        self,
        metrics: Metrics,
        bounds: Bounds<Pixels>,
        scroll: Scroll,
        p: Point<Pixels>,
    ) -> f32 {
        let track = track_length(self.axis, bounds);
        let free = track - thumb_length(track, scroll, metrics.min_length);
        if free <= 0. {
            return 0.;
        }
        let start =
            (along(self.axis, p) - along(self.axis, bounds.origin) - self.grab).clamp(0., free);
        start / free * (scroll.total - scroll.visible)
    }
}

/// Start dragging when the pointer at `p` is on the bar along `axis` of
/// `bounds`, with the offset the press scrolls to: the thumb stays where it
/// is when grabbed, and a press on the track beside it centers the thumb on
/// the pointer.
pub(crate) fn press(
    axis: Axis,
    bounds: Bounds<Pixels>,
    scroll: Scroll,
    p: Point<Pixels>,
    cx: &App,
) -> Option<(Drag, f32)> {
    let metrics = Metrics::new(cx);
    let grab = press_with(metrics, axis, bounds, scroll, p)?;
    Some((grab, grab.offset_with(metrics, bounds, scroll, p)))
}

fn press_with(
    metrics: Metrics,
    axis: Axis,
    bounds: Bounds<Pixels>,
    scroll: Scroll,
    p: Point<Pixels>,
) -> Option<Drag> {
    let thumb = thumb_bounds(axis, bounds, scroll, metrics)?;
    if !hit_bounds(axis, bounds, metrics).contains(&p) {
        return None;
    }
    let grab = if thumb.contains(&p) {
        along(axis, p) - along(axis, thumb.origin)
    } else {
        track_length(axis, thumb) / 2.
    };
    Some(Drag { axis, grab })
}

/// Whether the pointer at `p` is over the bar along `axis` of `bounds`.
pub(crate) fn hovered(
    axis: Axis,
    bounds: Bounds<Pixels>,
    scroll: Scroll,
    p: Point<Pixels>,
    cx: &App,
) -> bool {
    press_with(Metrics::new(cx), axis, bounds, scroll, p).is_some()
}

/// Paint a faint track with the thumb on it along `axis` of `bounds`, for as
/// long as `scroll` overflows. The track is stronger while `active`: under
/// the pointer or being dragged.
pub(crate) fn paint_track(
    window: &mut Window,
    cx: &App,
    axis: Axis,
    bounds: Bounds<Pixels>,
    scroll: Scroll,
    active: bool,
    color: Hsla,
) {
    let metrics = Metrics::new(cx);
    if thumb_bounds(axis, bounds, scroll, metrics).is_none() {
        return;
    }
    let opacity = if active {
        ACTIVE_TRACK_OPACITY
    } else {
        TRACK_OPACITY
    };
    window.paint_quad(
        fill(
            track_bounds(axis, bounds, metrics),
            color.opacity(color.a * opacity),
        )
        .corner_radii(metrics.thickness / 2.),
    );
    paint_thumb(window, cx, axis, bounds, scroll, color);
}

fn paint_thumb(
    window: &mut Window,
    cx: &App,
    axis: Axis,
    bounds: Bounds<Pixels>,
    scroll: Scroll,
    color: Hsla,
) {
    let metrics = Metrics::new(cx);
    if let Some(thumb) = thumb_bounds(axis, bounds, scroll, metrics) {
        window.paint_quad(fill(thumb, color).corner_radii(metrics.thickness / 2.));
    }
}

/// The length of `bounds` along `axis`.
fn track_length(axis: Axis, bounds: Bounds<Pixels>) -> f32 {
    match axis {
        Axis::Vertical => f32::from(bounds.size.height),
        Axis::Horizontal => f32::from(bounds.size.width),
    }
}

/// The position of `p` along `axis`.
fn along(axis: Axis, p: Point<Pixels>) -> f32 {
    match axis {
        Axis::Vertical => f32::from(p.y),
        Axis::Horizontal => f32::from(p.x),
    }
}

fn thumb_length(track: f32, scroll: Scroll, min_length: f32) -> f32 {
    (track * scroll.visible / scroll.total)
        .max(min_length)
        .min(track)
}

/// The track along `axis` of `bounds`, inset by the gap from its edge.
fn track_bounds(axis: Axis, bounds: Bounds<Pixels>, metrics: Metrics) -> Bounds<Pixels> {
    let Metrics { thickness, gap, .. } = metrics;
    match axis {
        Axis::Vertical => Bounds {
            origin: point(
                bounds.origin.x + bounds.size.width - thickness - gap,
                bounds.origin.y,
            ),
            size: size(thickness, bounds.size.height),
        },
        Axis::Horizontal => Bounds {
            origin: point(
                bounds.origin.x,
                bounds.origin.y + bounds.size.height - thickness - gap,
            ),
            size: size(bounds.size.width, thickness),
        },
    }
}

/// Where the pointer takes the bar: its track out to the edge.
fn hit_bounds(axis: Axis, bounds: Bounds<Pixels>, metrics: Metrics) -> Bounds<Pixels> {
    let mut hit = track_bounds(axis, bounds, metrics);
    match axis {
        Axis::Vertical => hit.size.width += metrics.gap,
        Axis::Horizontal => hit.size.height += metrics.gap,
    }
    hit
}

/// The thumb's bounds along `axis` of `bounds`, or `None` while everything
/// fits.
fn thumb_bounds(
    axis: Axis,
    bounds: Bounds<Pixels>,
    scroll: Scroll,
    metrics: Metrics,
) -> Option<Bounds<Pixels>> {
    let Scroll {
        offset,
        total,
        visible,
    } = scroll;
    if total <= visible || visible <= 0. {
        return None;
    }
    let track = track_length(axis, bounds);
    let length = thumb_length(track, scroll, metrics.min_length);
    let start = (offset / (total - visible)).clamp(0., 1.) * (track - length);
    let track = track_bounds(axis, bounds, metrics);
    Some(match axis {
        Axis::Vertical => Bounds {
            origin: point(track.origin.x, track.origin.y + px(start)),
            size: size(metrics.thickness, px(length)),
        },
        Axis::Horizontal => Bounds {
            origin: point(track.origin.x + px(start), track.origin.y),
            size: size(px(length), metrics.thickness),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thumb_shows_while_scrolling_and_fades_after() {
        let start = Instant::now();
        let at = |millis: u64| start + Duration::from_millis(millis);
        let mut fade = ScrollFade::default();
        assert_eq!(fade.opacity(0., at(0)), (0., false));
        assert_eq!(fade.opacity(0., at(50)), (0., false));
        assert_eq!(fade.opacity(10., at(100)), (1., true));
        assert_eq!(fade.opacity(10., at(500)), (1., true));
        let (halfway, animating) = fade.opacity(10., at(100 + 700 + 150));
        assert!(animating && (halfway - 0.5).abs() < 0.01);
        assert_eq!(fade.opacity(10., at(100 + 700 + 300)), (0., false));
        assert_eq!(fade.opacity(11., at(2000)), (1., true));
    }

    const METRICS: Metrics = Metrics {
        min_length: 24.,
        thickness: px(6.),
        gap: px(2.),
    };

    fn pane() -> Bounds<Pixels> {
        Bounds {
            origin: point(px(10.), px(20.)),
            size: size(px(200.), px(100.)),
        }
    }

    fn scroll(offset: f32) -> Scroll {
        Scroll {
            offset,
            total: 400.,
            visible: 200.,
        }
    }

    #[test]
    fn the_thumb_follows_the_offset_along_its_axis_and_hides_when_all_fits() {
        let thumb = |axis, offset| thumb_bounds(axis, pane(), scroll(offset), METRICS).unwrap();
        let across = thumb(Axis::Horizontal, 100.);
        assert_eq!(across.origin, point(px(10. + 50.), px(20. + 100. - 8.)));
        assert_eq!(across.size, size(px(100.), px(6.)));
        let down = thumb(Axis::Vertical, 400.);
        assert_eq!(down.origin, point(px(10. + 200. - 8.), px(20. + 50.)));
        assert_eq!(down.size, size(px(6.), px(50.)));
        let none = |scroll| thumb_bounds(Axis::Horizontal, pane(), scroll, METRICS);
        assert!(
            none(Scroll {
                offset: 0.,
                total: 200.,
                visible: 200.
            })
            .is_none()
        );
        assert!(
            none(Scroll {
                offset: 0.,
                total: 100.,
                visible: 0.
            })
            .is_none()
        );
    }

    #[test]
    fn the_pointer_takes_the_thumb_and_the_track_beside_it() {
        // The horizontal bar's thumb is x 10..110 at offset 0, y 112..118.
        let press = |x, y| {
            press_with(
                METRICS,
                Axis::Horizontal,
                pane(),
                scroll(0.),
                point(px(x), px(y)),
            )
        };
        let grabbed = press(40., 115.).unwrap();
        assert_eq!(grabbed.grab, 30.);
        // On the track past the thumb, and in the gap below it, the thumb
        // is held by its middle.
        assert_eq!(press(150., 115.).unwrap().grab, 50.);
        assert_eq!(press(150., 119.).unwrap().grab, 50.);
        assert!(press(150., 105.).is_none());
        assert!(press(150., 121.).is_none());
        assert!(
            press_with(
                METRICS,
                Axis::Horizontal,
                pane(),
                Scroll {
                    offset: 0.,
                    total: 100.,
                    visible: 200.
                },
                point(px(40.), px(115.))
            )
            .is_none()
        );
    }

    #[test]
    fn dragging_maps_the_thumb_onto_the_scroll_range() {
        let drag = press_with(
            METRICS,
            Axis::Horizontal,
            pane(),
            scroll(0.),
            point(px(40.), px(115.)),
        )
        .unwrap();
        let offset = |x| drag.offset_with(METRICS, pane(), scroll(0.), point(px(x), px(115.)));
        // The thumb is 100 of 200 long, so 100 px of travel covers the
        // 200 px of scroll.
        assert_eq!(offset(40.), 0.);
        assert_eq!(offset(90.), 100.);
        assert_eq!(offset(1000.), 200.);
        assert_eq!(offset(-1000.), 0.);
        let vertical = Drag {
            axis: Axis::Vertical,
            grab: 0.,
        };
        assert_eq!(
            vertical.offset_with(METRICS, pane(), scroll(0.), point(px(0.), px(20. + 25.))),
            100.
        );
    }
}
