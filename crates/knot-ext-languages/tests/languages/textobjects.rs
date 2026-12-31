//! Runs the text object cases each bundled language package keeps in
//! `test/cases/textobjects.jsonc` through an editor on the registered
//! language, in the [case](knot::test_support::cases) format.
//!
//! A group lists the `languages` its cases run on. An `objects` case names
//! an `object` and expects `after` to mark, in `before`, the match whose
//! outer range holds the marked selection or caret: `«` and `»` around the
//! outer range and `‹` and `›` around the inner one. A `count` of n marks the
//! n-th enclosing match, counting outward from 1. Without a match, `after`
//! is `before` without its markers.
use serde::Deserialize;

use super::bundled::language_packages;
use gpui::TestAppContext;
use knot::test_support::cases::{Failures, read_groups, topic_files, unmark};
use knot::test_support::editing::{Action, run};
use knot::test_support::{TestProduct, TextObject, TextObjectMatch};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ObjectCase {
    object: String,
    #[serde(default = "first")]
    count: usize,
    before: Vec<String>,
    after: Vec<String>,
}

fn first() -> usize {
    1
}

/// `text` with the ranges of `found` marked.
fn marked(text: &str, found: &TextObjectMatch) -> String {
    let mut marks = vec![(found.outer.start, 0, '«'), (found.outer.end, 3, '»')];
    if let Some(inner) = &found.inner {
        marks.extend([(inner.start, 1, '‹'), (inner.end, 2, '›')]);
    }
    marks.sort();
    let mut marked = text.to_owned();
    for (offset, _, mark) in marks.into_iter().rev() {
        marked.insert(offset, mark);
    }
    marked
}

/// Run every case of this topic on the started `product`.
pub fn check(product: &TestProduct, cx: &mut TestAppContext) -> Failures {
    let mut tested = Vec::new();
    let mut failures = Failures::default();
    for path in topic_files(&language_packages(), "textobjects") {
        for group in read_groups(&path, &["languages", "objects"]) {
            for id in group.field::<Vec<String>>("languages") {
                tested.push(id.clone());
                for case in group.cases::<ObjectCase>("objects") {
                    let Some(object) = TextObject::from_name(&case.value.object) else {
                        failures.fail(&case, &id, format!("no object {}", case.value.object));
                        continue;
                    };
                    let (before, selection) = unmark(&case.value.before);
                    let (anchor, caret) = selection.unwrap_or((0, 0));
                    let outcome = run(cx, &id, &before, None, Action::Inspect);
                    let enclosing = outcome
                        .text_objects
                        .enclosing(object, anchor.min(caret)..anchor.max(caret));
                    let actual = match enclosing.get(case.value.count - 1) {
                        Some(found) => marked(&before, found),
                        None => before.clone(),
                    };
                    failures.check(&case, &id, &case.value.after.join("\n"), &actual);
                }
            }
        }
    }

    // A language that registers a textobjects query must have cases.
    let untested: Vec<String> = product
        .languages(cx)
        .into_iter()
        .filter(|language| language.textobjects && !tested.contains(&language.id))
        .map(|language| language.id)
        .collect();
    if !untested.is_empty() {
        failures.record(format!("no text object cases for {untested:?}"));
    }
    failures
}
