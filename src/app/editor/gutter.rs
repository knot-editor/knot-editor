//! The gutter beside the text: ordered native lanes for extension markers and
//! line numbers.

use super::*;
use crate::app::settings::{Folding, LineNumbers};

/// Width of the lane that holds extension markers.
const MARKER_LANE_WIDTH: f32 = 16.;
/// Width of the lane that holds change bars and deletion wedges.
const BAR_LANE_WIDTH: f32 = 8.;
/// Width of the lane that holds fold chevrons.
const FOLD_LANE_WIDTH: f32 = 18.;
/// Space between the bar lane and the text when folding is off.
const TEXT_GAP: f32 = 4.;
/// The most characters the annotation lane is sized for; longer text is
/// clipped.
const MAX_ANNOTATION_CELLS: usize = 40;
/// Space around the annotation text.
pub(super) const ANNOTATION_PADDING: f32 = 8.;
/// The fewest digits the line-number lane is sized for.
const MIN_NUMBER_DIGITS: usize = 2;

/// A gutter lane, which handles its own clicks and pointer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum GutterLane {
    Markers,
    /// The runs of annotation text, such as blame.
    Annotations,
    /// The line numbers and the padding between them and the text.
    Numbers,
    /// The bars and deletion wedges of contributions.
    Bars,
    /// The fold chevrons.
    Folds,
}

/// Where each gutter lane sits, as x offsets from the view's left edge.
/// A view without a gutter has no lanes, only the inset before its text.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct GutterLayout {
    pub(super) line_numbers: LineNumbers,
    pub(super) folding: Folding,
    /// The marker lane spans `0..markers_width`.
    pub(super) markers_width: f32,
    /// The annotation lane spans `markers_width..annotations_end`, right of
    /// the markers; it is empty without annotations.
    pub(super) annotations_end: f32,
    /// The right edge numbers align to; zero when numbers are off.
    pub(super) numbers_end: f32,
    /// The bar lane spans `bars_start..bars_start + bars_width`, right of the
    /// numbers; it is always reserved so text never shifts when a change
    /// appears.
    pub(super) bars_start: f32,
    pub(super) bars_width: f32,
    /// The fold lane spans `folds_start..width`; it is empty when folding is
    /// off.
    pub(super) folds_start: f32,
    pub(super) width: f32,
}

impl GutterLayout {
    /// The lanes for `line_count` lines, with digits `digit_width` wide and
    /// fixed widths multiplied by `scale`, the text's size relative to the
    /// default. The annotation lane is as wide as `annotation_cells`
    /// characters, at most 40, and absent at zero.
    pub(super) fn new(
        line_numbers: LineNumbers,
        folding: Folding,
        line_count: usize,
        annotation_cells: usize,
        digit_width: f32,
        scale: f32,
    ) -> Self {
        let markers_width = MARKER_LANE_WIDTH * scale;
        let annotations_end = match annotation_cells {
            0 => markers_width,
            cells => {
                markers_width
                    + cells.min(MAX_ANNOTATION_CELLS) as f32 * digit_width
                    + ANNOTATION_PADDING * scale
            }
        };
        let numbers_end = match line_numbers {
            LineNumbers::Off => 0.,
            LineNumbers::On | LineNumbers::Relative => {
                let digits = line_count.max(1).ilog10() as usize + 1;
                annotations_end + digits.max(MIN_NUMBER_DIGITS) as f32 * digit_width
            }
        };
        let bars_start = numbers_end.max(annotations_end);
        let bars_width = BAR_LANE_WIDTH * scale;
        let folds_start = bars_start + bars_width;
        let width = match (folding, numbers_end > 0.) {
            (Folding::Off, true) => folds_start + TEXT_GAP * scale,
            (Folding::Off, false) => folds_start,
            _ => folds_start + FOLD_LANE_WIDTH * scale,
        };
        Self {
            line_numbers,
            folding,
            markers_width,
            annotations_end,
            numbers_end,
            bars_start,
            bars_width,
            folds_start,
            width,
        }
    }

    /// The lane `x` pixels right of the view's left edge falls in.
    pub(super) fn lane_at(&self, x: f32) -> Option<GutterLane> {
        if self.markers_width == 0. || !(0. ..self.width).contains(&x) {
            None
        } else if x < self.markers_width {
            Some(GutterLane::Markers)
        } else if x < self.annotations_end {
            Some(GutterLane::Annotations)
        } else if self.folding != Folding::Off && x >= self.folds_start {
            Some(GutterLane::Folds)
        } else if (self.bars_start..self.folds_start).contains(&x) {
            Some(GutterLane::Bars)
        } else {
            Some(GutterLane::Numbers)
        }
    }

    /// The x of the fold lane's middle.
    pub(super) fn folds_center(&self) -> f32 {
        (self.folds_start + self.width) / 2.
    }

    /// The number shown beside `line`, with the cursor on `cursor_line`.
    pub(super) fn label(&self, line: usize, cursor_line: usize) -> Option<usize> {
        match self.line_numbers {
            LineNumbers::Off => None,
            LineNumbers::Relative if line != cursor_line => Some(line.abs_diff(cursor_line)),
            LineNumbers::On | LineNumbers::Relative => Some(line + 1),
        }
    }
}

/// The visible bar-lane marks and the rows each occupies: every row of a bar's
/// line, one row for a deletion wedge (the last row of its line when it sits
/// below the text). Hidden lines paint nothing.
pub(super) fn bar_marks<'a>(
    editor: &'a Editor,
    visible: &Range<usize>,
) -> Vec<(Range<usize>, &'a RenderedGutterMarker)> {
    let wrap = editor.wrap();
    editor
        .gutter_bars()
        .iter()
        .filter(|mark| !wrap.is_hidden(mark.line))
        .filter_map(|mark| {
            let rows = wrap.rows(mark.line);
            let rows = match (mark.style, mark.below) {
                (GutterStyle::Deletion, true) => rows.end - 1..rows.end,
                (GutterStyle::Deletion, false) => rows.start..rows.start + 1,
                _ => rows,
            };
            let span = rows.start.max(visible.start)..rows.end.min(visible.end);
            (!span.is_empty()).then_some((span, mark))
        })
        .collect()
}

/// The visible annotation runs and the rows each fills, which hidden lines
/// do not break.
pub(super) fn annotation_runs<'a>(
    editor: &'a Editor,
    visible: &Range<usize>,
) -> Vec<(Range<usize>, &'a knot_model::editor::Annotation)> {
    let wrap = editor.wrap();
    editor
        .annotations()
        .iter()
        .filter_map(|run| {
            let shown = |line: &usize| !wrap.is_hidden(*line);
            let first = run.lines.clone().find(shown)?;
            let last = run.lines.clone().rev().find(shown)?;
            let rows = wrap.rows(first).start..wrap.rows(last).end;
            let span = rows.start.max(visible.start)..rows.end.min(visible.end);
            (!span.is_empty()).then_some((span, run))
        })
        .collect()
}

impl EditorView {
    /// Lay the gutter out for the current settings, line count, and font.
    pub(super) fn update_gutter_layout(&mut self, window: &Window, cx: &App) {
        if !self.shows_gutter(cx) {
            self.gutter = GutterLayout {
                width: if self.rendering.framed {
                    crate::app::design_system::chrome::FRAMED_TEXT_INSET
                        * crate::app::zoom::factor(cx)
                } else {
                    crate::app::design_system::chrome::TEXT_INSET * self.metrics.scale()
                },
                ..GutterLayout::default()
            };
            return;
        }
        let editor = self.editor.read(cx);
        let scope = editor.settings_scope(self.model.read(cx), cx);
        let line_numbers = settings::editor_line_numbers(&scope, cx);
        let folding = settings::editor_folding(&scope, cx);
        let text = window.text_system();
        let font_size = self.metrics.font_size;
        let digit_width = text
            .advance(text.resolve_font(&self.font), px(font_size), '0')
            .map_or(font_size * 0.6, |advance| f32::from(advance.width));
        let annotation_cells = editor
            .annotations()
            .iter()
            .map(|run| run.text.chars().count())
            .max()
            .unwrap_or(0);
        self.gutter = GutterLayout::new(
            line_numbers,
            folding,
            editor.line_count(),
            annotation_cells,
            digit_width,
            self.metrics.scale(),
        );
    }

    /// The deletion mark whose wedge is under `position`: the bar lane within
    /// half a row of the boundary the wedge points at, on either side.
    pub(super) fn deletion_at<'a>(
        &self,
        editor: &'a Editor,
        position: Point<Pixels>,
    ) -> Option<&'a RenderedGutterMarker> {
        let line_height = self.metrics.line_height;
        let y = f32::from(position.y - self.bounds.origin.y);
        bar_marks(editor, &editor.visible_rows())
            .into_iter()
            .filter(|(_, mark)| mark.style == GutterStyle::Deletion)
            .find(|(span, mark)| {
                let row = if mark.below { span.end } else { span.start };
                let edge = (row as f32 - editor.scroll_top()) * line_height;
                (y - edge).abs() < line_height / 2.
            })
            .map(|(_, mark)| mark)
    }

    /// The tooltip hit areas over the visible marks that carry a message:
    /// each a box in the view's coordinates and the message it shows. Marks
    /// of the marker lane cover their line's first row; bars and wedges
    /// cover the rows they paint on.
    pub(super) fn gutter_hover_cells(&self, cx: &App) -> Vec<(Bounds<Pixels>, SharedString)> {
        if !self.shows_gutter(cx) {
            return Vec::new();
        }
        let editor = self.editor.read(cx);
        let rows = editor.visible_rows();
        let line_height = self.metrics.line_height;
        let cell = |rows: Range<usize>, x: f32, width: f32| Bounds {
            origin: point(
                px(x),
                px((rows.start as f32 - editor.scroll_top()) * line_height),
            ),
            size: size(px(width), px(rows.len() as f32 * line_height)),
        };
        let markers = editor
            .gutter_markers()
            .iter()
            .filter(|marker| !editor.wrap().is_hidden(marker.line))
            .filter_map(|marker| {
                let row = editor.wrap().first_row(marker.line);
                let hover = marker.hover.as_ref()?;
                rows.contains(&row).then(|| {
                    (
                        cell(row..row + 1, 0., self.gutter.markers_width),
                        hover.clone().into(),
                    )
                })
            });
        let bars = bar_marks(editor, &rows)
            .into_iter()
            .filter_map(|(span, bar)| {
                let hover = bar.hover.as_ref()?;
                Some((
                    cell(span, self.gutter.bars_start, self.gutter.bars_width),
                    hover.clone().into(),
                ))
            });
        // One area per row, as the marker lane has, not one per run.
        let annotations = annotation_runs(editor, &rows)
            .into_iter()
            .filter_map(|(span, run)| Some((span, run.hover.clone()?)))
            .flat_map(|(span, hover)| {
                span.map(move |row| {
                    (
                        cell(
                            row..row + 1,
                            self.gutter.markers_width,
                            self.gutter.annotations_end - self.gutter.markers_width,
                        ),
                        hover.clone().into(),
                    )
                })
            });
        markers.chain(bars).chain(annotations).collect()
    }

    /// The gutter lane under a window position.
    pub(super) fn gutter_lane_at(&self, position: Point<Pixels>) -> Option<GutterLane> {
        self.gutter
            .lane_at(f32::from(position.x - self.bounds.origin.x))
    }

    /// The first row of each line that starts in `rows`, with the number the
    /// gutter shows beside it and whether it is the cursor's line. A wrapped
    /// line shows its number on its first row only.
    pub(super) fn gutter_numbers(
        &self,
        editor: &Editor,
        rows: Range<usize>,
    ) -> Vec<(usize, usize, bool)> {
        if rows.is_empty() {
            return Vec::new();
        }
        let wrap = editor.wrap();
        let lines = wrap.position(rows.start).0..wrap.position(rows.end - 1).0 + 1;
        lines
            .filter(|line| !wrap.is_hidden(*line))
            .filter_map(|line| {
                let row = wrap.first_row(line);
                let label = self.gutter.label(line, editor.caret().0)?;
                rows.contains(&row)
                    .then_some((row, label, line == editor.caret().0))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ANNOTATION_PADDING, BAR_LANE_WIDTH, FOLD_LANE_WIDTH, Folding, GutterLane, GutterLayout,
        LineNumbers, MARKER_LANE_WIDTH, MAX_ANNOTATION_CELLS, TEXT_GAP,
    };

    #[test]
    fn number_lane_fits_the_digits_of_the_line_count() {
        let width =
            |lines| GutterLayout::new(LineNumbers::On, Folding::Off, lines, 0, 10., 1.).width;
        assert_eq!(width(1), width(99));
        assert_eq!(width(100) - width(99), 10.);
        assert_eq!(width(999), width(100));
        assert_eq!(width(1000) - width(999), 10.);
        assert_eq!(
            width(9),
            MARKER_LANE_WIDTH + 20. + BAR_LANE_WIDTH + TEXT_GAP
        );
        assert_eq!(
            GutterLayout::new(LineNumbers::Relative, Folding::Off, 100, 0, 10., 1.).width,
            width(100)
        );
        assert_eq!(
            GutterLayout::new(LineNumbers::Off, Folding::Off, 100, 0, 10., 1.).width,
            MARKER_LANE_WIDTH + BAR_LANE_WIDTH
        );
        let larger = GutterLayout::new(LineNumbers::On, Folding::Off, 9, 0, 15., 1.5);
        assert_eq!(larger.markers_width, MARKER_LANE_WIDTH * 1.5);
        assert_eq!(
            larger.width,
            (MARKER_LANE_WIDTH + BAR_LANE_WIDTH + TEXT_GAP) * 1.5 + 30.
        );
    }

    #[test]
    fn fold_lane_follows_the_numbers() {
        let on = GutterLayout::new(LineNumbers::On, Folding::Mouseover, 9, 0, 10., 1.);
        assert_eq!(on.bars_start, on.numbers_end);
        assert_eq!(on.folds_start, on.numbers_end + BAR_LANE_WIDTH);
        assert_eq!(on.width, on.folds_start + FOLD_LANE_WIDTH);
        assert_eq!(on.lane_at(on.numbers_end - 1.), Some(GutterLane::Numbers));
        assert_eq!(on.lane_at(on.numbers_end), Some(GutterLane::Bars));
        assert_eq!(on.lane_at(on.folds_start - 1.), Some(GutterLane::Bars));
        assert_eq!(on.lane_at(on.folds_start), Some(GutterLane::Folds));
        assert_eq!(on.lane_at(on.width), None);
        let bare = GutterLayout::new(LineNumbers::Off, Folding::Always, 9, 0, 10., 1.);
        assert_eq!(bare.bars_start, MARKER_LANE_WIDTH);
        assert_eq!(bare.folds_start, MARKER_LANE_WIDTH + BAR_LANE_WIDTH);
        assert_eq!(
            bare.width,
            MARKER_LANE_WIDTH + BAR_LANE_WIDTH + FOLD_LANE_WIDTH
        );
        assert_eq!(bare.lane_at(MARKER_LANE_WIDTH), Some(GutterLane::Bars));
        assert_eq!(bare.lane_at(bare.folds_start), Some(GutterLane::Folds));
    }

    #[test]
    fn the_bar_lane_is_reserved_in_every_setting_and_scales() {
        for numbers in [LineNumbers::On, LineNumbers::Off] {
            for folding in [Folding::Off, Folding::Always] {
                let layout = GutterLayout::new(numbers, folding, 9, 0, 10., 2.);
                assert_eq!(layout.bars_width, BAR_LANE_WIDTH * 2.);
                assert_eq!(layout.folds_start - layout.bars_start, layout.bars_width);
                assert_eq!(layout.lane_at(layout.bars_start), Some(GutterLane::Bars));
            }
        }
    }

    #[test]
    fn the_annotation_lane_sits_between_markers_and_numbers() {
        let layout =
            |cells, scale| GutterLayout::new(LineNumbers::On, Folding::Off, 9, cells, 10., scale);
        let bare = layout(0, 1.);
        assert_eq!(bare.annotations_end, bare.markers_width);
        assert_eq!(bare.lane_at(MARKER_LANE_WIDTH), Some(GutterLane::Numbers));
        let lane = layout(12, 1.);
        assert_eq!(
            lane.annotations_end,
            MARKER_LANE_WIDTH + 120. + ANNOTATION_PADDING
        );
        assert_eq!(lane.width - bare.width, 120. + ANNOTATION_PADDING);
        assert_eq!(
            lane.lane_at(MARKER_LANE_WIDTH - 1.),
            Some(GutterLane::Markers)
        );
        assert_eq!(
            lane.lane_at(MARKER_LANE_WIDTH),
            Some(GutterLane::Annotations)
        );
        assert_eq!(
            lane.lane_at(lane.annotations_end - 1.),
            Some(GutterLane::Annotations)
        );
        assert_eq!(
            lane.lane_at(lane.annotations_end),
            Some(GutterLane::Numbers)
        );
        let capped = layout(500, 1.);
        assert_eq!(
            capped.annotations_end,
            MARKER_LANE_WIDTH + MAX_ANNOTATION_CELLS as f32 * 10. + ANNOTATION_PADDING
        );
        let zoomed = layout(12, 2.);
        assert_eq!(
            zoomed.annotations_end,
            (MARKER_LANE_WIDTH + ANNOTATION_PADDING) * 2. + 120.
        );
        let no_numbers = GutterLayout::new(LineNumbers::Off, Folding::Off, 9, 12, 10., 1.);
        assert_eq!(no_numbers.bars_start, no_numbers.annotations_end);
    }

    #[test]
    fn labels_follow_the_line_number_mode() {
        let labels = |mode| {
            let layout = GutterLayout::new(mode, Folding::Off, 5, 0, 10., 1.);
            (0..5).map(|line| layout.label(line, 2)).collect::<Vec<_>>()
        };
        assert_eq!(
            labels(LineNumbers::On),
            [Some(1), Some(2), Some(3), Some(4), Some(5)]
        );
        assert_eq!(
            labels(LineNumbers::Relative),
            [Some(2), Some(1), Some(3), Some(1), Some(2)]
        );
        assert_eq!(labels(LineNumbers::Off), [None; 5]);
    }
}
