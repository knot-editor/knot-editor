//! Placing the caret at a line and column.

use super::*;

fn caret_after(text: &str, line: usize, column: Option<usize>) -> Position {
    let mut f = Fixture::new(text);
    f.editor
        .set_caret_at_line_column(line, column, Reveal::Center, &mut f.buffer);
    f.editor.caret()
}

#[test]
fn caret_lands_on_the_one_based_line_and_column() {
    assert_eq!(caret_after("ab\ncd\nef", 2, Some(2)), (1, 1));
    assert_eq!(caret_after("ab\ncd\nef", 3, None), (2, 0));
    // Columns count characters, not bytes.
    assert_eq!(caret_after("日本x", 1, Some(3)), (0, "日本".len()));
}

#[test]
fn caret_is_clamped_to_the_text() {
    assert_eq!(caret_after("ab\ncd", 99, Some(1)), (1, 0));
    assert_eq!(caret_after("ab\ncd", 1, Some(99)), (0, 2));
    assert_eq!(caret_after("ab\ncd", 0, Some(0)), (0, 0));
}
