//! Large generated documents for tests: Markdown, Rust,
//! TypeScript, and Python of 5,000 repeated units each, and plain text of
//! the same size as the control without syntax.

/// How many units every document repeats.
pub const UNITS: usize = 5_000;

/// One generated document.
pub struct LargeDocument {
    /// The language id, or `None` for plain text.
    pub language: Option<&'static str>,
    pub text: String,
}

/// Every document, plain text last.
pub fn all() -> Vec<LargeDocument> {
    [
        Some("markdown"),
        Some("rust"),
        Some("typescript"),
        Some("python"),
        None,
    ]
    .into_iter()
    .map(document)
    .collect()
}

/// The document of `language`, or plain text for `None`.
pub fn document(language: Option<&'static str>) -> LargeDocument {
    let unit: fn(usize) -> String = match language {
        Some("markdown") => markdown,
        Some("rust") => rust,
        Some("typescript") => typescript,
        Some("python") => python,
        None => plain,
        Some(other) => panic!("no large document for {other}"),
    };
    let text = (0..UNITS).map(unit).collect();
    LargeDocument { language, text }
}

impl LargeDocument {
    /// The language id, or `plain text`.
    pub fn name(&self) -> &'static str {
        self.language.unwrap_or("plain text")
    }
}

fn markdown(i: usize) -> String {
    format!("## Section {i}\n\nSome prose.\n\n```rust\nfn f{i}() {{\n    let y = 1;\n}}\n```\n\n")
}

fn rust(i: usize) -> String {
    format!(
        "fn f{i}(x: u32) -> u32 {{\n    let y = x + {i};\n    if y > 3 {{\n        return y;\n    }}\n    y\n}}\n"
    )
}

fn typescript(i: usize) -> String {
    format!(
        "export function f{i}(x: number): number {{\n  const y = x + {i};\n  if (y > 3) {{\n    return y;\n  }}\n  return y;\n}}\n\n"
    )
}

fn python(i: usize) -> String {
    format!("def f{i}(x):\n    y = x + {i}\n    if y > 3:\n        return y\n\n    return y\n\n\n")
}

/// Ten lines, as many as a Markdown unit.
fn plain(i: usize) -> String {
    format!(
        "Line one of part {i}.\n\nLine three of plain prose.\nLine four.\n\nLine six of plain prose.\nLine seven.\nLine eight.\n\nLine ten.\n"
    )
}
