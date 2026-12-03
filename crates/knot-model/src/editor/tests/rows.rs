use super::*;

/// A line of `SHOWN_LINE_LEN - 1` ASCII bytes, then `é` across the limit,
/// then more text, and a short line after it.
fn long_line() -> String {
    format!(
        "{}é{}\nshort",
        "a".repeat(SHOWN_LINE_LEN - 1),
        "b".repeat(50)
    )
}

fn laid_out(text: &str, soft_wrap: bool) -> Fixture {
    let mut f = Fixture::over(
        BufferModel::from_text(text),
        EditorSettings {
            soft_wrap,
            ..EditorSettings::default()
        },
    );
    f.editor.lay_out_for_test(10., 40, &f.buffer);
    f
}

fn unwrapped(text: &str) -> Fixture {
    laid_out(text, false)
}

#[test]
fn an_unwrapped_long_line_shows_its_first_bytes_on_a_character_boundary() {
    let f = unwrapped(&long_line());
    let row = f.editor.shown_row(&f.buffer, 0);
    assert_eq!(row.range, 0..SHOWN_LINE_LEN - 1);
    assert!(row.last);
    // The editing row keeps the whole line.
    assert_eq!(f.editor.row(&f.buffer, 0).range, 0..SHOWN_LINE_LEN + 1 + 50);
    assert_eq!(f.editor.shown_row(&f.buffer, 1).range, 0..5);
}

#[test]
fn wrapped_rows_show_whole() {
    let f = laid_out(&long_line(), true);
    assert!(f.editor.row(&f.buffer, 0).range.len() <= 40);
    for index in 0..3 {
        assert_eq!(
            f.editor.shown_row(&f.buffer, index),
            f.editor.row(&f.buffer, index)
        );
    }
}

#[test]
fn the_visible_range_covers_only_the_shown_bytes() {
    let mut f = unwrapped(&format!(
        "short\n{}é{}",
        "a".repeat(SHOWN_LINE_LEN - 1),
        "b".repeat(50)
    ));
    f.editor.report_visible_range(&mut f.buffer);
    assert!(
        !f.buffer
            .set_visible_range(f.editor.key, 0..6 + SHOWN_LINE_LEN - 1)
    );
}
