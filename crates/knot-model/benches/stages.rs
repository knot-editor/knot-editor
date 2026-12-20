//! The stages a keystroke is made of, on a 50,000-line Rust document:
//! parsing, the indent, highlight, and fold queries, and find-all; plus a
//! Markdown document with injected code blocks, and moving the syntax window
//! of a document eight times that size.

use std::{collections::HashMap, hint::black_box, sync::Arc};

use criterion::{Criterion, criterion_group, criterion_main};
use knot_model::{
    buffer::{BufferModel, FindOptions},
    syntax::{LanguageResolver, SyntaxLanguage, SyntaxState},
};
use knot_protocol::{ByteRange, TextEdit};

mod common;

use common::{raw_query, rust_document, rust_language};

/// Run background parses until the tree is current.
fn settle(buffer: &mut BufferModel) {
    while let Some(parse) = buffer.start_syntax_parse() {
        let parsed = parse.run().expect("the parse succeeds");
        assert!(buffer.finish_syntax_parse(parsed));
    }
    assert!(buffer.syntax_is_current());
}

fn rust_buffer() -> BufferModel {
    let mut buffer = BufferModel::from_text(rust_document());
    buffer.set_syntax(Some(SyntaxState::new(rust_language(), Arc::new(|_| None))));
    settle(&mut buffer);
    buffer
}

/// A Markdown document of 2,000 sections, each with prose and a Rust block.
fn markdown_document() -> String {
    let mut text = String::new();
    for i in 0..2_000 {
        text.push_str(&format!(
            "## Section {i}\n\nSome *emphasis* and `code` in paragraph {i}.\n\n```rust\nfn f{i}(x: u32) -> u32 {{\n    x + {i}\n}}\n```\n\n"
        ));
    }
    text
}

/// Markdown with its inline grammar and Rust injected into fences.
fn markdown_buffer() -> BufferModel {
    let queries = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../extensions/@knot/language-markdown/src/queries/"
    );
    let read = |name: &str| std::fs::read_to_string(format!("{queries}{name}.ts")).unwrap();
    let markdown = Arc::new(
        SyntaxLanguage::new(
            "markdown",
            raw_query(&read("markdown")),
            raw_query(&read("injections")),
        )
        .unwrap(),
    );
    let inline = Arc::new(
        SyntaxLanguage::new("markdown_inline", raw_query(&read("markdown_inline")), "").unwrap(),
    );
    let by_name: HashMap<&str, Arc<SyntaxLanguage>> =
        [("rust", rust_language()), ("markdown_inline", inline)].into();
    let resolver: LanguageResolver = Arc::new(move |name| by_name.get(name).cloned());
    let mut buffer = BufferModel::from_text(markdown_document());
    buffer.set_syntax(Some(SyntaxState::new(markdown, resolver)));
    buffer
}

fn syntax(c: &mut Criterion) {
    let mut group = c.benchmark_group("syntax_50k_rust");
    group.sample_size(20);

    group.bench_function("full_parse", |bencher| {
        bencher.iter_batched(
            || {
                let mut buffer = BufferModel::from_text(rust_document());
                buffer.set_syntax(Some(SyntaxState::new(rust_language(), Arc::new(|_| None))));
                buffer
            },
            |mut buffer| settle(&mut buffer),
            criterion::BatchSize::PerIteration,
        );
    });

    // One character typed mid-document, then the background reparse.
    let mut buffer = rust_buffer();
    let at = buffer.line_range(25_001).start + "    let y".len();
    group.bench_function("incremental_reparse", |bencher| {
        bencher.iter(|| {
            for text in ["x", ""] {
                let revision = buffer.revision();
                let end = at + usize::from(text.is_empty());
                buffer
                    .apply_edits(
                        &[TextEdit {
                            range: ByteRange {
                                start_byte_offset: at,
                                end_byte_offset: end,
                            },
                            text: text.to_string(),
                        }],
                        revision,
                    )
                    .unwrap();
                settle(&mut buffer);
            }
        });
    });

    // Queries run against a current tree, over a window the size of a screen.
    let buffer = rust_buffer();
    let window = buffer.line_range(25_000).start..buffer.line_range(25_060).start;
    group.bench_function("indent_line", |bencher| {
        bencher.iter(|| black_box(buffer.line_indent(black_box(25_001), 4, 4)));
    });
    group.bench_function("highlights_visible_window", |bencher| {
        bencher.iter(|| black_box(buffer.syntax_highlights(window.clone())));
    });
    // A stray identifier before the first `fn` makes error recovery nest the
    // rest of the document thousands of levels deep.
    let mut buffer = rust_buffer();
    let revision = buffer.revision();
    buffer
        .apply_edits(
            &[TextEdit {
                range: ByteRange {
                    start_byte_offset: 0,
                    end_byte_offset: 0,
                },
                text: "a".to_string(),
            }],
            revision,
        )
        .unwrap();
    settle(&mut buffer);
    let top = 0..buffer.line_range(60).start;
    group.bench_function("highlights_after_top_level_error", |bencher| {
        bencher.iter(|| black_box(buffer.syntax_highlights(top.clone())));
    });
    group.bench_function("fold_starts_after_top_level_error", |bencher| {
        bencher.iter(|| black_box(buffer.fold_starts(0..60)));
    });
    // The fold regions and the symbols cache by revision, so each iteration
    // edits first; the number includes that edit and its reparse (about the
    // incremental reparse above, halved).
    let mut buffer = rust_buffer();
    let mut edit_then = |bencher: &mut criterion::Bencher, read: &dyn Fn(&BufferModel)| {
        bencher.iter(|| {
            let revision = buffer.revision();
            buffer
                .apply_edits(
                    &[TextEdit {
                        range: ByteRange {
                            start_byte_offset: 0,
                            end_byte_offset: 0,
                        },
                        text: " ".to_string(),
                    }],
                    revision,
                )
                .unwrap();
            settle(&mut buffer);
            read(&buffer)
        });
    };
    group.bench_function("fold_regions", |bencher| {
        edit_then(bencher, &|buffer| {
            black_box(buffer.fold_regions());
        });
    });
    group.bench_function("symbols", |bencher| {
        edit_then(bencher, &|buffer| {
            black_box(buffer.document_symbols());
        });
    });
    group.finish();

    // A document past the windowed-syntax threshold, whose one editor jumps
    // between two places far apart: each iteration parses two new windows.
    let mut group = c.benchmark_group("syntax_windowed_rust");
    group.sample_size(20);
    let mut buffer = BufferModel::from_text(rust_document().repeat(8));
    assert!(buffer.len() > knot_model::buffer::WINDOWED_SYNTAX_LEN);
    buffer.set_syntax(Some(SyntaxState::new(rust_language(), Arc::new(|_| None))));
    settle(&mut buffer);
    let screen = |line: usize| buffer.line_range(line).start..buffer.line_range(line + 60).start;
    let (near, far) = (screen(100_000), screen(300_000));
    group.bench_function("rewindow", |bencher| {
        bencher.iter(|| {
            for visible in [&near, &far] {
                assert!(buffer.set_visible_range(1, visible.clone()));
                settle(&mut buffer);
            }
        });
    });
    group.finish();

    let mut group = c.benchmark_group("syntax_markdown");
    group.sample_size(20);
    group.bench_function("full_parse_with_injections", |bencher| {
        bencher.iter_batched(
            markdown_buffer,
            |mut buffer| settle(&mut buffer),
            criterion::BatchSize::PerIteration,
        );
    });
    group.finish();
}

fn find(c: &mut Criterion) {
    let buffer = BufferModel::from_text(rust_document());
    let mut group = c.benchmark_group("find_50k_rust");
    group.bench_function("literal_all", |bencher| {
        bencher.iter(|| {
            black_box(
                buffer
                    .find("return", FindOptions::default(), None, usize::MAX)
                    .unwrap(),
            )
        });
    });
    group.bench_function("regex_all", |bencher| {
        let options = FindOptions {
            regex: true,
            ..FindOptions::default()
        };
        bencher.iter(|| {
            black_box(
                buffer
                    .find(r"let \w+ = x \+ \d+", options, None, usize::MAX)
                    .unwrap(),
            )
        });
    });
    group.finish();
}

criterion_group!(benches, syntax, find);
criterion_main!(benches);
