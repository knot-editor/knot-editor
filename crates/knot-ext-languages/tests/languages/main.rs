//! The bundled language packages, run in the real editor.

mod brackets;
mod definitions;
mod editing;
mod folds;
mod highlights;
mod indents;
mod markdown_preview;
mod paste;
mod symbols;
mod textobjects;

use knot::test_support::cases::Failures;

/// One product runs every topic: starting the language packages compiles
/// every query, which costs more than all the cases together. Topics return
/// their failures, so the test reports all of them at once.
#[gpui::test]
fn bundled_language_cases_run_on_their_registered_languages(cx: &mut gpui::TestAppContext) {
    let product = knot::test_support::TestProduct::start(bundled::PACKAGES, cx);
    // Only Markdown has code to run, so only it has an isolate.
    let memory = product.memory_report(cx);
    let isolates = memory
        .lines()
        .filter(|line| line.starts_with("- @knot/"))
        .collect::<Vec<_>>();
    assert!(
        matches!(isolates[..], [line] if line.starts_with("- @knot/language-markdown:")),
        "{memory}"
    );
    let mut failures = Failures::default();
    failures.merge("brackets", brackets::check(&product, cx));
    failures.merge("comments", editing::check(&product, cx));
    failures.merge("folds", folds::check(&product, cx));
    failures.merge("highlights", highlights::check(&product, cx));
    failures.merge("indents", indents::check(&product, cx));
    failures.merge("paste", paste::check_all(&product, cx));
    failures.merge("symbols", symbols::check(&product, cx));
    failures.merge("textobjects", textobjects::check(&product, cx));
    failures.assert_none();
}

mod bundled {
    use std::path::{Path, PathBuf};

    pub const PACKAGES: &[knot_bundled::BundledSource] = knot_ext_languages::PACKAGES;

    /// The directories of the bundled language packages.
    pub fn language_packages() -> Vec<PathBuf> {
        knot::test_support::cases::packages_in(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/@knot"),
        )
        .into_iter()
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("language-"))
        })
        .collect()
    }
}
