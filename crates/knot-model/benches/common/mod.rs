//! Fixtures shared by the `knot-model` benchmarks.

use std::sync::Arc;

use knot_model::syntax::SyntaxLanguage;

/// Lines in the benchmark document: 6,250 copies of an eight-line unit.
pub const UNITS: usize = 6_250;

/// The Rust document: the `large_documents` unit shape at 50,000 lines.
pub fn rust_document() -> String {
    let mut text = String::new();
    for i in 0..UNITS {
        text.push_str(&format!(
            "fn f{i}(x: u32) -> u32 {{\n    let y = x + {i};\n    if y > 3 {{\n        return y;\n    }}\n    y\n}}\n\n"
        ));
    }
    text
}

/// A query file of a bundled language package.
pub fn query(package: &str, path: &str) -> String {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../extensions/@knot");
    std::fs::read_to_string(format!("{root}/{package}/queries/{path}.scm")).unwrap()
}

/// The bundled Rust language, with the queries its package registers.
pub fn rust_language() -> Arc<SyntaxLanguage> {
    let read = |name: &str| query("language-rust", name);
    let language = SyntaxLanguage::new("rust", &read("highlights"), &read("injections"))
        .unwrap()
        .with_indents(&read("indents"))
        .unwrap()
        .with_folds(&read("folds"))
        .unwrap()
        .with_symbols(&read("symbols"))
        .unwrap();
    Arc::new(language)
}
