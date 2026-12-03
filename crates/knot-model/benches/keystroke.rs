//! Keystroke latency on a 50,000-line Rust document: the model work one
//! typed character and one Enter trigger, through `EditorState` and
//! `BufferModel`, with no view, painting, or input delivery.
//!
//! The document is fully parsed before timing starts. Both benchmarks
//! are settled: a keystroke is timed together with the background
//! parses it triggers, until the syntax tree is current and the editor
//! has applied what waited on it — for Enter, the indent query putting
//! the caret at its final indentation. That is the latency a user
//! perceives, rather than the foreground edit alone, whose cost is
//! small only because the parse and indent work is deferred. Each
//! reset (deleting the typed character, undoing the Enter) settles too
//! and runs outside the timed region.

use std::{hint::black_box, sync::Arc, time::Duration};

mod common;

use common::{rust_document, rust_language};

use criterion::{Criterion, criterion_group, criterion_main};
use knot_model::{
    buffer::BufferModel,
    editor::{EditorSettings, EditorState, Reveal, WrapWidth, commands},
    syntax::SyntaxState,
};

/// A buffer holding the document, parsed to completion, and its editor
/// with the caret at `caret` (a byte offset).
fn fixture(caret: usize) -> (BufferModel, EditorState) {
    let mut buffer = BufferModel::from_text(rust_document());
    // 50,000 text lines, plus the empty line after the final newline.
    assert_eq!(buffer.line_count(), 50_001);
    buffer.set_syntax(Some(SyntaxState::new(rust_language(), Arc::new(|_| None))));
    while let Some(parse) = buffer.start_syntax_parse() {
        let parsed = parse.run().expect("the initial parse succeeds");
        assert!(buffer.finish_syntax_parse(parsed));
    }
    assert!(
        buffer.syntax_is_current(),
        "setup parses the whole document"
    );
    let mut editor = EditorState::new("editor", EditorSettings::default(), &mut buffer);
    editor.set_selection(caret, caret, Reveal::Nearest, &mut buffer);
    (buffer, editor)
}

/// Run background parses until the tree is current, then let the editor
/// apply what waited on it, as the application does when a parse lands.
fn settle(buffer: &mut BufferModel, editor: &mut EditorState) {
    while let Some(parse) = buffer.start_syntax_parse() {
        let parsed = parse.run().expect("the background parse succeeds");
        assert!(buffer.finish_syntax_parse(parsed));
    }
    editor.buffer_changed(buffer);
}

/// The byte offset of column `col` on `line`.
fn offset(buffer: &BufferModel, line: usize, col: usize) -> usize {
    buffer.line_range(line).start + col
}

fn keystroke(c: &mut Criterion) {
    let mut group = c.benchmark_group("keystroke_50k_rust");
    group.sample_size(30);

    // Typing, settled: the caret sits after `let y` on a line in the
    // middle of the file, so the character extends an identifier there,
    // and the timed region ends once the reparsed tree is current.
    let middle_let = 25_001;
    let (mut buffer, mut editor) = fixture(0);
    let caret = offset(&buffer, middle_let, "    let y".len());
    editor.set_selection(caret, caret, Reveal::Nearest, &mut buffer);
    group.bench_function("type_char_settled", |bencher| {
        bencher.iter_custom(|iters| {
            let mut total = Duration::ZERO;
            for _ in 0..iters {
                let started = std::time::Instant::now();
                editor.type_text(None, "x", &mut buffer);
                settle(&mut buffer, &mut editor);
                total += started.elapsed();
                editor.execute_editing_command(commands::DELETE_BACKWARD_COMMAND, &mut buffer);
                settle(&mut buffer, &mut editor);
            }
            total
        });
    });
    black_box(editor.caret());

    // Newline, settled: the caret sits at the end of a `fn ... {` line
    // in the middle of the file. Enter copies no indentation from that
    // line, so the caret only lands indented once the indent query ran
    // on the reparsed tree; the setup check below prints that path.
    let middle_fn = 25_000;
    let (mut buffer, mut editor) = fixture(0);
    let line = buffer.read(buffer.line_range(middle_fn));
    let caret = offset(&buffer, middle_fn, line.trim_end().len());
    editor.set_selection(caret, caret, Reveal::Nearest, &mut buffer);
    editor.execute_editing_command(commands::INSERT_NEWLINE_COMMAND, &mut buffer);
    let foreground_caret = editor.caret();
    let settle_started = std::time::Instant::now();
    settle(&mut buffer, &mut editor);
    eprintln!(
        "newline path check: caret after Enter is at {foreground_caret:?}, \
         and at {:?} after {:?} of settling \
         (column 4 means the indent query positioned the caret)",
        editor.caret(),
        settle_started.elapsed()
    );
    editor.execute_editing_command(commands::UNDO_COMMAND, &mut buffer);
    settle(&mut buffer, &mut editor);
    editor.set_selection(caret, caret, Reveal::Nearest, &mut buffer);
    group.bench_function("insert_newline_settled", |bencher| {
        bencher.iter_custom(|iters| {
            let mut total = Duration::ZERO;
            for _ in 0..iters {
                let started = std::time::Instant::now();
                editor.execute_editing_command(commands::INSERT_NEWLINE_COMMAND, &mut buffer);
                settle(&mut buffer, &mut editor);
                total += started.elapsed();
                editor.execute_editing_command(commands::UNDO_COMMAND, &mut buffer);
                settle(&mut buffer, &mut editor);
                editor.set_selection(caret, caret, Reveal::Nearest, &mut buffer);
            }
            total
        });
    });
    black_box(editor.caret());
    group.finish();
}

/// Typing in the middle of a single 5 MB line of Rust, as in a minified
/// file, settled, with the editor laid out and reporting what it shows as
/// the view does, so the syntax is windowed around the caret.
fn long_line(c: &mut Criterion) {
    let mut group = c.benchmark_group("keystroke_long_line");
    group.sample_size(30);
    let mut text = String::new();
    let mut i = 0;
    while text.len() < 5 << 20 {
        text.push_str(&format!("fn f{i}(x: u32) -> u32 {{ x + {i} }} "));
        i += 1;
    }
    let caret = text.len() / 2;
    for soft_wrap in [false, true] {
        let mut buffer = BufferModel::from_text(text.as_str());
        buffer.set_syntax(Some(SyntaxState::new(rust_language(), Arc::new(|_| None))));
        let settings = EditorSettings {
            soft_wrap,
            ..EditorSettings::default()
        };
        let mut editor = EditorState::new("editor", settings, &mut buffer);
        editor.set_selection(caret, caret, Reveal::Center, &mut buffer);
        let wrap = soft_wrap.then_some(WrapWidth {
            columns: 120,
            tab_size: 4,
        });
        editor.set_wrap(wrap, &buffer);
        editor.lay_out(60., true);
        editor.report_visible_range(&mut buffer);
        settle(&mut buffer, &mut editor);
        let name = if soft_wrap {
            "type_char_wrapped"
        } else {
            "type_char_unwrapped"
        };
        group.bench_function(name, |bencher| {
            bencher.iter_custom(|iters| {
                let mut total = Duration::ZERO;
                for _ in 0..iters {
                    let started = std::time::Instant::now();
                    editor.type_text(None, "x", &mut buffer);
                    editor.lay_out(60., false);
                    editor.report_visible_range(&mut buffer);
                    settle(&mut buffer, &mut editor);
                    total += started.elapsed();
                    editor.execute_editing_command(commands::DELETE_BACKWARD_COMMAND, &mut buffer);
                    settle(&mut buffer, &mut editor);
                }
                total
            });
        });
        black_box(editor.caret());
    }
    group.finish();
}

criterion_group!(benches, keystroke, long_line);
criterion_main!(benches);
