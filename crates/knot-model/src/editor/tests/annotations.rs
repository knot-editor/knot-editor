use knot_protocol::{ExtensionId, ExtensionKey, ExtensionLifecycleId};

use super::*;

fn owner(extension: u64) -> ExtensionKey {
    ExtensionKey::new(ExtensionId::new(extension), ExtensionLifecycleId::new(1))
}

fn run(lines: Range<usize>, text: &str) -> Annotation {
    Annotation {
        lines,
        text: text.into(),
        color: None,
        background: None,
        hover: None,
        command: None,
    }
}

/// The lane's runs as (lines, text).
fn lane(f: &Fixture) -> Vec<(Range<usize>, String)> {
    f.editor
        .annotations()
        .iter()
        .map(|run| (run.lines.clone(), run.text.clone()))
        .collect()
}

fn lines(items: &[(Range<usize>, &str)]) -> Vec<(Range<usize>, String)> {
    items
        .iter()
        .map(|(lines, text)| (lines.clone(), (*text).to_owned()))
        .collect()
}

fn edit(f: &mut Fixture, range: Range<usize>, text: &str) {
    f.buffer.replace(range, text).unwrap();
    f.editor.buffer_changed(&mut f.buffer);
}

/// Lines `l0` through `l4` with runs over 0..2 and 2..5.
fn annotated() -> Fixture {
    let mut f = Fixture::new("l0\nl1\nl2\nl3\nl4");
    let items = vec![run(0..2, "a"), run(2..5, "b")];
    f.editor.set_annotations(owner(1), items, &mut f.buffer);
    f
}

#[test]
fn setting_replaces_and_an_empty_list_clears() {
    let mut f = annotated();
    assert_eq!(lane(&f), lines(&[(0..2, "a"), (2..5, "b")]));
    let anchors = f.buffer.anchored_range_count();
    f.editor
        .set_annotations(owner(1), vec![run(1..3, "c")], &mut f.buffer);
    assert_eq!(lane(&f), lines(&[(1..3, "c")]));
    assert_eq!(f.buffer.anchored_range_count(), anchors - 1);
    f.editor
        .set_annotations(owner(1), Vec::new(), &mut f.buffer);
    assert!(lane(&f).is_empty());
    assert_eq!(f.buffer.anchored_range_count(), anchors - 2);
}

#[test]
fn runs_past_the_last_line_are_cut_or_dropped() {
    let mut f = Fixture::new("l0\nl1");
    let items = vec![run(1..9, "a"), run(2..4, "b")];
    f.editor.set_annotations(owner(1), items, &mut f.buffer);
    assert_eq!(lane(&f), lines(&[(1..2, "a")]));
}

#[test]
fn runs_follow_inserted_lines() {
    let mut f = annotated();
    // A line inside a run stretches it and moves the runs below.
    edit(&mut f, 3..3, "new\n");
    assert_eq!(lane(&f), lines(&[(0..3, "a"), (3..6, "b")]));
    // Enter at the end of a run's last line stretches it too.
    edit(&mut f, 9..9, "\n");
    assert_eq!(lane(&f), lines(&[(0..4, "a"), (4..7, "b")]));
}

#[test]
fn runs_shrink_with_deleted_lines_and_go_with_their_text() {
    let mut f = annotated();
    // Deleting l3 shrinks the second run.
    edit(&mut f, 9..12, "");
    assert_eq!(lane(&f), lines(&[(0..2, "a"), (2..4, "b")]));
    // Deleting all of the first run's lines consumes it.
    edit(&mut f, 0..6, "");
    assert_eq!(lane(&f), lines(&[(0..2, "b")]));
}

#[test]
fn a_run_joined_onto_an_earlier_one_starts_after_it() {
    let mut f = annotated();
    // Joining l1 and l2 puts both runs on line 1: the first keeps it.
    edit(&mut f, 5..6, "");
    assert_eq!(lane(&f), lines(&[(0..2, "a"), (2..4, "b")]));
}

#[test]
fn the_latest_set_shows_and_each_lifecycle_clears_its_own() {
    let mut f = annotated();
    f.editor
        .set_annotations(owner(2), vec![run(3..4, "other")], &mut f.buffer);
    assert_eq!(lane(&f), lines(&[(3..4, "other")]));
    f.editor.remove_owner_state(owner(2), &mut f.buffer);
    assert_eq!(lane(&f), lines(&[(0..2, "a"), (2..5, "b")]));
    f.editor.remove_owner_state(owner(1), &mut f.buffer);
    assert!(lane(&f).is_empty());
}

#[test]
fn closing_the_view_releases_its_anchors() {
    let mut buffer = BufferModel::from_text("l0\nl1");
    let before = buffer.anchored_range_count();
    let mut editor = EditorState::new("editor", EditorSettings::default(), &mut buffer);
    editor.set_annotations(owner(1), vec![run(0..2, "a")], &mut buffer);
    editor.release(&mut buffer);
    assert_eq!(buffer.anchored_range_count(), before);
    assert!(editor.annotations().is_empty());
}
