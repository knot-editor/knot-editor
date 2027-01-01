//! Trimming trailing whitespace and the final newline.

use super::*;
use crate::buffer::fixture_owner;
use knot_protocol::{ByteRange, ContributionChange, EditorContribution};

const TRIM: &str = "editor.trim-trailing-whitespace";

fn trim_all() -> EditorSettings {
    EditorSettings {
        trim_trailing_whitespace: TrimTrailingWhitespace::All,
        ..EditorSettings::default()
    }
}

/// Run `action` on an editor over `model` with the caret at `caret`; returns
/// the text after it, the caret then, and the text after one undo.
fn run(
    model: BufferModel,
    caret: Position,
    action: impl FnOnce(&mut Fixture),
) -> (String, Position, String) {
    let mut fixture = Fixture::over(model, trim_all());
    fixture.place(caret, caret);
    action(&mut fixture);
    let after = fixture.text();
    let position = fixture.editor.caret();
    fixture.run("editor.undo");
    (after, position, fixture.text())
}

fn clean(text: &str, caret: Position) -> (String, Position) {
    let (after, position, undone) = run(BufferModel::from_text(text), caret, |fixture| {
        fixture.editor.clean_up_for_save(&mut fixture.buffer);
    });
    if after != text {
        assert_eq!(undone, text, "one undo restores {text:?}");
    }
    (after, position)
}

#[test]
fn save_trims_spaces_and_tabs_but_not_the_cursor_line() {
    assert_eq!(
        clean("a  \nb\t \n  c  \nd\n", (2, 5)),
        ("a\nb\n  c  \nd\n".into(), (2, 5))
    );
}

#[test]
fn save_keeps_crlf_terminators() {
    assert_eq!(
        clean("a  \r\nb \r\nc", (2, 0)),
        ("a\r\nb\r\nc\r\n".into(), (2, 0))
    );
}

#[test]
fn save_appends_the_buffers_terminator_to_a_text_without_one() {
    assert_eq!(clean("a\nb", (0, 0)), ("a\nb\n".into(), (0, 0)));
    assert_eq!(clean("a\r\nb", (0, 0)), ("a\r\nb\r\n".into(), (0, 0)));
    // A caret at the end stays before the new terminator.
    assert_eq!(clean("a\nb", (1, 1)), ("a\nb\n".into(), (1, 1)));
}

#[test]
fn save_leaves_final_newlines_and_empty_buffers_alone() {
    for text in ["", "a\n", "a\r\n", "a\n\n\n", "\n"] {
        assert_eq!(clean(text, (0, 0)).0, text);
    }
}

#[test]
fn save_trims_the_last_line_and_ends_it_in_one_edit() {
    assert_eq!(clean("a\nb  ", (0, 0)), ("a\nb\n".into(), (0, 0)));
    assert_eq!(clean("a\n  ", (0, 0)), ("a\n".into(), (0, 0)));
}

#[test]
fn save_cleanup_follows_the_settings() {
    let settings = EditorSettings {
        trim_trailing_whitespace: TrimTrailingWhitespace::Off,
        insert_final_newline: false,
        ..EditorSettings::default()
    };
    let mut fixture = Fixture::over(BufferModel::from_text("a  \nb"), settings);
    fixture.editor.clean_up_for_save(&mut fixture.buffer);
    assert_eq!(fixture.text(), "a  \nb");
}

#[test]
fn trim_command_trims_every_line_including_the_cursors_as_one_undo_step() {
    let (after, position, undone) = run(BufferModel::from_text("a  \nb \nc"), (1, 2), |fixture| {
        assert!(fixture.run(TRIM));
    });
    assert_eq!(after, "a\nb\nc");
    assert_eq!(position, (1, 1));
    assert_eq!(undone, "a  \nb \nc");
}

#[test]
fn cleanup_does_nothing_to_a_read_only_model() {
    let (after, _, _) = run(
        BufferModel::from_read_only_text("a  \nb"),
        (0, 0),
        |fixture| {
            fixture.editor.clean_up_for_save(&mut fixture.buffer);
            fixture.run(TRIM);
        },
    );
    assert_eq!(after, "a  \nb");
}

/// A fixture over `text` that trims modified lines, with the lines of each
/// `(range, change)` published as change contributions.
fn modified_fixture(text: &str, changes: &[(Range<usize>, ContributionChange)]) -> Fixture {
    let mut fixture = Fixture::over(BufferModel::from_text(text), EditorSettings::default());
    let contributions = changes
        .iter()
        .map(|(range, change)| EditorContribution {
            range: ByteRange {
                start_byte_offset: range.start,
                end_byte_offset: range.end,
            },
            decoration: None,
            gutter: None,
            command: None,
            change: Some(*change),
            virtual_text: None,
        })
        .collect::<Vec<_>>();
    let revision = fixture.buffer.revision();
    fixture
        .buffer
        .replace_contributions(fixture_owner(), &contributions, revision)
        .unwrap();
    fixture
}

#[test]
fn modified_trims_only_lines_inside_added_and_modified_changes() {
    // Each line is four bytes: 0..4, 4..8, 8..12, 12..16.
    let mut fixture = modified_fixture(
        "a  \nb  \nc  \nd  \n",
        &[
            (4..8, ContributionChange::Added),
            (12..15, ContributionChange::Modified),
        ],
    );
    fixture.place((0, 0), (0, 0));
    fixture.editor.clean_up_for_save(&mut fixture.buffer);
    assert_eq!(fixture.text(), "a  \nb\nc  \nd\n");
}

#[test]
fn modified_ignores_removed_changes_and_keeps_the_cursor_line() {
    let mut fixture = modified_fixture(
        "a  \nb  \nc  \n",
        &[
            (0..4, ContributionChange::Removed),
            (4..12, ContributionChange::Added),
        ],
    );
    fixture.place((1, 3), (1, 3));
    fixture.editor.clean_up_for_save(&mut fixture.buffer);
    assert_eq!(fixture.text(), "a  \nb  \nc\n");
}

#[test]
fn modified_without_changes_trims_nothing() {
    let mut fixture = modified_fixture("a  \nb  \n", &[]);
    fixture.editor.clean_up_for_save(&mut fixture.buffer);
    assert_eq!(fixture.text(), "a  \nb  \n");
}

#[test]
fn modified_without_an_editor_trims_changed_lines_including_the_cursors() {
    let mut fixture = modified_fixture("a  \nb  \n", &[(4..8, ContributionChange::Added)]);
    fixture.editor.clean_up_all_for_save(&mut fixture.buffer);
    assert_eq!(fixture.text(), "a  \nb\n");
}

#[test]
fn modified_ranges_follow_edits_made_after_publication() {
    let mut fixture = modified_fixture("a  \nb  \nc  \n", &[(4..8, ContributionChange::Added)]);
    fixture.place((0, 0), (0, 0));
    fixture.type_text("new\n");
    fixture.place((3, 0), (3, 0));
    fixture.editor.clean_up_for_save(&mut fixture.buffer);
    assert_eq!(fixture.text(), "new\na  \nb\nc  \n");
}
