//! Runs the symbol cases each bundled language package keeps in
//! `test/cases/symbols.jsonc` through an editor on the registered language,
//! in the [case](knot::test_support::cases) format.
//!
//! A group lists the `languages` its cases run on. An `outline` case expects
//! `after` to list the symbols of `before` in document order, one
//! `kind name` per line, indented two spaces per level of nesting.
use super::bundled::language_packages;
use super::indents::IndentCase;
use gpui::TestAppContext;
use knot::test_support::TestProduct;
use knot::test_support::cases::{Failures, read_groups, topic_files, unmark};
use knot::test_support::editing::{Action, run};

/// Run every case of this topic on the started `product`.
pub fn check(product: &TestProduct, cx: &mut TestAppContext) -> Failures {
    let mut tested = Vec::new();
    let mut failures = Failures::default();
    for path in topic_files(&language_packages(), "symbols") {
        for group in read_groups(&path, &["languages", "outline"]) {
            for id in group.field::<Vec<String>>("languages") {
                tested.push(id.clone());
                for case in group.cases::<IndentCase>("outline") {
                    let (before, _) = unmark(&case.value.before);
                    let outcome = run(cx, &id, &before, None, Action::Inspect);
                    let actual = outcome.symbols.join("\n");
                    failures.check(&case, &id, &case.value.after.join("\n"), &actual);
                }
            }
        }
    }

    // A language that registers a symbols query must have cases.
    let untested: Vec<String> = product
        .languages(cx)
        .into_iter()
        .filter(|language| language.symbols && !tested.contains(&language.id))
        .map(|language| language.id)
        .collect();
    if !untested.is_empty() {
        failures.record(format!("no symbol cases for {untested:?}"));
    }
    failures
}
