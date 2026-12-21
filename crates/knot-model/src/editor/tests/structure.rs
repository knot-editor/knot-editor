//! Expand Selection and Shrink Selection.

use super::*;

const EXPAND: &str = "editor.expand-selection";
const SHRINK: &str = "editor.shrink-selection";

//                  012345678901234567890
const SOURCE: &str = "fn f(a: u8) { g(a); }";

/// An editor over `text` in `language`, with Rust and Markdown fences of
/// Rust known, and the caret at `caret`.
fn editor(language: &str, text: &str, caret: usize) -> Fixture {
    let rust = Language::default().compile("rust");
    let markdown = Language {
        injections: "(fenced_code_block (info_string (language) @injection.language) \
                     (code_fence_content) @injection.content)",
        ..Default::default()
    }
    .compile("markdown");
    let mut buffer = BufferModel::from_text(text);
    let resolver_rust = rust.clone();
    let resolver: LanguageResolver =
        Arc::new(move |id| (id == "rust").then(|| resolver_rust.clone()));
    set_syntax(
        &mut buffer,
        if language == "rust" { rust } else { markdown },
        resolver,
    );
    let mut f = Fixture::over(buffer, EditorSettings::default());
    let at = flat_byte_to_position(&f.buffer, caret);
    f.place(at, at);
    f
}

/// The selection as byte offsets: anchor, then caret.
fn selected(f: &Fixture) -> (usize, usize) {
    let state = f.editor.history_view_state(&f.buffer);
    (state.anchor, state.caret)
}

/// Run `command` and return the selection it leaves as a range.
fn step(f: &mut Fixture, command: &str) -> Range<usize> {
    assert!(f.run(command));
    let (anchor, caret) = selected(f);
    anchor.min(caret)..anchor.max(caret)
}

#[test]
fn expanding_walks_out_through_the_named_nodes_and_shrinking_back() {
    let mut f = editor("rust", SOURCE, 16);
    let grown: Vec<_> = (0..7).map(|_| step(&mut f, EXPAND)).collect();
    // Identifier, arguments, call, statement, block, function; the source
    // file is no larger than the function, so the last step stays.
    assert_eq!(
        grown,
        [16..17, 15..18, 14..18, 14..19, 12..21, 0..21, 0..21]
    );
    let shrunk: Vec<_> = (0..6).map(|_| step(&mut f, SHRINK)).collect();
    assert_eq!(shrunk, [12..21, 14..19, 14..18, 15..18, 16..17, 16..16]);
    // The stack is empty: shrinking changes nothing.
    assert_eq!(step(&mut f, SHRINK), 16..16);
}

#[test]
fn shrinking_restores_a_reversed_selection_s_direction() {
    let mut f = editor("rust", SOURCE, 0);
    f.place((0, 17), (0, 16));
    step(&mut f, EXPAND);
    step(&mut f, SHRINK);
    assert_eq!(selected(&f), (17, 16));
}

#[test]
fn expansion_crosses_from_a_code_fence_into_its_host() {
    //          0123456789012345678
    let text = "```rust\nf(a);\n```\n";
    let mut f = editor("markdown", text, 10);
    let mut grown = Vec::new();
    loop {
        let range = step(&mut f, EXPAND);
        if grown.last() == Some(&range) {
            break;
        }
        grown.push(range);
    }
    // Rust's identifier, arguments, call and statement, then the fence's
    // content and the fence from Markdown.
    assert_eq!(&grown[..4], [10..11, 9..12, 8..12, 8..13]);
    assert!(grown.contains(&(8..14)), "{grown:?}");
    assert!(grown.contains(&(0..18)), "{grown:?}");
    for range in grown.iter().rev().skip(1) {
        assert_eq!(step(&mut f, SHRINK), *range);
    }
}

#[test]
fn an_edit_clears_the_stack() {
    let mut f = editor("rust", SOURCE, 16);
    step(&mut f, EXPAND);
    step(&mut f, EXPAND);
    f.type_text("b");
    f.place((0, 15), (0, 18));
    assert_eq!(step(&mut f, SHRINK), 15..18);
}

#[test]
fn another_selection_change_clears_the_stack() {
    let mut f = editor("rust", SOURCE, 16);
    step(&mut f, EXPAND);
    step(&mut f, EXPAND);
    assert!(f.run("editor.select-left"));
    assert_eq!(step(&mut f, SHRINK), 15..17);
    // Expanding again starts a new stack from there.
    assert_eq!(step(&mut f, EXPAND), 15..18);
    assert_eq!(step(&mut f, SHRINK), 15..17);
}

#[test]
fn setting_the_same_selection_keeps_the_stack() {
    let mut f = editor("rust", SOURCE, 16);
    step(&mut f, EXPAND);
    step(&mut f, EXPAND);
    // As Vim's visual mode shows the selection it followed.
    f.editor
        .set_selection(15, 18, Reveal::Nearest, &mut f.buffer);
    assert_eq!(step(&mut f, SHRINK), 16..17);
}

#[test]
fn a_document_without_a_language_does_not_expand() {
    let mut f = Fixture::new(SOURCE);
    f.place((0, 16), (0, 16));
    assert_eq!(step(&mut f, EXPAND), 16..16);
}
