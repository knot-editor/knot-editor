//! The row a hidden fold shows in place of its lines: a band with an icon
//! button that reveals lines above it, one that reveals lines below it, and
//! the label, a text button that reveals them all. Painting and pointer hits share this
//! layout, in pixels from the left of the text area.

use std::ops::Range;

use knot_model::editor::FoldReveal;

/// One visible gap row, copied out for one paint.
pub(super) struct GapPaint {
    /// The document row it paints at.
    pub(super) index: usize,
    /// The hidden lines it stands for.
    pub(super) lines: Range<usize>,
    pub(super) line_count: usize,
}

/// One pointer target in a gap row.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct GapButton {
    pub(super) reveal: FoldReveal,
    /// The icon the button paints; the label button has none.
    pub(super) icon: Option<&'static str>,
    /// The button's extent across the row, the label's included.
    pub(super) x: Range<f32>,
}

/// The text a gap row shows after its icon.
pub(super) fn gap_label(lines: &Range<usize>) -> String {
    match lines.len() {
        1 => "⋯ 1 hidden line".to_owned(),
        count => format!("⋯ {count} hidden lines"),
    }
}

/// The side of an icon in a row of `line_height`.
pub(super) fn gap_icon_size(line_height: f32, scale: f32) -> f32 {
    (line_height - 6. * scale).max(1.)
}

/// The padding around an icon, inside its button.
pub(super) fn gap_padding(scale: f32) -> f32 {
    4. * scale
}

/// The buttons of the gap over `lines` in a text of `line_count` lines: no
/// reveal above at the start of the text, and none below at its end.
pub(super) fn gap_buttons(
    lines: &Range<usize>,
    line_count: usize,
    line_height: f32,
    cell_width: f32,
    scale: f32,
) -> Vec<GapButton> {
    let icon = gap_icon_size(line_height, scale) + 2. * gap_padding(scale);
    let mut x = 6. * scale;
    let mut buttons = Vec::new();
    let mut push = |reveal, icon_name, width: f32| {
        buttons.push(GapButton {
            reveal,
            icon: icon_name,
            x: x..x + width,
        });
        x += width;
    };
    if lines.start > 0 {
        push(FoldReveal::Above, Some("fold.reveal-above"), icon);
    }
    if lines.end < line_count {
        push(FoldReveal::Below, Some("fold.reveal-below"), icon);
    }
    let label = gap_label(lines).chars().count() as f32 * cell_width + 2. * gap_padding(scale);
    push(FoldReveal::All, None, label);
    buttons
}

/// What a button's tooltip says when it reveals `count` lines at a time.
pub(super) fn gap_tooltip(reveal: FoldReveal, lines: &Range<usize>, count: usize) -> String {
    let plural = |n: usize| if n == 1 { "line" } else { "lines" };
    match reveal {
        FoldReveal::Above => {
            let n = count.min(lines.len());
            format!("Show {n} more {} above", plural(n))
        }
        FoldReveal::Below => {
            let n = count.min(lines.len());
            format!("Show {n} more {} below", plural(n))
        }
        FoldReveal::All => {
            let n = lines.len();
            format!("Show all {n} hidden {}", plural(n))
        }
    }
}

/// The reveal the button at `x` runs, if one is there.
pub(super) fn gap_button_at(buttons: &[GapButton], x: f32) -> Option<FoldReveal> {
    buttons
        .iter()
        .find(|button| button.x.contains(&x))
        .map(|button| button.reveal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reveals(lines: Range<usize>, count: usize) -> Vec<FoldReveal> {
        gap_buttons(&lines, count, 20., 8., 1.)
            .iter()
            .map(|button| button.reveal)
            .collect()
    }

    #[test]
    fn edge_gaps_offer_only_the_reveal_that_has_context() {
        use FoldReveal::*;
        assert_eq!(reveals(5..30, 100), [Above, Below, All]);
        assert_eq!(reveals(0..30, 100), [Below, All]);
        assert_eq!(reveals(5..100, 100), [Above, All]);
        assert_eq!(reveals(0..100, 100), [All]);
    }

    #[test]
    fn buttons_tile_the_row_from_the_left_and_the_label_is_the_last() {
        let buttons = gap_buttons(&(5..30), 100, 20., 8., 1.);
        assert_eq!(buttons[0].x.start, 6.);
        assert!(
            buttons
                .windows(2)
                .all(|pair| pair[0].x.end == pair[1].x.start)
        );
        let last = buttons.last().unwrap();
        assert!(last.x.end - last.x.start > 15. * 8.);
        assert_eq!(last.icon, None);
        assert_eq!(
            gap_button_at(&buttons, buttons[1].x.start),
            Some(FoldReveal::Below)
        );
        assert_eq!(gap_button_at(&buttons, last.x.end), None);
        assert_eq!(gap_button_at(&buttons, 1.), None);
    }

    #[test]
    fn tooltips_say_how_many_lines_a_button_shows() {
        let lines = 5..30;
        assert_eq!(
            gap_tooltip(FoldReveal::Above, &lines, 20),
            "Show 20 more lines above"
        );
        assert_eq!(
            gap_tooltip(FoldReveal::Below, &(5..8), 20),
            "Show 3 more lines below"
        );
        assert_eq!(
            gap_tooltip(FoldReveal::All, &lines, 20),
            "Show all 25 hidden lines"
        );
        assert_eq!(
            gap_tooltip(FoldReveal::All, &(5..6), 20),
            "Show all 1 hidden line"
        );
    }

    #[test]
    fn the_label_counts_the_hidden_lines() {
        assert_eq!(gap_label(&(3..4)), "⋯ 1 hidden line");
        assert_eq!(gap_label(&(3..28)), "⋯ 25 hidden lines");
    }
}
