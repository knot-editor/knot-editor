//! Drawing an extension tree of 50,000 loaded rows, of which one screen shows.

use criterion::{Criterion, criterion_group, criterion_main};
use knot::test_support::LongTree;

fn tree(c: &mut Criterion) {
    let mut group = c.benchmark_group("tree_50k");
    group.sample_size(20);
    let mut tree = LongTree::new(50_000);
    group.bench_function("draw", |b| b.iter(|| tree.draw()));
    group.bench_function("move_selection", |b| b.iter(|| tree.press("down")));
    group.finish();
}

criterion_group!(benches, tree);
criterion_main!(benches);
