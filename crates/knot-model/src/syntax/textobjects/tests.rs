use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::syntax::{LanguageResolver, SyntaxLanguage};
use knot_core::buffer::TextBuffer;

const RUST_TEXTOBJECTS: &str = r#"
(function_item body: (block "{" (_)* @function.inner "}")) @function.outer
(closure_expression body: (_) @function.inner) @function.outer
(parameters "," @parameter.outer . (_) @parameter.inner @parameter.outer)
(parameters . (_) @parameter.inner @parameter.outer . ","? @parameter.outer)
(line_comment) @comment.outer
"#;

const MARKDOWN_INJECTIONS: &str = r#"
(fenced_code_block
  (info_string (language) @injection.language)
  (code_fence_content) @injection.content)
"#;

fn rust() -> Arc<SyntaxLanguage> {
    Arc::new(
        SyntaxLanguage::new("rust", "", "")
            .unwrap()
            .with_textobjects(RUST_TEXTOBJECTS)
            .unwrap(),
    )
}

fn parsed(text: &str, language: Arc<SyntaxLanguage>, resolver: LanguageResolver) -> TextObjects {
    let buffer = TextBuffer::from_text(text);
    let mut state = SyntaxState::new(language, resolver);
    assert!(state.parse_in_foreground(&buffer.snapshot(), Duration::from_secs(60)));
    state.text_objects(&buffer.snapshot())
}

fn rust_objects(text: &str) -> TextObjects {
    parsed(text, rust(), Arc::new(|_| None))
}

/// The outer and inner text of each match, innermost first.
fn texts(text: &str, matches: &[TextObjectMatch]) -> Vec<(String, Option<String>)> {
    matches
        .iter()
        .map(|found| {
            (
                text[found.outer.clone()].to_owned(),
                found.inner.clone().map(|inner| text[inner].to_owned()),
            )
        })
        .collect()
}

#[test]
fn enclosing_matches_come_innermost_first_with_their_contents() {
    let text = "fn f() {\n    let g = |x| x + 1;\n    g(2);\n}\n";
    let objects = rust_objects(text);
    let at = text.find("+ 1").unwrap();
    assert_eq!(
        texts(text, &objects.enclosing(TextObject::Function, at..at)),
        [
            ("|x| x + 1".into(), Some("x + 1".into())),
            (
                text[..text.len() - 1].into(),
                Some("let g = |x| x + 1;\n    g(2);".into())
            ),
        ]
    );
}

#[test]
fn an_empty_body_has_no_contents() {
    let text = "fn f() {}\n";
    let objects = rust_objects(text);
    assert_eq!(
        texts(text, &objects.enclosing(TextObject::Function, 0..0)),
        [("fn f() {}".into(), None)]
    );
}

#[test]
fn a_parameter_takes_its_comma_and_a_range_over_several_is_held_by_neither() {
    let text = "fn f(a: u8, b: u8, c: u8) {}\n";
    let objects = rust_objects(text);
    let a = text.find("a:").unwrap();
    let b = text.find("b:").unwrap();
    assert_eq!(
        texts(text, &objects.enclosing(TextObject::Parameter, a..a)),
        [("a: u8,".into(), Some("a: u8".into()))]
    );
    assert_eq!(
        texts(text, &objects.enclosing(TextObject::Parameter, b..b + 1)),
        [(", b: u8".into(), Some("b: u8".into()))]
    );
    assert!(
        objects
            .enclosing(TextObject::Parameter, a..b + 1)
            .is_empty()
    );
    assert_eq!(
        objects.enclosing(TextObject::Function, a..b + 1).len(),
        1,
        "the function holds them both"
    );
}

#[test]
fn an_empty_range_at_the_end_is_outside() {
    let text = "fn f() {}\n";
    let objects = rust_objects(text);
    assert!(objects.enclosing(TextObject::Function, 9..9).is_empty());
    assert_eq!(objects.enclosing(TextObject::Function, 0..9).len(), 1);
}

#[test]
fn injected_layers_use_their_own_query() {
    let markdown = Arc::new(SyntaxLanguage::new("markdown", "", MARKDOWN_INJECTIONS).unwrap());
    let rust = rust();
    let resolver: LanguageResolver = Arc::new(move |name| (name == "rust").then(|| rust.clone()));
    let text = "# Title\n\n```rust\nfn f() { g(); }\n```\n";
    let objects = parsed(text, markdown, resolver);
    let at = text.find("g()").unwrap();
    assert!(objects.defines(TextObject::Function));
    assert_eq!(
        texts(text, &objects.enclosing(TextObject::Function, at..at)),
        [("fn f() { g(); }".into(), Some("g();".into()))]
    );
}

#[test]
fn a_language_without_a_query_has_no_objects() {
    let language = Arc::new(SyntaxLanguage::new("rust", "", "").unwrap());
    let objects = parsed("fn f() {}\n", language, Arc::new(|_| None));
    assert!(!objects.defines(TextObject::Function));
    assert!(objects.enclosing(TextObject::Function, 0..0).is_empty());
    assert!(!rust_objects("").defines(TextObject::Class));
}

#[test]
fn neighbors_are_the_nearest_starts_and_ends_on_each_side() {
    let text = "fn a() {}\nfn b() {}\nfn c() {}\n";
    let objects = rust_objects(text);
    assert_eq!(
        objects.neighbors(TextObject::Function, 12),
        TextObjectNeighbors {
            previous_start: Some(10),
            next_start: Some(20),
            previous_end: Some(9),
            next_end: Some(19),
        }
    );
    assert_eq!(
        objects.neighbors(TextObject::Function, 0),
        TextObjectNeighbors {
            previous_start: None,
            next_start: Some(10),
            previous_end: None,
            next_end: Some(9),
        }
    );
}

#[test]
fn unknown_captures_are_an_invalid_query_and_underscored_ones_are_ignored() {
    let compile = |source| {
        SyntaxLanguage::new("rust", "", "")
            .unwrap()
            .with_textobjects(source)
    };
    for source in [
        "(function_item) @loop.outer",
        "(function_item) @function.body",
    ] {
        assert!(matches!(
            compile(source),
            Err(SyntaxLanguageError::InvalidQuery {
                query: SyntaxQuery::TextObjects,
                ..
            })
        ));
    }
    assert!(compile("(function_item (identifier) @_name) @function.outer").is_ok());
}

#[test]
fn object_names_round_trip() {
    for object in TextObject::ALL {
        assert_eq!(TextObject::from_name(object.name()), Some(object));
    }
}
