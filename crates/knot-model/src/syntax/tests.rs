use std::collections::HashMap;

use super::*;
use knot_core::buffer::TextBuffer;

const RUST_HIGHLIGHTS: &str = r#"
(identifier) @variable
((identifier) @constant
  (#match? @constant "^[A-Z][A-Z0-9_]+$"))
(function_item name: (identifier) @function)
(call_expression function: (identifier) @function.call)
(type_identifier) @type
(primitive_type) @type.builtin
["fn" "let" "if" "else" "struct" "impl"] @keyword
"return" @keyword.return
(line_comment) @comment
(block_comment) @comment
(string_literal) @string
(escape_sequence) @string.escape
(integer_literal) @number
"#;

const MARKDOWN_HIGHLIGHTS: &str = r#"
(atx_heading) @markup.heading
(fenced_code_block) @markup.raw.block
(fenced_code_block_delimiter) @punctuation.delimiter
(info_string) @label
(block_quote_marker) @markup.quote
"#;

const MARKDOWN_INJECTIONS: &str = r#"
(fenced_code_block
  (info_string (language) @injection.language)
  (code_fence_content) @injection.content)
((html_block) @injection.content
  (#set! injection.language "html")
  (#set! injection.include-children))
((inline) @injection.content
  (#set! injection.language "markdown_inline"))
"#;

const MARKDOWN_INLINE_HIGHLIGHTS: &str = r#"
(emphasis) @markup.italic
(strong_emphasis) @markup.strong
(code_span) @markup.raw
"#;

const HTML_HIGHLIGHTS: &str = r#"
(tag_name) @tag
(attribute_name) @tag.attribute
"#;

const HTML_INJECTIONS: &str = r#"
((script_element (raw_text) @injection.content)
  (#set! injection.language "javascript"))
((style_element (raw_text) @injection.content)
  (#set! injection.language "css"))
"#;

const JAVASCRIPT_HIGHLIGHTS: &str = r#"
["const" "let" "function" "return"] @keyword
(identifier) @variable
(number) @number
"#;

const CSS_HIGHLIGHTS: &str = r#"
(tag_name) @tag
(property_name) @property
"#;

/// Long enough that every test can finish a foreground parse.
const UNBOUNDED: Duration = Duration::from_secs(60);

fn language(highlights: &str) -> Arc<SyntaxLanguage> {
    Arc::new(SyntaxLanguage::new("rust", highlights, "").unwrap())
}

/// Rust, Markdown, HTML, and the languages they inject, by grammar name and
/// by the `rs` and `js` fence aliases.
fn languages() -> LanguageResolver {
    let compile = |grammar, highlights, injections| {
        Arc::new(SyntaxLanguage::new(grammar, highlights, injections).unwrap())
    };
    let rust = compile("rust", RUST_HIGHLIGHTS, "");
    let javascript = compile("javascript", JAVASCRIPT_HIGHLIGHTS, "");
    let by_name: HashMap<&str, Arc<SyntaxLanguage>> = [
        ("rust", Arc::clone(&rust)),
        ("rs", rust),
        ("javascript", Arc::clone(&javascript)),
        ("js", javascript),
        (
            "markdown",
            compile("markdown", MARKDOWN_HIGHLIGHTS, MARKDOWN_INJECTIONS),
        ),
        (
            "markdown_inline",
            compile("markdown_inline", MARKDOWN_INLINE_HIGHLIGHTS, ""),
        ),
        ("html", compile("html", HTML_HIGHLIGHTS, HTML_INJECTIONS)),
        ("css", compile("css", CSS_HIGHLIGHTS, "")),
        ("typescript", compile("typescript", "", "")),
        ("python", compile("python", "", "")),
    ]
    .into_iter()
    .collect();
    Arc::new(move |name| by_name.get(name).cloned())
}

/// A buffer and its syntax state, edited together the way a model commit
/// feeds the edit log to the state.
struct Fixture {
    buffer: TextBuffer,
    state: SyntaxState,
    /// The language a fresh parse of the same text uses.
    root: &'static str,
}

impl Fixture {
    fn new(text: &str) -> Self {
        Self::of("rust", text)
    }

    /// `text` parsed as the language `languages` names `root`.
    fn of(root: &'static str, text: &str) -> Self {
        let resolver = languages();
        let language = resolver(root).unwrap();
        Self::parsed(text, SyntaxState::new(language, resolver), root)
    }

    fn with_query(text: &str, highlights: &str) -> Self {
        let state = SyntaxState::new(language(highlights), languages());
        Self::parsed(text, state, "rust")
    }

    fn parsed(text: &str, mut state: SyntaxState, root: &'static str) -> Self {
        let buffer = TextBuffer::from_text(text);
        assert!(state.parse_in_foreground(&buffer.snapshot(), UNBOUNDED));
        Self {
            buffer,
            state,
            root,
        }
    }

    fn replace(&mut self, range: Range<usize>, text: &str) {
        let seq = self.buffer.edit_seq();
        self.buffer.replace(range, text);
        self.state.edit(self.buffer.edits_since(seq));
    }

    /// Bring the layers up to date with the text, in the background when the
    /// state skips the foreground.
    fn reparse(&mut self) {
        let text = self.buffer.snapshot();
        if !self.state.parse_in_foreground(&text, UNBOUNDED) {
            let job = self.state.start_background_parse(text);
            assert!(self.state.finish_background_parse(job.run().unwrap()));
        }
        assert!(self.state.is_current());
    }

    fn text(&self) -> String {
        self.buffer.read_range(0..self.buffer.len())
    }

    fn highlights(&self) -> Vec<(String, &'static str)> {
        self.highlights_in(0..self.buffer.len())
    }

    fn highlights_in(&self, range: Range<usize>) -> Vec<(String, &'static str)> {
        self.state
            .highlights(&self.buffer.snapshot(), range)
            .into_iter()
            .map(|(range, highlight)| (self.buffer.read_range(range), highlight.name()))
            .collect()
    }

    /// The highlights of a fresh parse of the current text.
    fn fresh(&self) -> Vec<(String, &'static str)> {
        Fixture::of(self.root, &self.text()).highlights()
    }
}

fn named(spans: &[(&str, &'static str)]) -> Vec<(String, &'static str)> {
    spans
        .iter()
        .map(|(text, name)| (text.to_string(), *name))
        .collect()
}

#[test]
fn language_errors_name_the_grammar_or_query_location() {
    assert_eq!(
        SyntaxLanguage::new("cobol", "", "").err(),
        Some(SyntaxLanguageError::UnknownGrammar)
    );
    let Err(SyntaxLanguageError::InvalidQuery {
        query, row, column, ..
    }) = SyntaxLanguage::new("rust", "(identifier) @variable\n(not_a_node) @x", "")
    else {
        panic!("expected an invalid query");
    };
    assert_eq!((query, row, column), (SyntaxQuery::Highlights, 1, 1));
    let Err(SyntaxLanguageError::InvalidQuery { query, .. }) =
        SyntaxLanguage::new("rust", "", "(not_a_node) @injection.content")
    else {
        panic!("expected an invalid query");
    };
    assert_eq!(query, SyntaxQuery::Injections);
}

#[test]
fn captures_paint_in_cursor_order_by_priority() {
    let fixture = Fixture::with_query(
        "fn main() {}",
        r#"
        ((identifier) @constant (#set! priority 90))
        (function_item) @keyword
        (identifier) @variable
        (function_item name: (identifier) @function)
        "#,
    );
    // The later `@function` pattern beats `@variable` on the same node, the
    // inner identifier beats its enclosing item, and the low-priority
    // `@constant` loses to everything despite coming first.
    assert_eq!(
        fixture.highlights(),
        named(&[
            ("fn ", "keyword"),
            ("main", "function"),
            ("() {}", "keyword")
        ])
    );
}

#[test]
fn an_inner_node_beats_an_outer_one_starting_at_the_same_byte() {
    // The cursor yields an ancestor's capture before its descendant's when
    // both start at the same byte, even when the descendant's pattern comes
    // first.
    let fixture = Fixture::with_query(
        "fn main() {}",
        r#"
        "fn" @keyword
        (function_item) @function
        "#,
    );
    assert_eq!(
        fixture.highlights(),
        named(&[("fn", "keyword"), (" main() {}", "function")])
    );
}

#[test]
fn predicates_and_unknown_captures_filter_highlights() {
    let fixture = Fixture::with_query(
        "let MAX = lower;",
        r#"
        (identifier) @spell
        ((identifier) @constant (#match? @constant "^[A-Z]+$"))
        "#,
    );
    assert_eq!(fixture.highlights(), named(&[("MAX", "constant")]));
}

#[test]
fn highlights_are_limited_and_clipped_to_the_requested_range() {
    let fixture = Fixture::new("let abc = 1;\nlet d = 2;\n");
    assert_eq!(fixture.highlights_in(5..7), named(&[("bc", "variable")]));
    assert_eq!(
        fixture.highlights_in(13..23),
        named(&[("let", "keyword"), ("d", "variable"), ("2", "number")])
    );
}

#[test]
fn an_edited_tree_paints_shifted_highlights_before_reparsing() {
    let mut fixture = Fixture::new("fn a() {}");
    let generation = fixture.state.generation();
    fixture.replace(0..0, "\n\n");
    assert!(fixture.state.generation() > generation);
    assert_eq!(
        fixture
            .state
            .highlights(&fixture.buffer.snapshot(), 0..fixture.buffer.len())[0]
            .0,
        2..4
    );
    fixture.reparse();
    assert_eq!(fixture.highlights(), fixture.fresh());
}

#[test]
fn incremental_highlights_match_a_fresh_parse_after_random_edits() {
    let mut fixture = Fixture::new(
        "struct Point { x: i32 }\n\nfn main() {\n    let p = make(1, \"a\\n\");\n    \
         // done\n    if p { return 2; }\n}\n",
    );
    let fragments = [
        "", "x", " ", "\n", "fn ", "let ", "\"", "\\n", "/*", "*/", "// ", "{", "}", "(", ")", ";",
        "return ", "MAX", "42", "é", "call(1)",
    ];
    let mut rng: u64 = 0x5eed_cafe;
    let mut next = |bound: usize| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % bound as u64) as usize
    };
    for step in 0..25 {
        let text = fixture.text();
        let boundaries: Vec<usize> = (0..=text.len())
            .filter(|offset| text.is_char_boundary(*offset))
            .collect();
        let a = boundaries[next(boundaries.len())];
        let b = boundaries[next(boundaries.len())];
        let range = a.min(b)..a.max(b).min(a.min(b) + 12);
        let range = range.start..range.end.max(range.start);
        let range = if text.is_char_boundary(range.end) {
            range
        } else {
            range.start..range.start
        };
        fixture.replace(range, fragments[next(fragments.len())]);
        // Parse after a run of commits as well as after single ones.
        if next(3) > 0 {
            fixture.reparse();
            assert_eq!(
                fixture.highlights(),
                fixture.fresh(),
                "step {step}: {:?}",
                fixture.text()
            );
        }
    }
}

#[test]
fn a_first_parse_is_rebased_over_edits_committed_while_it_ran() {
    let mut buffer = TextBuffer::from_text("fn b() { let x = 1; }\nfn a() {}\n");
    let mut state = SyntaxState::new(language(RUST_HIGHLIGHTS), languages());
    let job = state.start_background_parse(buffer.snapshot());
    // The running parse owns the reparse.
    assert!(!state.parse_in_foreground(&buffer.snapshot(), UNBOUNDED));
    assert!(!state.needs_parse());

    let seq = buffer.edit_seq();
    buffer.replace(0..0, "// note\n");
    let end = buffer.len();
    buffer.replace(end..end, "fn c() {}\n");
    state.edit(buffer.edits_since(seq));
    let parsed = std::thread::spawn(move || job.run().unwrap())
        .join()
        .unwrap();
    assert!(state.finish_background_parse(parsed));

    // Rebased onto the current text but not yet a parse of it.
    assert!(state.needs_parse());
    let names = |state: &SyntaxState| -> Vec<String> {
        state
            .highlights(&buffer.snapshot(), 0..buffer.len())
            .into_iter()
            .filter(|(_, highlight)| highlight.name() == "function")
            .map(|(range, _)| buffer.read_range(range))
            .collect()
    };
    assert_eq!(names(&state), ["b", "a"]);
    assert!(state.parse_in_foreground(&buffer.snapshot(), UNBOUNDED));
    assert_eq!(names(&state), ["b", "a", "c"]);
}

#[test]
fn a_commit_cancels_a_running_reparse() {
    // Large enough that the parse checks for cancellation.
    let mut fixture = Fixture::new(&"fn f() { let x = call(1, \"s\"); }\n".repeat(2_000));
    fixture.replace(0..0, "fn b() {}\n");
    let job = fixture
        .state
        .start_background_parse(fixture.buffer.snapshot());
    assert!(!fixture.state.needs_parse());
    fixture.replace(0..0, "// note\n");
    assert!(job.run().is_none());
    assert!(fixture.state.needs_parse());
    fixture.reparse();
    assert_eq!(fixture.highlights(), fixture.fresh());
}

/// Rust whose error recovery, after a stray identifier before the first
/// `fn`, nests each later function a level deeper than the one before.
fn deeply_recovering_rust() -> String {
    (0..1_200)
        .map(|i| format!("fn f{i}(x: u32) -> u32 {{\n    let y = x + {i};\n    y\n}}\n"))
        .collect()
}

#[test]
fn a_parse_nesting_an_error_too_deeply_keeps_the_edited_previous_tree() {
    let source = deeply_recovering_rust();
    let mut parser = Parser::new();
    parser
        .set_language(&grammars::grammar("rust").unwrap())
        .unwrap();
    assert!(!nests_errors_too_deeply(
        &parser.parse(&source, None).unwrap()
    ));
    let broken = format!("a{source}");
    assert!(nests_errors_too_deeply(
        &parser.parse(&broken, None).unwrap()
    ));
    // A local error is kept.
    let local = source.replacen("    y\n}", "    y a\n}", 1);
    assert!(!nests_errors_too_deeply(
        &parser.parse(&local, None).unwrap()
    ));

    let mut fixture = Fixture::new(&source);
    let before = fixture.highlights_in(0..40);
    fixture.replace(0..0, "a");
    fixture.reparse();
    // The rejected parse leaves nothing to reparse, and the previous tree
    // still paints, shifted past the stray identifier.
    assert!(!fixture.state.needs_parse());
    assert_eq!(fixture.highlights_in(1..41), before);
    fixture.replace(0..1, "");
    fixture.reparse();
    assert_eq!(fixture.highlights(), fixture.fresh());
}

#[test]
fn a_first_parse_nesting_an_error_too_deeply_leaves_no_tree() {
    let fixture = Fixture::new(&format!("a{}", deeply_recovering_rust()));
    assert!(fixture.state.is_current());
    assert!(fixture.highlights().is_empty());
}

#[test]
fn a_background_result_without_later_edits_is_current() {
    let buffer = TextBuffer::from_text("fn a() {}\n");
    let mut state = SyntaxState::new(language(RUST_HIGHLIGHTS), languages());
    let job = state.start_background_parse(buffer.snapshot());
    assert!(
        state
            .highlights(&buffer.snapshot(), 0..buffer.len())
            .is_empty()
    );
    assert!(state.finish_background_parse(job.run().unwrap()));
    assert!(!state.needs_parse());
    assert!(state.parse_in_foreground(&buffer.snapshot(), Duration::ZERO));
    assert!(
        !state
            .highlights(&buffer.snapshot(), 0..buffer.len())
            .is_empty()
    );
}

#[test]
fn a_result_for_another_state_is_rejected() {
    let buffer = TextBuffer::from_text("fn a() {}\n");
    let mut replaced = SyntaxState::new(language(RUST_HIGHLIGHTS), languages());
    let job = replaced.start_background_parse(buffer.snapshot());

    let mut state = SyntaxState::new(language(RUST_HIGHLIGHTS), languages());
    let pending = state.start_background_parse(buffer.snapshot());
    let generation = state.generation();
    assert!(!state.finish_background_parse(job.run().unwrap()));
    assert_eq!(state.generation(), generation);
    assert!(
        state
            .highlights(&buffer.snapshot(), 0..buffer.len())
            .is_empty()
    );

    let parsed = pending.run().unwrap();
    let duplicate = ParsedTree {
        id: parsed.id,
        root: parsed.root.clone(),
        took: parsed.took,
    };
    assert!(state.finish_background_parse(parsed));
    assert!(!state.finish_background_parse(duplicate));
}

#[test]
fn dropping_a_state_cancels_its_background_parse() {
    let buffer = TextBuffer::from_text("fn f() { let x = call(1, \"s\"); }\n".repeat(20_000));
    let mut state = SyntaxState::new(language(RUST_HIGHLIGHTS), languages());
    let job = state.start_background_parse(buffer.snapshot());
    drop(state);
    assert!(job.run().is_none());
}

#[test]
fn a_parse_over_budget_is_cancelled_and_can_restart() {
    let source = "fn f() { let x = call(1, \"s\"); }\n".repeat(2_000);
    let buffer = TextBuffer::from_text(source);
    let mut state = SyntaxState::new(language(RUST_HIGHLIGHTS), languages());
    assert!(!state.parse_in_foreground(&buffer.snapshot(), Duration::ZERO));
    assert!(state.needs_parse());
    let job = state.start_background_parse(buffer.snapshot());
    assert!(state.finish_background_parse(job.run().unwrap()));
    assert!(state.is_current());
    assert_eq!(
        state.highlights(&buffer.snapshot(), 0..2),
        vec![(0..2, Highlight::named("keyword"))]
    );
}

#[test]
fn a_state_that_overran_skips_the_foreground_until_a_parse_fits_the_budget() {
    let source = "fn f() { let x = call(1, \"s\"); }\n".repeat(2_000);
    let mut buffer = TextBuffer::from_text(source);
    let mut state = SyntaxState::new(language(RUST_HIGHLIGHTS), languages());
    assert!(!state.parse_in_foreground(&buffer.snapshot(), Duration::ZERO));
    // The attempt would now fit, but the state does not make it.
    assert!(!state.parse_in_foreground(&buffer.snapshot(), UNBOUNDED));

    // A background parse slower than the overrun budget changes nothing.
    let job = state.start_background_parse(buffer.snapshot());
    assert!(state.finish_background_parse(job.run().unwrap()));
    assert!(state.is_current());
    let seq = buffer.edit_seq();
    buffer.replace(0..0, "x");
    state.edit(buffer.edits_since(seq));
    assert!(!state.parse_in_foreground(&buffer.snapshot(), UNBOUNDED));

    // One that fits it lets the foreground parse again.
    state.overran = Some(Duration::from_secs(60));
    let job = state.start_background_parse(buffer.snapshot());
    assert!(state.finish_background_parse(job.run().unwrap()));
    let seq = buffer.edit_seq();
    buffer.replace(0..0, "y");
    state.edit(buffer.edits_since(seq));
    assert!(state.parse_in_foreground(&buffer.snapshot(), UNBOUNDED));
}

#[test]
fn an_edit_leaves_the_injections_alone_until_they_are_read() {
    let unit = "Text.\n\n```rust\nfn f() {}\n```\n\n";
    let mut fixture = Fixture::of("markdown", &unit.repeat(20));
    let before: Vec<_> = fixture.state.root.injections.clone();
    assert!(before.len() >= 20);

    fixture.replace(0..0, "More. ");
    for (layer, earlier) in fixture.state.root.injections.iter().zip(&before) {
        assert!(Arc::ptr_eq(layer, earlier), "an edit copied a layer");
    }

    // Reading finds the last fence where the edit moved it.
    let code = fixture.buffer.len() - 14;
    assert!(!Arc::ptr_eq(
        &fixture.state.language_at(code),
        fixture.state.language()
    ));
    fixture.reparse();
    let fresh = Fixture::of("markdown", &fixture.text());
    assert_eq!(fixture.highlights(), fresh.highlights());
}

fn has(spans: &[(String, &'static str)], text: &str, name: &str) -> bool {
    spans
        .iter()
        .any(|(span, found)| span == text && *found == name)
}

#[test]
fn injected_layers_paint_over_their_host() {
    let fixture = Fixture::of(
        "markdown",
        "# Title\n\nSome *em* text.\n\n```rust\nfn main() {}\n```\n",
    );
    assert_eq!(
        fixture.highlights(),
        named(&[
            ("# Title\n", "markup.heading"),
            ("*em*", "markup.italic"),
            ("```", "punctuation.delimiter"),
            ("rust", "label"),
            ("\n", "markup.raw.block"),
            ("fn", "keyword"),
            (" ", "markup.raw.block"),
            ("main", "function"),
            ("() {}\n", "markup.raw.block"),
            ("```", "punctuation.delimiter"),
            ("\n", "markup.raw.block"),
        ])
    );
    // A query range inside the fence still reaches the injected layer.
    let start = fixture.text().find("fn").unwrap();
    assert_eq!(
        fixture.highlights_in(start..start + 7),
        named(&[
            ("fn", "keyword"),
            (" ", "markup.raw.block"),
            ("main", "function")
        ])
    );
}

#[test]
fn injections_exclude_the_named_children_of_their_content() {
    // The inline emphasis spans a block continuation, which stays out of the
    // inline layer.
    let fixture = Fixture::of("markdown", "> some *em\n> more* text\n");
    assert_eq!(
        fixture.highlights(),
        named(&[
            ("> ", "markup.quote"),
            ("*em\n", "markup.italic"),
            ("more*", "markup.italic"),
        ])
    );
}

#[test]
fn html_injects_javascript_and_css() {
    let fixture = Fixture::of(
        "html",
        "<p a=\"1\">x</p><script>let a = 2;</script><style>p { color: red; }</style>\n",
    );
    let spans = fixture.highlights();
    assert!(has(&spans, "a", "tag.attribute"));
    assert!(has(&spans, "let", "keyword"));
    assert!(has(&spans, "2", "number"));
    assert!(has(&spans, "color", "property"));
}

#[test]
fn fold_regions_over_a_few_lines_reach_only_the_layers_there() {
    let rust = SyntaxLanguage::new("rust", "", "")
        .unwrap()
        .with_folds("(block) @fold")
        .unwrap();
    let rust = Arc::new(rust);
    let markdown = Arc::new(SyntaxLanguage::new("markdown", "", MARKDOWN_INJECTIONS).unwrap());
    let inline = Arc::new(SyntaxLanguage::new("markdown_inline", "", "").unwrap());
    let resolver: LanguageResolver = Arc::new(move |name| match name {
        "rust" => Some(Arc::clone(&rust)),
        "markdown_inline" => Some(Arc::clone(&inline)),
        _ => None,
    });
    let unit = "Text.\n\n```rust\nfn f() {\n    a;\n}\n```\n\n";
    let fixture = Fixture::parsed(
        &unit.repeat(100),
        SyntaxState::new(markdown, resolver),
        "markdown",
    );
    let text = fixture.buffer.snapshot();
    assert_eq!(fixture.state.fold_regions(&text).len(), 100);
    // The fourth unit's function, lines 27 and 28, is the one fence there.
    let (regions, reached) = fixture.state.fold_regions_and_layers_reached(
        &text,
        26..29,
        fixture.buffer.line_start(26)..fixture.buffer.line_start(30),
    );
    assert_eq!(regions, vec![27..29]);
    // The Markdown root and that fence; no other fence or paragraph.
    assert_eq!(reached, 2);
}

#[test]
fn injections_nest() {
    // Markdown hands the HTML block to HTML, which hands the script to
    // JavaScript.
    let fixture = Fixture::of(
        "markdown",
        "<div>\n<script>let x = 1;</script>\n</div>\n\nafter *b*\n",
    );
    let spans = fixture.highlights();
    assert!(has(&spans, "div", "tag"));
    assert!(has(&spans, "let", "keyword"));
    assert!(has(&spans, "*b*", "markup.italic"));
}

#[test]
fn an_unresolved_injection_leaves_its_host_highlights() {
    let fixture = Fixture::of("markdown", "```cobol\nfoo\n```\n");
    assert!(fixture.state.root.injections.is_empty());
    assert!(has(&fixture.highlights(), "\nfoo\n", "markup.raw.block"));
}

#[test]
fn injecting_a_region_into_its_own_language_stops_at_the_depth_limit() {
    let language = Arc::new(
        SyntaxLanguage::new(
            "rust",
            "\"fn\" @keyword",
            "((source_file) @injection.content
              (#set! injection.language \"rust\")
              (#set! injection.include-children))",
        )
        .unwrap(),
    );
    let resolver: LanguageResolver = {
        let language = Arc::clone(&language);
        Arc::new(move |_| Some(Arc::clone(&language)))
    };
    let fixture = Fixture::parsed("fn a() {}", SyntaxState::new(language, resolver), "rust");
    let mut depth = 0;
    let mut layer = &fixture.state.root;
    while let [injection] = layer.injections.as_slice() {
        depth += 1;
        layer = injection;
    }
    assert_eq!(depth, MAX_INJECTION_DEPTH);
    assert_eq!(fixture.highlights(), named(&[("fn", "keyword")]));
}

#[test]
fn edits_that_create_and_remove_injections_match_a_fresh_parse() {
    let mut fixture = Fixture::of("markdown", "Intro *text*.\n\nlast line\n");
    let steps: &[(&str, &str)] = &[
        // Open a fence: everything after becomes Rust.
        ("\n\n", "\n\n```rust\nfn a() {}\n"),
        // Close it, so the last line is Markdown again.
        ("fn a() {}\n", "fn a() {}\n```\n"),
        // Change the fence's language.
        ("```rust", "```js"),
        ("fn a() {}", "let a = 1;"),
        // An HTML block with a script, then break the script open.
        ("last line", "<div>\n<script>let b = 2;</script>\n</div>"),
        ("</script>", "</scrip>"),
        ("</scrip>", "</script>"),
        // Remove the fence entirely.
        ("```js\nlet a = 1;\n```\n", ""),
        ("Intro", "> Quoted *a\n> b* intro"),
    ];
    for (find, replace) in steps {
        let text = fixture.text();
        let start = text
            .find(find)
            .unwrap_or_else(|| panic!("{find:?} in {text:?}"));
        fixture.replace(start..start + find.len(), replace);
        fixture.reparse();
        assert_eq!(
            fixture.highlights(),
            fixture.fresh(),
            "{:?}",
            fixture.text()
        );
    }
}

/// Apply random edits from `fragments`, comparing incremental highlights to
/// a fresh parse after most of them.
fn assert_random_edits_match_a_fresh_parse(mut fixture: Fixture, fragments: &[&str], steps: usize) {
    let mut rng: u64 = 0x5eed_cafe;
    let mut next = |bound: usize| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % bound as u64) as usize
    };
    for step in 0..steps {
        let text = fixture.text();
        let boundaries: Vec<usize> = (0..=text.len())
            .filter(|offset| text.is_char_boundary(*offset))
            .collect();
        let a = boundaries[next(boundaries.len())];
        let b = boundaries[next(boundaries.len())];
        let range = a.min(b)..a.max(b).min(a.min(b) + 12);
        let range = if text.is_char_boundary(range.end) {
            range
        } else {
            range.start..range.start
        };
        fixture.replace(range, fragments[next(fragments.len())]);
        // Parse after a run of commits as well as after single ones.
        if next(3) > 0 {
            fixture.reparse();
            assert_eq!(
                fixture.highlights(),
                fixture.fresh(),
                "step {step}: {:?}",
                fixture.text()
            );
        }
    }
}

#[test]
fn random_markdown_edits_match_a_fresh_parse() {
    assert_random_edits_match_a_fresh_parse(
        Fixture::of(
            "markdown",
            "# Title\n\nSome *em* and `code`.\n\n```rust\nfn main() {}\n```\n\n\
             > quoted **strong**\n> more\n\n<div>\n<script>let x = 1;</script>\n</div>\n",
        ),
        &[
            "",
            "x",
            " ",
            "\n",
            "\n\n",
            "*",
            "**",
            "`",
            "```",
            "```rust\n",
            "```js\n",
            "> ",
            "# ",
            "fn a() {}",
            "let b = 2;",
            "<script>",
            "</script>",
            "<div>\n",
            "é",
        ],
        25,
    );
}

#[test]
fn random_html_edits_match_a_fresh_parse() {
    assert_random_edits_match_a_fresh_parse(
        Fixture::of(
            "html",
            "<p a=\"1\">x</p>\n<script>let a = 2;</script>\n<style>p { color: red; }</style>\n",
        ),
        &[
            "",
            "x",
            " ",
            "\n",
            "<",
            ">",
            "</",
            "script",
            "style",
            "<script>",
            "</script>",
            "let c = 3;",
            "{",
            "}",
            ";",
            "color: blue;",
        ],
        25,
    );
}

#[test]
fn a_first_parse_finds_injections_and_is_rebased() {
    let resolver = languages();
    let mut fixture = Fixture {
        buffer: TextBuffer::from_text("Intro.\n\n```rust\nfn a() {}\n```\n"),
        state: SyntaxState::new(resolver("markdown").unwrap(), resolver),
        root: "markdown",
    };
    let job = fixture
        .state
        .start_background_parse(fixture.buffer.snapshot());
    // Typing inside the fence while the parse runs.
    let inside = fixture.text().find("a()").unwrap();
    fixture.replace(inside..inside, "b");
    let parsed = std::thread::spawn(move || job.run().unwrap())
        .join()
        .unwrap();
    assert!(fixture.state.finish_background_parse(parsed));
    assert!(has(&fixture.highlights(), "fn", "keyword"));
    fixture.reparse();
    assert_eq!(fixture.highlights(), fixture.fresh());
    assert!(has(&fixture.highlights(), "ba", "function"));
}

/// The syntax family at the `|` in `marked`, parsed as `root`.
fn family(root: &'static str, marked: &str) -> Option<SyntaxFamily> {
    let offset = marked.find('|').unwrap();
    let fixture = Fixture::of(root, &marked.replacen('|', "", 1));
    fixture.state.family_at(&fixture.buffer.snapshot(), offset)
}

#[test]
fn a_string_contains_only_offsets_strictly_inside_it() {
    assert_eq!(
        family("rust", "let s = \"a|b\";"),
        Some(SyntaxFamily::String)
    );
    assert_eq!(
        family("rust", "let s = \"|ab\";"),
        Some(SyntaxFamily::String)
    );
    assert_eq!(family("rust", "let s = |\"ab\";"), None);
    assert_eq!(family("rust", "let s = \"ab\"|;"), None);
    assert_eq!(family("rust", "|let s;"), None);
}

#[test]
fn a_line_comment_contains_its_end() {
    assert_eq!(
        family("rust", "let s; // a|b\n"),
        Some(SyntaxFamily::Comment)
    );
    assert_eq!(
        family("rust", "let s; // ab|\nlet t;"),
        Some(SyntaxFamily::Comment)
    );
    assert_eq!(family("rust", "let s; // ab|"), Some(SyntaxFamily::Comment));
    assert_eq!(family("rust", "let s; |// ab"), None);
}

#[test]
fn a_block_comment_ending_in_its_closer_does_not_contain_its_end() {
    let rust = Arc::new(
        SyntaxLanguage::new("rust", RUST_HIGHLIGHTS, "")
            .unwrap()
            .with_editing(EditingConfiguration {
                block_comment: Some(("/*".into(), "*/".into())),
                ..Default::default()
            }),
    );
    let at = |marked: &str| {
        let offset = marked.find('|').unwrap();
        let fixture = Fixture::parsed(
            &marked.replacen('|', "", 1),
            SyntaxState::new(Arc::clone(&rust), languages()),
            "rust",
        );
        fixture.state.family_at(&fixture.buffer.snapshot(), offset)
    };
    assert_eq!(at("let s; /* a| */"), Some(SyntaxFamily::Comment));
    assert_eq!(at("let s; /* a */|"), None);
    assert_eq!(at("let s; /* é */|"), None);
}

#[test]
fn injected_code_reports_its_own_strings() {
    assert_eq!(
        family("markdown", "# T\n\n```rust\nlet s = \"a|b\";\n```\n"),
        Some(SyntaxFamily::String)
    );
    assert_eq!(family("markdown", "# \"a|b\"\n"), None);
}

const RUST_SYMBOLS: &str = r#"
(struct_item name: (type_identifier) @name) @definition.struct
(function_item name: (identifier) @name) @definition.function
(impl_item type: (_) @name) @definition.implementation
(mod_item name: (identifier) @name) @definition.module
(call_expression function: (identifier) @name) @reference.call
"#;

/// The symbols of `text` as an outline: each name and kind, indented by depth.
fn outline(language: Arc<SyntaxLanguage>, text: &str) -> Vec<String> {
    fn walk(symbols: &[symbols::DocumentSymbol], depth: usize, lines: &mut Vec<String>) {
        for symbol in symbols {
            lines.push(format!(
                "{}{} {}",
                "  ".repeat(depth),
                symbol.kind.name(),
                symbol.name
            ));
            walk(&symbol.children, depth + 1, lines);
        }
    }
    let fixture = Fixture::parsed(text, SyntaxState::new(language, languages()), "rust");
    let mut lines = Vec::new();
    walk(
        &fixture.state.symbols(&fixture.buffer.snapshot()),
        0,
        &mut lines,
    );
    lines
}

fn rust_with_symbols(source: &str) -> Arc<SyntaxLanguage> {
    Arc::new(
        SyntaxLanguage::new("rust", "", "")
            .unwrap()
            .with_symbols(source)
            .unwrap(),
    )
}

#[test]
fn symbols_nest_by_containment_and_ignore_references() {
    let text =
        "mod m {\n    struct S;\n    impl S {\n        fn f() { g(); }\n    }\n}\nfn top() {}\n";
    assert_eq!(
        outline(rust_with_symbols(RUST_SYMBOLS), text),
        [
            "module m",
            "  struct S",
            "  implementation S",
            "    function f",
            "function top",
        ]
    );
}

#[test]
fn symbols_carry_their_ranges() {
    let text = "fn alpha() {}\n";
    let fixture = Fixture::parsed(
        text,
        SyntaxState::new(rust_with_symbols(RUST_SYMBOLS), languages()),
        "rust",
    );
    let symbols = fixture.state.symbols(&fixture.buffer.snapshot());
    assert_eq!(symbols.len(), 1);
    assert_eq!(symbols[0].range, 0..13);
    assert_eq!(symbols[0].name_range, 3..8);
}

#[test]
fn a_definition_without_a_name_is_not_a_symbol() {
    let language = rust_with_symbols("(function_item) @definition.function");
    assert!(outline(language, "fn f() {}\n").is_empty());
}

#[test]
fn an_unknown_symbol_kind_is_an_invalid_query() {
    let result = SyntaxLanguage::new("rust", "", "")
        .unwrap()
        .with_symbols("(function_item name: (identifier) @name) @definition.gadget");
    assert!(matches!(
        result,
        Err(SyntaxLanguageError::InvalidQuery {
            query: SyntaxQuery::Symbols,
            ..
        })
    ));
}

#[test]
fn an_invalid_symbols_query_reports_its_position() {
    let result = SyntaxLanguage::new("rust", "", "")
        .unwrap()
        .with_symbols("(not_a_node) @definition.function");
    assert!(matches!(
        result,
        Err(SyntaxLanguageError::InvalidQuery {
            query: SyntaxQuery::Symbols,
            ..
        })
    ));
}

#[test]
fn an_empty_symbols_query_or_one_without_names_gives_no_symbols() {
    assert!(outline(rust_with_symbols(""), "fn f() {}\n").is_empty());
    assert!(
        outline(
            rust_with_symbols("(function_item) @definition.function"),
            "fn f() {}\n"
        )
        .is_empty()
    );
}

#[test]
fn only_the_root_layer_contributes_symbols() {
    let rust = rust_with_symbols(RUST_SYMBOLS);
    let markdown = Arc::new(SyntaxLanguage::new("markdown", "", MARKDOWN_INJECTIONS).unwrap());
    let inline = Arc::new(SyntaxLanguage::new("markdown_inline", "", "").unwrap());
    let resolver: LanguageResolver = Arc::new(move |name| match name {
        "rust" => Some(Arc::clone(&rust)),
        "markdown_inline" => Some(Arc::clone(&inline)),
        _ => None,
    });
    let fixture = Fixture::parsed(
        "```rust\nfn f() {}\n```\n",
        SyntaxState::new(markdown, resolver),
        "markdown",
    );
    assert!(fixture.state.symbols(&fixture.buffer.snapshot()).is_empty());
}

#[test]
fn symbol_kind_names_round_trip_and_each_has_an_icon() {
    for kind in symbols::SymbolKind::ALL {
        assert_eq!(symbols::SymbolKind::from_name(kind.name()), Some(kind));
        assert!(
            crate::icons::NATIVE_ICONS
                .iter()
                .any(|(name, _)| *name == kind.icon()),
            "{} has no icon",
            kind.name()
        );
    }
}
