//! Edits and snapshots of a 50,000-line text buffer.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use knot_core::buffer::TextBuffer;

/// 6,250 copies of an eight-line unit: 50,000 lines.
fn document() -> String {
    let mut text = String::new();
    for i in 0..6_250 {
        text.push_str(&format!(
            "fn f{i}(x: u32) -> u32 {{\n    let y = x + {i};\n    if y > 3 {{\n        return y;\n    }}\n    y\n}}\n\n"
        ));
    }
    text
}

fn buffer(c: &mut Criterion) {
    let text = document();
    let middle = text.len() / 2;
    let mut group = c.benchmark_group("buffer_50k");

    // An insert and the delete that undoes it, so the buffer keeps its size.
    group.bench_function("insert_delete_char", |bencher| {
        let mut buffer = TextBuffer::from_text(text.as_str());
        bencher.iter(|| {
            buffer.insert(black_box(middle), "x");
            buffer.delete(middle..middle + 1);
        });
    });

    // A snapshot of a buffer with many edits behind it, as in a long session.
    group.bench_function("snapshot_edited", |bencher| {
        let mut buffer = TextBuffer::from_text(text.as_str());
        for i in 0..2_000 {
            buffer.insert((i * 997) % buffer.len(), "x");
        }
        bencher.iter(|| black_box(buffer.snapshot()));
    });
    group.finish();
}

criterion_group!(benches, buffer);
criterion_main!(benches);
