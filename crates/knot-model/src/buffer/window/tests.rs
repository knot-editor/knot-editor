use std::{ops::Range, sync::Arc};

use knot_protocol::{ByteRange, TextEdit};

use super::{WINDOW_MARGIN, WINDOWED_SYNTAX_LEN};
use crate::{
    buffer::BufferModel,
    editing::SyntaxFamily,
    syntax::{SyntaxLanguage, SyntaxState},
};

/// One numbered unit of the large documents: a comment and a function.
fn unit(i: usize) -> String {
    format!("// note {i}\nfn f{i}(x: u32) -> u32 {{\n    x + 1\n}}\n")
}

/// Units numbered from 0 until the text passes `len` bytes.
fn document(len: usize) -> String {
    let mut text = String::new();
    let mut i = 0;
    while text.len() <= len {
        text.push_str(&unit(i));
        i += 1;
    }
    text
}

fn rust_syntax() -> Option<SyntaxState> {
    let highlights =
        "\"fn\" @keyword\n(function_item name: (identifier) @function)\n(line_comment) @comment\n";
    let language = SyntaxLanguage::new("rust", highlights, "")
        .unwrap()
        .with_editing(crate::editing::EditingConfiguration {
            brackets: vec![crate::editing::Bracket {
                open: "(".into(),
                close: ")".into(),
                auto_close: true,
                newline: true,
                not_in: Vec::new(),
            }],
            ..Default::default()
        });
    Some(SyntaxState::new(Arc::new(language), Arc::new(|_| None)))
}

/// Run background parses until the tree is current.
fn settle(model: &mut BufferModel) {
    while let Some(parse) = model.start_syntax_parse() {
        let parsed = parse.run().expect("the state is alive");
        assert!(model.finish_syntax_parse(parsed));
    }
    assert!(model.syntax_is_current());
}

fn large_model() -> BufferModel {
    let mut model = BufferModel::from_text(document(2 * WINDOWED_SYNTAX_LEN));
    model.set_syntax(rust_syntax());
    settle(&mut model);
    model
}

/// The highlighted text and highlight names in `range`.
fn names(model: &BufferModel, range: Range<usize>) -> Vec<(String, &'static str)> {
    model
        .syntax_highlights(range)
        .into_iter()
        .map(|(range, highlight)| (model.read(range), highlight.name()))
        .collect()
}

/// The byte range of unit `i` of a document built by [`document`].
fn unit_range(model: &BufferModel, i: usize) -> Range<usize> {
    let start = model.text().find(&unit(i)).expect("the unit is there");
    start..start + unit(i).len()
}

fn expected(i: usize) -> Vec<(String, &'static str)> {
    vec![
        (format!("// note {i}"), "comment"),
        ("fn".into(), "keyword"),
        (format!("f{i}"), "function"),
    ]
}

fn root_nodes(model: &BufferModel) -> usize {
    model.syntax_for_test().unwrap().root_tree_nodes()
}

#[test]
fn small_text_parses_whole() {
    let mut model = BufferModel::from_text(document(WINDOWED_SYNTAX_LEN / 2));
    model.set_syntax(rust_syntax());
    settle(&mut model);
    assert_eq!(model.syntax_for_test().unwrap().window(), None);
    let last = unit_range(&model, 10_000);
    assert_eq!(names(&model, last), expected(10_000));
}

#[test]
fn large_text_parses_the_top_until_an_editor_lays_out() {
    let model = large_model();
    let window = model.syntax_for_test().unwrap().window().unwrap();
    assert_eq!(window.len(), 1);
    assert_eq!(window[0].start, 0);
    assert!(window[0].end >= WINDOW_MARGIN && window[0].end < 2 * WINDOW_MARGIN);
    assert_eq!(names(&model, unit_range(&model, 0)), expected(0));
    let middle = unit_range(&model, 30_000);
    assert_eq!(names(&model, middle), []);
}

#[test]
fn scrolling_moves_the_window_and_bounds_the_tree() {
    let mut model = large_model();
    let whole = {
        let mut whole = BufferModel::from_text(model.text());
        whole.set_syntax(rust_syntax());
        // A whole-text parse, by keeping the text under the threshold.
        whole.syntax.as_mut().unwrap().set_window(None);
        let text = whole.buffer.snapshot();
        let syntax = whole.syntax.as_mut().unwrap();
        let parse = syntax.start_background_parse(text);
        syntax.finish_background_parse(parse.run().unwrap());
        root_nodes(&whole)
    };
    let mut largest = 0;
    let mut i = 0;
    while i < 35_000 {
        let range = unit_range(&model, i);
        let visible = range.start..range.start + 3_000;
        model.set_visible_range(1, visible);
        settle(&mut model);
        assert_eq!(
            names(&model, unit_range(&model, i)),
            expected(i),
            "unit {i}"
        );
        largest = largest.max(root_nodes(&model));
        i += 1_700;
    }
    assert!(largest * 5 < whole, "{largest} of {whole} nodes");
    // The top is no longer parsed.
    assert_eq!(names(&model, unit_range(&model, 0)), []);
}

#[test]
fn small_scrolls_keep_the_window() {
    let mut model = large_model();
    let start = unit_range(&model, 20_000).start;
    assert!(model.set_visible_range(1, start..start + 3_000));
    settle(&mut model);
    assert!(!model.set_visible_range(1, start + 1_000..start + 4_000));
    assert!(!model.set_visible_range(1, start - 1_000..start + 2_000));
}

#[test]
fn views_far_apart_each_get_their_part() {
    let mut model = large_model();
    let first = unit_range(&model, 1_000);
    let last = unit_range(&model, 35_000);
    model.set_visible_range(1, first.clone());
    model.set_visible_range(2, last.clone());
    settle(&mut model);
    assert_eq!(model.syntax_for_test().unwrap().window().unwrap().len(), 2);
    assert_eq!(names(&model, first.clone()), expected(1_000));
    assert_eq!(names(&model, last), expected(35_000));
    assert_eq!(names(&model, unit_range(&model, 20_000)), []);

    // Closing the second view drops its part.
    assert!(model.remove_visible_range(2));
    settle(&mut model);
    assert_eq!(model.syntax_for_test().unwrap().window().unwrap().len(), 1);
    assert_eq!(names(&model, first), expected(1_000));
}

#[test]
fn windows_start_at_a_line_with_content_at_column_zero() {
    let mut model = large_model();
    let start = unit_range(&model, 20_000).start;
    model.set_visible_range(1, start..start + 3_000);
    settle(&mut model);
    let window = model.syntax_for_test().unwrap().window().unwrap();
    let first = model.read(window[0].start..window[0].start + 1);
    assert!(first == "/" || first == "f" || first == "}", "{first:?}");
    assert_eq!(
        model
            .line_range(model.line_of_offset(window[0].start))
            .start,
        window[0].start
    );
}

#[test]
fn a_single_long_line_parses_only_around_what_shows() {
    let mut text = String::new();
    let mut i = 0;
    while text.len() <= 2 * WINDOWED_SYNTAX_LEN {
        text.push_str(&format!("fn f{i}(x: u32) -> u32 {{ x + 1 }} "));
        i += 1;
    }
    let mut model = BufferModel::from_text(text);
    model.set_syntax(rust_syntax());
    settle(&mut model);
    let at = model.text().find("fn f30000(").unwrap();
    model.set_visible_range(1, at..at + 3_000);
    settle(&mut model);
    let window = model.syntax_for_test().unwrap().window().unwrap();
    assert_eq!(window.len(), 1);
    assert!(window[0].start > 0 && window[0].start < at);
    assert!(window[0].len() < 4 * WINDOW_MARGIN);
    assert_eq!(
        names(&model, at..at + "fn f30000".len()),
        [("fn".into(), "keyword"), ("f30000".into(), "function")]
    );
}

fn insert(model: &mut BufferModel, at: usize, text: &str) {
    let edits = [TextEdit {
        range: ByteRange {
            start_byte_offset: at,
            end_byte_offset: at,
        },
        text: text.into(),
    }];
    assert!(model.apply_edits(&edits, model.revision()).unwrap());
}

#[test]
fn edits_outside_the_window_shift_it_and_edits_inside_reparse() {
    let mut model = large_model();
    let start = unit_range(&model, 20_000).start;
    model.set_visible_range(1, start..start + 3_000);
    settle(&mut model);

    insert(&mut model, 0, "// added above\n");
    settle(&mut model);
    assert_eq!(names(&model, unit_range(&model, 20_000)), expected(20_000));

    let at = unit_range(&model, 20_001).start;
    insert(&mut model, at, "fn inserted() {}\n");
    settle(&mut model);
    assert_eq!(
        names(&model, at..at + "fn inserted() {}".len()),
        [("fn".into(), "keyword"), ("inserted".into(), "function")]
    );
    assert_eq!(names(&model, unit_range(&model, 20_001)), expected(20_001));
}

#[test]
fn text_outside_the_window_behaves_as_without_syntax() {
    let mut model = large_model();
    let start = unit_range(&model, 20_000).start;
    model.set_visible_range(1, start..start + 3_000);
    settle(&mut model);
    let inside = unit_range(&model, 20_000).start;
    let outside = unit_range(&model, 1_000).start;

    assert_eq!(
        model.syntax_family_at(inside + 3),
        Some(SyntaxFamily::Comment)
    );
    assert_eq!(model.syntax_family_at(outside + 3), None);
    let paren = |at: usize| at + model.read(at..at + 40).find('(').unwrap();
    assert!(model.bracket_at(paren(inside)).is_some());
    assert_eq!(model.bracket_at(paren(outside)), None);
    assert!(model.syntax_for_test().unwrap().is_windowed());
}

#[test]
fn crossing_the_threshold_windows_and_unwindows() {
    let mut model = BufferModel::from_text(document(WINDOWED_SYNTAX_LEN - 1_000));
    model.set_syntax(rust_syntax());
    settle(&mut model);
    assert_eq!(model.syntax_for_test().unwrap().window(), None);

    insert(&mut model, 0, &"// padding\n".repeat(200));
    settle(&mut model);
    assert!(model.syntax_for_test().unwrap().is_windowed());
    assert_eq!(names(&model, 0..10), [("// padding".into(), "comment")]);

    let edits = [TextEdit {
        range: ByteRange {
            start_byte_offset: 0,
            end_byte_offset: 11 * 200,
        },
        text: String::new(),
    }];
    assert!(model.apply_edits(&edits, model.revision()).unwrap());
    settle(&mut model);
    assert_eq!(model.syntax_for_test().unwrap().window(), None);
    let last = unit_range(&model, 20_000);
    assert_eq!(names(&model, last), expected(20_000));
}
