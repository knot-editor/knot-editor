use std::ops::Range;

use super::super::{
    BufferModel, ContributionProjection, ContributionSource, ResolvedEditorContribution, Row,
    decoration_fills, project_contributions,
};
use knot_protocol::{ByteRange, Decoration, DecorationStyle, GutterMark, GutterStyle};

use DecorationStyle::{Background, Line};

fn row(line: usize, range: Range<usize>, last: bool) -> Row {
    Row {
        index: 0,
        line,
        range,
        last,
        indent: 0,
    }
}

/// The backgrounds `decorations` on `text` paint on `rows`, as each fill's
/// row position, columns, and key.
fn fills(
    text: &str,
    decorations: &[(Range<usize>, &str, DecorationStyle)],
    rows: &[Row],
) -> Vec<(usize, Option<Range<usize>>, String)> {
    let model = BufferModel::from_text(text);
    let contributions = decorations
        .iter()
        .map(|(range, key, style)| ResolvedEditorContribution {
            range: ByteRange {
                start_byte_offset: range.start,
                end_byte_offset: range.end,
            },
            source: ContributionSource::fixture(),
            decoration: Some(Decoration::new(key, *style)),
            gutter: None,
            command: None,
            change: None,
            virtual_text: None,
        })
        .collect();
    let ContributionProjection { decorations, .. } = project_contributions(&model, contributions);
    decoration_fills(&decorations, rows)
        .into_iter()
        .map(|fill| (fill.row, fill.columns, fill.key.to_owned()))
        .collect()
}

#[test]
fn a_background_ends_at_the_text_on_each_row_it_crosses() {
    // "one two three" wraps after "one two ".
    let rows = [row(0, 0..8, false), row(0, 8..13, true), row(1, 0..1, true)];
    assert_eq!(
        fills("one two three\nx", &[(4..11, "match", Background)], &rows),
        [
            (0, Some(4..8), "match".into()),
            (1, Some(8..11), "match".into())
        ]
    );
    // Continuing onto the next line still stops at the text, not the edge.
    assert_eq!(
        fills("one two three\nx", &[(4..15, "match", Background)], &rows),
        [
            (0, Some(4..8), "match".into()),
            (1, Some(8..13), "match".into()),
            (2, Some(0..1), "match".into()),
        ]
    );
}

#[test]
fn a_line_decoration_bands_every_row_of_its_lines_including_blank_ones() {
    let text = "a b c\n\nd\ne";
    let rows = [
        row(0, 0..2, false),
        row(0, 2..5, true),
        row(1, 0..0, true),
        row(2, 0..1, true),
        row(3, 0..1, true),
    ];
    // From the start of line 0 to the start of line 2 covers lines 0 and 1.
    assert_eq!(
        fills(text, &[(0..7, "diff", Line)], &rows),
        [
            (0, None, "diff".into()),
            (1, None, "diff".into()),
            (2, None, "diff".into()),
        ]
    );
    // Ending inside line 2 includes it.
    assert_eq!(
        fills(text, &[(1..8, "diff", Line)], &rows)
            .iter()
            .map(|fill| fill.0)
            .collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
}

#[test]
fn an_empty_line_decoration_bands_its_line_and_an_empty_background_paints_nothing() {
    let rows = [row(0, 0..2, true), row(1, 0..2, true)];
    assert_eq!(
        fills("ab\ncd", &[(4..4, "diff", Line)], &rows),
        [(1, None, "diff".into())]
    );
    assert_eq!(fills("ab\ncd", &[(4..4, "match", Background)], &rows), []);
    // A background over a blank line paints nothing on it.
    let rows = [row(0, 0..2, true), row(1, 0..0, true), row(2, 0..2, true)];
    assert_eq!(
        fills("ab\n\ncd", &[(0..6, "match", Background)], &rows),
        [
            (0, Some(0..2), "match".into()),
            (2, Some(0..2), "match".into())
        ]
    );
}

#[test]
fn bands_paint_beneath_backgrounds_and_severity_keys_paint_last() {
    let rows = [row(0, 0..3, true)];
    assert_eq!(
        fills(
            "abc",
            &[
                (0..3, "error", Background),
                (0..3, "warning", Line),
                (0..3, "match", Background),
                (0..3, "diff", Line),
            ],
            &rows,
        ),
        [
            (0, None, "diff".into()),
            (0, None, "warning".into()),
            (0, Some(0..3), "match".into()),
            (0, Some(0..3), "error".into()),
        ]
    );
}

mod view {
    use knot_protocol::{EditorContribution, ExtensionId, ExtensionKey, ExtensionLifecycleId};

    use super::super::Fixture;
    use super::*;
    use crate::buffer::ContributionError;
    use crate::editor::{EditorSettings, EditorState, ViewDecoration};

    fn owner(extension: u64) -> ExtensionKey {
        ExtensionKey::new(ExtensionId::new(extension), ExtensionLifecycleId::new(1))
    }

    fn item(range: Range<usize>, key: &str) -> ViewDecoration {
        ViewDecoration {
            range: ByteRange {
                start_byte_offset: range.start,
                end_byte_offset: range.end,
            },
            decoration: Some(Decoration::new(key, Background)),
            gutter: None,
            virtual_text: None,
        }
    }

    /// The painted decorations as (line, columns, key), in paint order.
    fn painted(editor: &EditorState) -> Vec<(usize, Range<usize>, String)> {
        editor
            .decorations()
            .iter()
            .map(|d| (d.line, d.start..d.end, d.key.clone()))
            .collect()
    }

    #[test]
    fn view_decorations_follow_edits_and_vanish_with_their_text() {
        let mut f = Fixture::new("foo bar\nbaz");
        let revision = f.buffer.revision();
        f.editor
            .set_decorations(owner(1), &[item(4..7, "match")], revision, &mut f.buffer)
            .unwrap();
        assert_eq!(painted(&f.editor), [(0, 4..7, "match".into())]);

        f.buffer.replace(0..0, "xx").unwrap();
        f.editor.buffer_changed(&mut f.buffer);
        assert_eq!(painted(&f.editor), [(0, 6..9, "match".into())]);

        f.buffer.replace(5..10, "").unwrap();
        f.editor.buffer_changed(&mut f.buffer);
        assert_eq!(painted(&f.editor), []);
    }

    #[test]
    fn view_decorations_paint_only_in_their_view_above_equal_buffer_ones() {
        let mut f = Fixture::new("foo bar");
        let mut other = EditorState::new("editor", EditorSettings::default(), &mut f.buffer);
        let revision = f.buffer.revision();
        let contribution = |range: Range<usize>, key: &str| EditorContribution {
            range: ByteRange {
                start_byte_offset: range.start,
                end_byte_offset: range.end,
            },
            decoration: Some(Decoration::new(key, Background)),
            gutter: None,
            command: None,
            change: None,
            virtual_text: None,
        };
        f.buffer
            .replace_contributions(
                ContributionSource::fixture(),
                &[contribution(0..3, "error"), contribution(0..3, "find")],
                revision,
            )
            .unwrap();
        f.editor
            .set_decorations(owner(2), &[item(0..3, "word")], revision, &mut f.buffer)
            .unwrap();
        f.editor.buffer_changed(&mut f.buffer);
        other.buffer_changed(&mut f.buffer);
        assert_eq!(
            painted(&f.editor),
            [
                (0, 0..3, "find".into()),
                (0, 0..3, "word".into()),
                (0, 0..3, "error".into()),
            ]
        );
        assert_eq!(
            painted(&other),
            [(0, 0..3, "find".into()), (0, 0..3, "error".into())]
        );
    }

    #[test]
    fn a_rejected_replacement_keeps_the_previous_set() {
        let mut f = Fixture::new("foo bar");
        let revision = f.buffer.revision();
        f.editor
            .set_decorations(owner(1), &[item(0..3, "word")], revision, &mut f.buffer)
            .unwrap();
        let stale =
            f.editor
                .set_decorations(owner(1), &[item(4..7, "word")], revision + 1, &mut f.buffer);
        assert_eq!(stale, Err(ContributionError::RevisionConflict));
        let outside =
            f.editor
                .set_decorations(owner(1), &[item(4..70, "word")], revision, &mut f.buffer);
        assert_eq!(outside, Err(ContributionError::InvalidRange));
        assert_eq!(painted(&f.editor), [(0, 0..3, "word".into())]);

        f.editor
            .set_decorations(owner(1), &[], revision, &mut f.buffer)
            .unwrap();
        assert_eq!(painted(&f.editor), []);
    }

    #[test]
    fn each_lifecycle_owns_its_set_and_teardown_removes_only_its_own() {
        let mut f = Fixture::new("foo bar");
        let revision = f.buffer.revision();
        f.editor
            .set_decorations(owner(1), &[item(0..3, "one")], revision, &mut f.buffer)
            .unwrap();
        f.editor
            .set_decorations(owner(2), &[item(4..7, "two")], revision, &mut f.buffer)
            .unwrap();
        f.editor
            .set_decorations(owner(1), &[item(4..7, "one")], revision, &mut f.buffer)
            .unwrap();
        assert_eq!(
            painted(&f.editor),
            [(0, 4..7, "two".into()), (0, 4..7, "one".into())]
        );
        f.editor.remove_owner_state(owner(1), &mut f.buffer);
        assert_eq!(painted(&f.editor), [(0, 4..7, "two".into())]);
    }

    #[test]
    fn replacing_teardown_and_closing_the_view_release_the_anchors() {
        let mut f = Fixture::new("foo bar");
        let baseline = f.buffer.anchored_range_count();
        let revision = f.buffer.revision();
        let two = [item(0..3, "word"), item(4..7, "word")];
        f.editor
            .set_decorations(owner(1), &two, revision, &mut f.buffer)
            .unwrap();
        f.editor
            .set_decorations(owner(1), &two, revision, &mut f.buffer)
            .unwrap();
        assert_eq!(f.buffer.anchored_range_count(), baseline + 2);
        f.editor.remove_owner_state(owner(1), &mut f.buffer);
        assert_eq!(f.buffer.anchored_range_count(), baseline);
        f.editor
            .set_decorations(owner(2), &two, revision, &mut f.buffer)
            .unwrap();
        // Closing the view also releases its own position.
        f.editor.release(&mut f.buffer);
        assert_eq!(f.buffer.anchored_range_count(), baseline - 1);
    }
}

mod virtual_text {
    use knot_protocol::{
        EditorContribution, ExtensionId, ExtensionKey, ExtensionLifecycleId, VirtualText,
        VirtualTextPlacement,
    };

    use super::super::Fixture;
    use super::*;
    use crate::editor::{EditorSettings, EditorState, ViewDecoration};

    fn range(range: Range<usize>) -> ByteRange {
        ByteRange {
            start_byte_offset: range.start,
            end_byte_offset: range.end,
        }
    }

    fn text(text: &str, placement: VirtualTextPlacement) -> Option<VirtualText> {
        Some(VirtualText {
            text: text.into(),
            styles: Vec::new(),
            placement,
            hover: None,
        })
    }

    fn contribution(at: Range<usize>, label: &str) -> EditorContribution {
        EditorContribution {
            range: range(at),
            decoration: None,
            gutter: None,
            command: None,
            change: None,
            virtual_text: text(label, VirtualTextPlacement::EndOfLine),
        }
    }

    /// Every line's virtual texts as (line, text).
    fn drawn(editor: &EditorState, lines: usize) -> Vec<(usize, String)> {
        (0..lines)
            .flat_map(|line| editor.virtual_texts(line))
            .map(|text| (text.line, text.text.clone()))
            .collect()
    }

    fn contribute(f: &mut Fixture, items: &[EditorContribution]) {
        let revision = f.buffer.revision();
        f.buffer
            .replace_contributions(ContributionSource::fixture(), items, revision)
            .unwrap();
        f.editor.buffer_changed(&mut f.buffer);
    }

    #[test]
    fn virtual_text_draws_on_the_range_s_last_line_in_contribution_order() {
        let mut f = Fixture::new("one\ntwo\nthree");
        contribute(
            &mut f,
            &[
                contribution(0..6, "a"),
                contribution(4..5, "b"),
                // Ending at column 0 of a later line leaves that line out.
                contribution(4..8, "c"),
            ],
        );
        assert_eq!(
            drawn(&f.editor, 3),
            [(1, "a".into()), (1, "b".into()), (1, "c".into())]
        );
        assert_eq!(
            f.editor.virtual_texts(1)[0].placement,
            VirtualTextPlacement::EndOfLine
        );
    }

    #[test]
    fn virtual_text_follows_edits_and_goes_with_its_range_or_lifecycle() {
        let mut f = Fixture::new("one\ntwo");
        contribute(&mut f, &[contribution(4..7, "x")]);
        f.buffer.replace(0..0, "zero\n").unwrap();
        f.editor.buffer_changed(&mut f.buffer);
        assert_eq!(drawn(&f.editor, 3), [(2, "x".into())]);

        let source = ContributionSource::fixture();
        assert!(
            f.buffer
                .remove_lifecycle_state(source.extension, source.lifecycle)
        );
        f.editor.buffer_changed(&mut f.buffer);
        assert_eq!(drawn(&f.editor, 3), []);

        contribute(&mut f, &[contribution(9..12, "y")]);
        f.buffer.replace(8..12, "").unwrap();
        f.editor.buffer_changed(&mut f.buffer);
        assert_eq!(drawn(&f.editor, 3), []);
    }

    #[test]
    fn view_virtual_text_draws_only_in_its_view_until_teardown() {
        let mut f = Fixture::new("one\ntwo");
        let mut other = EditorState::new("editor", EditorSettings::default(), &mut f.buffer);
        let owner = ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1));
        let revision = f.buffer.revision();
        let item = ViewDecoration {
            range: range(4..7),
            decoration: None,
            gutter: None,
            virtual_text: text("blame", VirtualTextPlacement::RightAligned),
        };
        f.editor
            .set_decorations(owner, &[item], revision, &mut f.buffer)
            .unwrap();
        other.buffer_changed(&mut f.buffer);
        assert_eq!(drawn(&f.editor, 2), [(1, "blame".into())]);
        assert_eq!(drawn(&other, 2), []);

        f.editor.remove_owner_state(owner, &mut f.buffer);
        assert_eq!(drawn(&f.editor, 2), []);
    }

    fn inline(
        at: Range<usize>,
        label: &str,
        placement: VirtualTextPlacement,
    ) -> EditorContribution {
        EditorContribution {
            virtual_text: text(label, placement),
            ..contribution(at, label)
        }
    }

    /// `text` with inline `hints`, laid out `columns` wide, wrapping with
    /// `wrap`.
    fn hinted(
        text: &str,
        hints: &[(Range<usize>, &str, VirtualTextPlacement)],
        wrap: bool,
        columns: usize,
    ) -> Fixture {
        let mut f = Fixture::over(
            BufferModel::from_text(text),
            EditorSettings {
                soft_wrap: wrap,
                ..EditorSettings::default()
            },
        );
        f.editor.lay_out_for_test(10., columns, &f.buffer);
        let items: Vec<_> = hints
            .iter()
            .map(|(at, label, placement)| inline(at.clone(), label, *placement))
            .collect();
        contribute(&mut f, &items);
        f
    }

    #[test]
    fn inline_text_sits_at_the_range_s_start_or_end_in_display_order() {
        use VirtualTextPlacement::{After, Before};
        let f = hinted(
            "one\ntwo",
            &[
                (1..5, "x", Before),
                (1..5, "y", After),
                (2..2, "b", Before),
                (2..2, "a", After),
                (2..2, "c", After),
            ],
            false,
            40,
        );
        let placed = |line| {
            f.editor
                .virtual_texts(line)
                .iter()
                .map(|text| (text.column, text.text.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            placed(0),
            [
                (1, "x".into()),
                (2, "a".into()),
                (2, "c".into()),
                (2, "b".into())
            ]
        );
        assert_eq!(placed(1), [(1, "y".into())]);
        let inlays: Vec<_> = f
            .editor
            .wrap()
            .inlays(0)
            .iter()
            .map(|inlay| (inlay.column, inlay.after))
            .collect();
        assert_eq!(inlays, [(1, false), (2, true), (2, true), (2, false)]);
    }

    #[test]
    fn the_caret_steps_over_inline_text_and_never_rests_inside_it() {
        let mut f = hinted(
            "abcdefgh\nabcd",
            &[(10..10, "xyz: ", VirtualTextPlacement::Before)],
            false,
            40,
        );
        // At the text's column the caret shows before it, and one step on
        // past the character after it.
        f.place((1, 0), (1, 0));
        assert!(f.run("editor.move-right"));
        assert_eq!(f.editor.caret(), (1, 1));
        assert_eq!(f.editor.caret_column(&f.buffer), 1);
        assert!(f.run("editor.move-right"));
        assert_eq!(f.editor.caret_column(&f.buffer), 7);
        assert!(f.run("editor.move-up"));
        assert_eq!(f.editor.caret(), (0, 7));
        // Down to a cell inside the text lands on its nearer edge.
        for (from, to) in [(4, 1), (5, 2)] {
            f.place((0, from), (0, from));
            f.editor.preferred_column = None;
            assert!(f.run("editor.move-down"));
            assert_eq!(f.editor.caret(), (1, to), "down from {from}");
        }
    }

    #[test]
    fn inline_text_wraps_and_moves_the_caret_with_its_row() {
        let mut f = hinted(
            "f(x, y)\nz",
            &[(5..5, "b: ", VirtualTextPlacement::Before)],
            true,
            8,
        );
        assert_eq!(f.editor.row(&f.buffer, 1).range, 5..7);
        f.place((0, 5), (0, 5));
        assert_eq!(f.editor.caret_row(), 1);
        assert_eq!(f.editor.caret_column(&f.buffer), 0);
        f.place((0, 6), (0, 6));
        assert!(f.run("editor.move-up"));
        assert_eq!(f.editor.caret(), (0, 4));

        // Without the text, the line fits on one row again.
        contribute(&mut f, &[]);
        assert_eq!(f.editor.row(&f.buffer, 0).range, 0..7);
    }

    #[test]
    fn typing_at_inline_text_goes_before_it_where_the_caret_shows() {
        for placement in [VirtualTextPlacement::Before, VirtualTextPlacement::After] {
            let mut f = hinted("f(x)", &[(2..2, "a: ", placement)], false, 40);
            f.place((0, 2), (0, 2));
            assert_eq!(f.editor.caret_column(&f.buffer), 2);
            f.type_text("y");
            f.editor.buffer_changed(&mut f.buffer);
            assert_eq!(f.text(), "f(yx)");
            assert_eq!(f.editor.virtual_texts(0)[0].column, 3, "{placement:?}");
            assert_eq!(f.editor.caret(), (0, 3));
            assert_eq!(f.editor.caret_column(&f.buffer), 3, "{placement:?}");
        }
    }
}

/// The gutter marks `marks` project on `text`, as each lane's
/// `(line, style, key, below)` entries: the marker lane, then the bar lane.
type Lanes = Vec<(usize, GutterStyle, String, bool)>;

fn lanes(text: &str, marks: &[(Range<usize>, &str, GutterStyle)]) -> (Lanes, Lanes) {
    let model = BufferModel::from_text(text);
    let contributions = marks
        .iter()
        .map(|(range, key, style)| ResolvedEditorContribution {
            range: ByteRange {
                start_byte_offset: range.start,
                end_byte_offset: range.end,
            },
            source: ContributionSource::fixture(),
            decoration: None,
            gutter: Some(GutterMark::new(key, *style)),
            command: None,
            change: None,
            virtual_text: None,
        })
        .collect();
    let ContributionProjection {
        gutter_markers: markers,
        gutter_bars: bars,
        ..
    } = project_contributions(&model, contributions);
    let flatten = |marks: Vec<super::super::RenderedGutterMarker>| {
        marks
            .into_iter()
            .map(|mark| (mark.line, mark.style, mark.key, mark.below))
            .collect()
    };
    (flatten(markers), flatten(bars))
}

fn entry(
    line: usize,
    style: GutterStyle,
    key: &str,
    below: bool,
) -> (usize, GutterStyle, String, bool) {
    (line, style, key.to_owned(), below)
}

#[test]
fn a_bar_claims_every_line_of_its_range() {
    let (markers, bars) = lanes("aa\nbb\ncc\ndd", &[(1..7, "diff.added", GutterStyle::Bar)]);
    assert!(markers.is_empty());
    assert_eq!(
        bars,
        [
            entry(0, GutterStyle::Bar, "diff.added", false),
            entry(1, GutterStyle::Bar, "diff.added", false),
            entry(2, GutterStyle::Bar, "diff.added", false),
        ]
    );
}

#[test]
fn a_bar_ending_at_column_zero_leaves_that_line_out() {
    // 0..6 ends at the start of line 2; an empty range still marks its line.
    let (_, bars) = lanes("aa\nbb\ncc", &[(0..6, "diff.added", GutterStyle::Bar)]);
    assert_eq!(bars.iter().map(|bar| bar.0).collect::<Vec<_>>(), [0, 1]);
    let (_, bars) = lanes("aa\nbb", &[(3..3, "diff.added", GutterStyle::Bar)]);
    assert_eq!(bars.iter().map(|bar| bar.0).collect::<Vec<_>>(), [1]);
}

#[test]
fn a_deletion_sits_above_its_start_line_or_below_the_text() {
    let (_, bars) = lanes("aa\nbb", &[(3..3, "diff.removed", GutterStyle::Deletion)]);
    assert_eq!(
        bars,
        [entry(1, GutterStyle::Deletion, "diff.removed", false)]
    );
    // At the end of a text whose last line has content, there is no line after
    // the boundary.
    let (_, bars) = lanes("aa\nbb", &[(5..5, "diff.removed", GutterStyle::Deletion)]);
    assert_eq!(
        bars,
        [entry(1, GutterStyle::Deletion, "diff.removed", true)]
    );
    // After a final newline the empty last line is the line after.
    let (_, bars) = lanes("aa\n", &[(3..3, "diff.removed", GutterStyle::Deletion)]);
    assert_eq!(
        bars,
        [entry(1, GutterStyle::Deletion, "diff.removed", false)]
    );
}

#[test]
fn lanes_compete_separately_and_the_most_severe_latest_mark_wins() {
    let (markers, bars) = lanes(
        "aa\nbb\ncc",
        &[
            (0..8, "diff.added", GutterStyle::Bar),
            (0..1, "warning", GutterStyle::Dot),
            (3..3, "diff.removed", GutterStyle::Deletion),
            (6..7, "error", GutterStyle::Bar),
            (0..1, "diff.modified", GutterStyle::Bar),
        ],
    );
    assert_eq!(markers, [entry(0, GutterStyle::Dot, "warning", false)]);
    assert_eq!(
        bars,
        [
            entry(0, GutterStyle::Bar, "diff.modified", false),
            entry(1, GutterStyle::Deletion, "diff.removed", false),
            entry(2, GutterStyle::Bar, "error", false),
        ]
    );
}

#[test]
fn a_gutter_mark_carries_its_hover_message_to_every_row_it_marks() {
    let model = BufferModel::from_text("aa\nbb\ncc");
    let mark = |hover: Option<&str>, style| GutterMark {
        hover: hover.map(Into::into),
        ..GutterMark::new("diff.added", style)
    };
    let contribution = |range: Range<usize>, gutter| ResolvedEditorContribution {
        range: ByteRange {
            start_byte_offset: range.start,
            end_byte_offset: range.end,
        },
        source: ContributionSource::fixture(),
        decoration: None,
        gutter: Some(gutter),
        command: None,
        change: None,
        virtual_text: None,
    };
    let ContributionProjection {
        gutter_markers: markers,
        gutter_bars: bars,
        ..
    } = project_contributions(
        &model,
        vec![
            contribution(0..4, mark(Some("two lines"), GutterStyle::Bar)),
            contribution(6..7, mark(Some("a dot"), GutterStyle::Dot)),
            contribution(7..8, mark(None, GutterStyle::Bar)),
        ],
    );
    let hovers = |marks: &[super::super::RenderedGutterMarker]| {
        marks
            .iter()
            .map(|mark| mark.hover.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(hovers(&markers), [Some("a dot".to_owned())]);
    assert_eq!(
        hovers(&bars),
        [
            Some("two lines".to_owned()),
            Some("two lines".to_owned()),
            None
        ]
    );
}
