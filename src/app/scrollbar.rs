//! The overlay scrollbars of editors and terminals: a thin rounded thumb at
//! the right edge, and for sideways scrolling at the bottom edge, that shows
//! while its content scrolls and fades out after. Editors instead keep a
//! thumb on a faint track in view whenever their text overflows.

use std::time::{Duration, Instant};

use gpui::{App, Bounds, Hsla, Pixels, Window, fill, point, px, size};

use super::zoom;

/// How long the thumb stays fully visible after the content last moved.
const HOLD: Duration = Duration::from_millis(700);
/// How long the thumb takes to fade out after that.
const FADE: Duration = Duration::from_millis(300);
/// The thumb's width and its gap to the right edge, at 100% zoom.
const THUMB_WIDTH: f32 = 8.;
const THUMB_GAP: f32 = 2.;
/// How strong a track is next to its thumb.
const TRACK_OPACITY: f32 = 0.4;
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

/// Paint a faint track with the thumb on it along `axis` of `bounds`, for as
/// long as `scroll` overflows.
pub(crate) fn paint_track(
    window: &mut Window,
    cx: &App,
    axis: Axis,
    bounds: Bounds<Pixels>,
    scroll: Scroll,
    color: Hsla,
) {
    if scroll.total <= scroll.visible || scroll.visible <= 0. {
        return;
    }
    let thickness = zoom::scaled(THUMB_WIDTH, cx);
    let gap = zoom::scaled(THUMB_GAP, cx);
    let track = match axis {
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
    };
    window.paint_quad(
        fill(track, color.opacity(color.a * TRACK_OPACITY)).corner_radii(thickness / 2.),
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
    let thickness = zoom::scaled(THUMB_WIDTH, cx);
    let thumb = thumb_bounds(
        axis,
        bounds,
        scroll,
        f32::from(zoom::scaled(MIN_THUMB_LENGTH, cx)),
        thickness,
        zoom::scaled(THUMB_GAP, cx),
    );
    if let Some(thumb) = thumb {
        window.paint_quad(fill(thumb, color).corner_radii(thickness / 2.));
    }
}

/// The thumb's bounds along `axis` of `bounds`, or `None` while everything
/// fits. `min_length` is its shortest length, `thickness` its width across
/// the axis, and `gap` its distance to the edge.
fn thumb_bounds(
    axis: Axis,
    bounds: Bounds<Pixels>,
    scroll: Scroll,
    min_length: f32,
    thickness: Pixels,
    gap: Pixels,
) -> Option<Bounds<Pixels>> {
    let Scroll {
        offset,
        total,
        visible,
    } = scroll;
    if total <= visible || visible <= 0. {
        return None;
    }
    let track = match axis {
        Axis::Vertical => f32::from(bounds.size.height),
        Axis::Horizontal => f32::from(bounds.size.width),
    };
    let length = (track * visible / total).max(min_length);
    let start = (track * offset / total).min(track - length).max(0.);
    Some(match axis {
        Axis::Vertical => Bounds {
            origin: point(
                bounds.origin.x + bounds.size.width - thickness - gap,
                bounds.origin.y + px(start),
            ),
            size: size(thickness, px(length)),
        },
        Axis::Horizontal => Bounds {
            origin: point(
                bounds.origin.x + px(start),
                bounds.origin.y + bounds.size.height - thickness - gap,
            ),
            size: size(px(length), thickness),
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

    #[test]
    fn the_thumb_follows_the_offset_along_its_axis_and_hides_when_all_fits() {
        let bounds = Bounds {
            origin: point(px(10.), px(20.)),
            size: size(px(200.), px(100.)),
        };
        let scroll = |offset| Scroll {
            offset,
            total: 400.,
            visible: 200.,
        };
        let thumb =
            |axis, offset| thumb_bounds(axis, bounds, scroll(offset), 24., px(6.), px(2.)).unwrap();
        let across = thumb(Axis::Horizontal, 100.);
        assert_eq!(across.origin, point(px(10. + 50.), px(20. + 100. - 8.)));
        assert_eq!(across.size, size(px(100.), px(6.)));
        let down = thumb(Axis::Vertical, 400.);
        assert_eq!(down.origin, point(px(10. + 200. - 8.), px(20. + 50.)));
        assert_eq!(down.size, size(px(6.), px(50.)));
        let none = |scroll| thumb_bounds(Axis::Horizontal, bounds, scroll, 24., px(6.), px(2.));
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
}
