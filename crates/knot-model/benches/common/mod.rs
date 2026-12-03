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

/// The query between the `String.raw` backticks of a bundled query file.
pub fn raw_query(source: &str) -> &str {
    let marker = "String.raw`";
    let start = source
        .find(marker)
        .map(|index| index + marker.len())
        .expect("a String.raw query");
    let end = source[start..]
        .find("`;")
        .map(|index| start + index)
        .expect("a closed query");
    &source[start..end]
}

/// The bundled Rust language, with the queries its package registers.
pub fn rust_language() -> Arc<SyntaxLanguage> {
    let queries = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../extensions/@knot/language-rust/src/queries/"
    );
    let language = SyntaxLanguage::new(
        "rust",
        raw_query(&std::fs::read_to_string(format!("{queries}rust.ts")).unwrap()),
        raw_query(&std::fs::read_to_string(format!("{queries}injections.ts")).unwrap()),
    )
    .unwrap()
    .with_indents(raw_query(
        &std::fs::read_to_string(format!("{queries}indents.ts")).unwrap(),
    ))
    .unwrap()
    .with_folds(raw_query(
        &std::fs::read_to_string(format!("{queries}folds.ts")).unwrap(),
    ))
    .unwrap()
    .with_symbols(raw_query(
        &std::fs::read_to_string(format!("{queries}symbols.ts")).unwrap(),
    ))
    .unwrap();
    Arc::new(language)
}
