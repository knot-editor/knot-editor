//! Prints the process memory after each step of opening a Rust file in a
//! `BufferModel`: reading the text, building the buffer, parsing it with the
//! bundled Rust language, and querying folds and highlights. Each line shows
//! the bytes malloc holds live, which counts tree-sitter's C allocations, and
//! `footprint`'s `phys_footprint`, which also counts freed pages malloc keeps.
//!
//! macOS only: it reads malloc zone statistics and runs `footprint`.
//!
//! Usage: `cargo run --release -p knot-model --example syntax_memory -- <file.rs>`

#[cfg(target_os = "macos")]
#[path = "../benches/common/mod.rs"]
#[allow(dead_code)]
mod common;

#[cfg(target_os = "macos")]
use knot_model::{buffer::BufferModel, syntax::SyntaxState};

#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Default)]
struct MallocStatistics {
    blocks_in_use: u32,
    size_in_use: usize,
    max_size_in_use: usize,
    size_allocated: usize,
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn malloc_zone_statistics(zone: *const u8, statistics: *mut MallocStatistics);
}

#[cfg(target_os = "macos")]
fn report(step: &str) {
    let mut statistics = MallocStatistics::default();
    // SAFETY: a null zone asks for the totals of every zone, written into
    // a struct of the layout malloc declares.
    unsafe { malloc_zone_statistics(std::ptr::null(), &mut statistics) };
    let output = std::process::Command::new("footprint")
        .arg(std::process::id().to_string())
        .output()
        .expect("run footprint");
    let output = String::from_utf8_lossy(&output.stdout);
    let footprint = output
        .lines()
        .find_map(|line| line.trim().strip_prefix("phys_footprint:"))
        .unwrap_or("?")
        .trim()
        .to_owned();
    println!(
        "{step:<14} live {:>6} MB in {:>9} blocks, footprint {footprint}",
        statistics.size_in_use >> 20,
        statistics.blocks_in_use,
    );
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("syntax_memory only runs on macOS");
}

#[cfg(target_os = "macos")]
fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: syntax_memory <file.rs>");
    let language = common::rust_language();
    report("start");
    let text = std::fs::read_to_string(path).expect("read the file");
    report("text");
    let mut buffer = BufferModel::from_text(text);
    report("buffer");
    buffer.set_syntax(Some(SyntaxState::new(
        language,
        std::sync::Arc::new(|_| None),
    )));
    while let Some(parse) = buffer.start_syntax_parse() {
        buffer.finish_syntax_parse(parse.run().expect("the state is alive"));
    }
    report("parsed");
    std::hint::black_box(buffer.fold_regions());
    report("folds");
    let lines = buffer.line_count();
    std::hint::black_box(buffer.syntax_highlights(0..buffer.line_range(60.min(lines - 1)).start));
    report("highlights");
    drop(buffer);
    report("dropped");
}
