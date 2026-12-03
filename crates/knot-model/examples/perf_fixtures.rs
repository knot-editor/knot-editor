//! Writes the large-file performance fixtures into a directory: Rust sources
//! of 10 MB and 100 MB, and a minified JavaScript file whose one line is
//! 5 MB.
//!
//! Usage: `cargo run --release -p knot-model --example perf_fixtures -- <directory>`

use std::{fs, path::Path};

const MB: usize = 1024 * 1024;

fn main() {
    let directory = std::env::args()
        .nth(1)
        .expect("usage: perf_fixtures <directory>");
    let directory = Path::new(&directory);
    fs::create_dir_all(directory).expect("create the fixture directory");
    write(directory, "large-10mb.rs", &repeat(10 * MB, rust));
    write(directory, "large-100mb.rs", &repeat(100 * MB, rust));
    let mut minified = repeat(5 * MB, minified);
    minified.push('\n');
    write(directory, "minified-5mb.js", &minified);
}

fn write(directory: &Path, name: &str, text: &str) {
    let path = directory.join(name);
    if fs::read(&path).is_ok_and(|existing| existing == text.as_bytes()) {
        println!("{} is current", path.display());
        return;
    }
    fs::write(&path, text).expect("write a fixture");
    println!("wrote {}", path.display());
}

/// Units of `unit` until the text holds at least `size` bytes.
fn repeat(size: usize, unit: fn(usize) -> String) -> String {
    let mut text = String::with_capacity(size + 256);
    let mut i = 0;
    while text.len() < size {
        text.push_str(&unit(i));
        i += 1;
    }
    text
}

/// The Rust unit of `knot_model::large_documents`.
fn rust(i: usize) -> String {
    format!(
        "fn f{i}(x: u32) -> u32 {{\n    let y = x + {i};\n    if y > 3 {{\n        return y;\n    }}\n    y\n}}\n"
    )
}

fn minified(i: usize) -> String {
    format!("function f{i}(x){{var y=x+{i};if(y>3){{return y}}return y}};")
}
