//! Compiles every `grammars/<id>/` directory into its own static library, all
//! of them in parallel. A grammar is `parser.c`, an optional `scanner.c`, and
//! the `tree_sitter/*.h` headers they include.

use std::path::{Path, PathBuf};
use std::thread;

fn main() {
    let root = Path::new("grammars");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    thread::scope(|scope| {
        for dir in &dirs {
            scope.spawn(|| compile(dir));
        }
    });
}

fn compile(dir: &Path) {
    let id = dir.file_name().unwrap().to_str().unwrap();
    let mut build = cc::Build::new();
    build.std("c11").include(dir).warnings(false);
    #[cfg(target_env = "msvc")]
    build.flag("-utf-8");
    for file in ["parser.c", "scanner.c"] {
        let path = dir.join(file);
        if path.exists() {
            build.file(path);
        }
    }
    build.compile(&format!("tree-sitter-{id}"));
}
