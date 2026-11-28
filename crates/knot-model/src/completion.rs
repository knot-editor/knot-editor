//! Completion sessions: requests to the registered providers, the aggregated
//! items and failures they answer with, and the list selection. A session
//! asks its providers once and refilters their items natively, with the
//! user's match styles, as the typed prefix changes.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

use knot_protocol::{ExtensionId, ExtensionLifecycleId, ProviderRegistrationId};

use crate::matching::{MatchStyle, Matcher, Query};

/// One provider's request of an open completion. The provider receives it as
/// the JSON argument of `provideCompletions`, with the document it completes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompletionRequest {
    pub registration: ProviderRegistrationId,
    pub revision: u64,
    pub cursor_byte_offset: usize,
    pub prefix: String,
    pub generation: u64,
}

impl CompletionRequest {
    /// The JSON argument `provideCompletions` receives for `document`.
    pub fn argument(&self, document: &str) -> String {
        serde_json::json!({
            "document": document,
            "revision": self.revision,
            "cursorByteOffset": self.cursor_byte_offset,
            "prefix": self.prefix,
        })
        .to_string()
    }

    /// The response a provider call settles this request with: the items of
    /// its JSON result, or why it failed.
    pub fn response(&self, result: Result<String, String>) -> CompletionResponse {
        CompletionResponse {
            registration: self.registration,
            revision: self.revision,
            generation: self.generation,
            result: result.and_then(|text| {
                serde_json::from_str(&text).map_err(|error| {
                    format!("completions must be a list of {{ label, insertText }}: {error}")
                })
            }),
        }
    }
}

/// One candidate a provider answers with.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionResultItem {
    pub label: String,
    pub insert_text: String,
}

/// A provider's answer to one request: its items or its failure message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompletionResponse {
    pub registration: ProviderRegistrationId,
    pub revision: u64,
    pub generation: u64,
    pub result: Result<Vec<CompletionResultItem>, String>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct CompletionItemId(u64);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompletionItem {
    pub id: CompletionItemId,
    pub label: String,
    pub insert_text: String,
    pub provider_label: String,
    /// The byte ranges of `label` the prefix matched.
    pub label_matches: Vec<Range<usize>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompletionFailure {
    pub provider_label: String,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompletionSnapshot {
    pub items: Arc<[CompletionItem]>,
    pub pending_provider_count: usize,
    pub failures: Arc<[CompletionFailure]>,
}

fn initial_selection(snapshot: &CompletionSnapshot) -> Option<CompletionItemId> {
    snapshot.items.first().map(|item| item.id)
}

fn move_selection(
    snapshot: &CompletionSnapshot,
    selected: &mut Option<CompletionItemId>,
    delta: isize,
) {
    if snapshot.items.is_empty() {
        *selected = None;
        return;
    }
    let index = selected
        .and_then(|selected| snapshot.items.iter().position(|item| item.id == selected))
        .unwrap_or(0);
    let count = snapshot.items.len() as isize;
    let next = if delta.abs() == 1 {
        // Single steps wrap around; larger jumps stop at the ends.
        (index as isize + delta).rem_euclid(count) as usize
    } else {
        (index as isize + delta).clamp(0, count - 1) as usize
    };
    *selected = Some(snapshot.items[next].id);
}

fn preserve_selection(snapshot: &CompletionSnapshot, selected: &mut Option<CompletionItemId>) {
    if selected.is_none_or(|selected| !snapshot.items.iter().any(|item| item.id == selected)) {
        *selected = initial_selection(snapshot);
    }
}

/// The rows the completion list shows at once.
pub const COMPLETION_VISIBLE_ROWS: usize = 8;

/// The native completion list presenting one aggregated snapshot.
pub struct CompletionSurface {
    snapshot: CompletionSnapshot,
    selected: Option<CompletionItemId>,
    /// The index of the first row shown.
    scroll: usize,
}

impl CompletionSurface {
    pub fn attach(snapshot: CompletionSnapshot) -> Self {
        let selected = initial_selection(&snapshot);
        Self {
            snapshot,
            selected,
            scroll: 0,
        }
    }

    pub fn update(&mut self, snapshot: CompletionSnapshot) {
        self.snapshot = snapshot;
        preserve_selection(&self.snapshot, &mut self.selected);
        self.reveal_selection();
    }

    pub fn move_selection(&mut self, delta: isize) {
        move_selection(&self.snapshot, &mut self.selected, delta);
        self.reveal_selection();
    }

    /// Select item `id`, when the list shows it.
    pub fn select(&mut self, id: CompletionItemId) {
        if self.snapshot.items.iter().any(|item| item.id == id) {
            self.selected = Some(id);
            self.reveal_selection();
        }
    }

    pub fn selected_item(&self) -> Option<CompletionItemId> {
        self.selected
    }

    /// The rows shown, at most [`COMPLETION_VISIBLE_ROWS`] from the scroll
    /// position, which keeps the selection in view.
    pub fn visible_items(&self) -> &[CompletionItem] {
        let items = &self.snapshot.items;
        let start = self.scroll.min(items.len());
        &items[start..(start + COMPLETION_VISIBLE_ROWS).min(items.len())]
    }

    fn reveal_selection(&mut self) {
        let items = &self.snapshot.items;
        let index = self
            .selected
            .and_then(|selected| items.iter().position(|item| item.id == selected))
            .unwrap_or(0);
        if index < self.scroll {
            self.scroll = index;
        } else if index >= self.scroll + COMPLETION_VISIBLE_ROWS {
            self.scroll = index + 1 - COMPLETION_VISIBLE_ROWS;
        }
        self.scroll = self
            .scroll
            .min(items.len().saturating_sub(COMPLETION_VISIBLE_ROWS));
    }

    pub fn snapshot(&self) -> &CompletionSnapshot {
        &self.snapshot
    }
}

#[derive(Clone, Debug)]
struct ProviderItem {
    id: CompletionItemId,
    item: CompletionResultItem,
}

#[derive(Clone, Debug)]
enum ProviderState {
    Pending,
    Successful(Vec<ProviderItem>),
    Failed(String),
}

#[derive(Clone, Debug)]
struct SessionProvider {
    registration: CompletionProviderRegistration,
    state: ProviderState,
}

/// One completion session: the word prefix it completes, as of the buffer
/// revision it last followed, and its providers' answers.
pub struct CompletionController {
    revision: u64,
    prefix_range: Range<usize>,
    prefix: String,
    styles: Vec<MatchStyle>,
    generation: u64,
    next_item_id: u64,
    providers: HashMap<ProviderRegistrationId, SessionProvider>,
    matcher: Matcher,
    snapshot: CompletionSnapshot,
}

impl CompletionController {
    /// A session completing `prefix`, the text of `prefix_range` at
    /// `revision`, whose items match it by `styles`.
    pub fn new(
        revision: u64,
        prefix_range: Range<usize>,
        prefix: String,
        styles: Vec<MatchStyle>,
        generation: u64,
        registrations: Vec<CompletionProviderRegistration>,
    ) -> Self {
        let pending_provider_count = registrations.len();
        let providers = registrations
            .into_iter()
            .map(|registration| {
                (
                    registration.id,
                    SessionProvider {
                        registration,
                        state: ProviderState::Pending,
                    },
                )
            })
            .collect();
        Self {
            revision,
            prefix_range,
            prefix,
            styles,
            generation,
            next_item_id: 1,
            providers,
            matcher: Matcher::new(),
            snapshot: CompletionSnapshot {
                items: Arc::from([]),
                pending_provider_count,
                failures: Arc::from([]),
            },
        }
    }

    pub fn requests(&self) -> Vec<(CompletionProviderRegistration, CompletionRequest)> {
        let mut providers = self
            .providers
            .values()
            .map(|provider| provider.registration.clone())
            .collect::<Vec<_>>();
        providers.sort_by_key(|provider| provider.id.value());
        providers
            .into_iter()
            .map(|provider| {
                let request = CompletionRequest {
                    registration: provider.id,
                    revision: self.revision,
                    cursor_byte_offset: self.prefix_range.end,
                    prefix: self.prefix.clone(),
                    generation: self.generation,
                };
                (provider, request)
            })
            .collect()
    }

    pub fn snapshot(&self) -> &CompletionSnapshot {
        &self.snapshot
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn prefix_range(&self) -> Range<usize> {
        self.prefix_range.clone()
    }

    pub fn item(&self, id: CompletionItemId) -> Option<&CompletionItem> {
        self.snapshot.items.iter().find(|item| item.id == id)
    }

    /// Follow an edit inside the word: complete `prefix`, the text of
    /// `prefix_range` at `revision`, refiltering the items already answered.
    pub fn refilter(&mut self, revision: u64, prefix_range: Range<usize>, prefix: String) {
        self.revision = revision;
        self.prefix_range = prefix_range;
        if self.prefix != prefix {
            self.prefix = prefix;
            self.rebuild_snapshot();
        }
    }

    /// Whether nothing is left to show: no item matches, no provider is
    /// still answering, and none failed.
    pub fn is_empty(&self) -> bool {
        self.snapshot.items.is_empty()
            && self.snapshot.pending_provider_count == 0
            && self.snapshot.failures.is_empty()
    }

    /// Merge a provider's answer to this session's request. An answer to a
    /// request made at an earlier prefix still applies: its items refilter
    /// for the current one.
    pub fn apply_response(&mut self, response: CompletionResponse) -> bool {
        if response.generation != self.generation {
            return false;
        }
        let Some(provider) = self.providers.get_mut(&response.registration) else {
            return false;
        };
        if !matches!(provider.state, ProviderState::Pending) {
            return false;
        }
        provider.state = match response.result {
            Ok(items) => ProviderState::Successful(
                items
                    .into_iter()
                    .map(|item| {
                        let id = CompletionItemId(self.next_item_id);
                        self.next_item_id = self
                            .next_item_id
                            .checked_add(1)
                            .expect("completion item identity space exhausted");
                        ProviderItem { id, item }
                    })
                    .collect(),
            ),
            Err(message) => ProviderState::Failed(message),
        };
        self.rebuild_snapshot();
        true
    }

    pub fn provider_unavailable(&mut self, registration: ProviderRegistrationId) -> bool {
        if self.providers.remove(&registration).is_none() {
            return false;
        }
        self.rebuild_snapshot();
        true
    }

    fn rebuild_snapshot(&mut self) {
        let mut providers = self.providers.values().collect::<Vec<_>>();
        providers.sort_by_key(|provider| provider.registration.id.value());
        let mut candidates = Vec::new();
        let mut failures = Vec::new();
        let mut pending_provider_count = 0;
        for provider in providers {
            match &provider.state {
                ProviderState::Pending => pending_provider_count += 1,
                ProviderState::Failed(message) => failures.push(CompletionFailure {
                    provider_label: provider.registration.label.clone(),
                    message: message.clone(),
                }),
                ProviderState::Successful(items) => {
                    // An item that only repeats the typed prefix completes
                    // nothing.
                    candidates.extend(
                        items
                            .iter()
                            .filter(|item| item.item.insert_text != self.prefix)
                            .map(|item| (&provider.registration, item)),
                    );
                }
            }
        }
        let query = Query::new(&self.prefix, &self.styles);
        let labels = candidates
            .iter()
            .map(|(_, item)| item.item.label.as_str())
            .collect::<Vec<_>>();
        // Ranking is stable, so registration order and then each provider's
        // own order break ties.
        let ranked = self.matcher.rank(&query, &labels);
        let mut insertion_texts = HashSet::new();
        let items = ranked
            .into_iter()
            .filter_map(|(index, found)| {
                let (registration, item) = candidates[index];
                insertion_texts
                    .insert(item.item.insert_text.as_str())
                    .then(|| CompletionItem {
                        id: item.id,
                        label: item.item.label.clone(),
                        insert_text: item.item.insert_text.clone(),
                        provider_label: registration.label.clone(),
                        label_matches: found.ranges,
                    })
            })
            .collect::<Vec<_>>();
        self.snapshot = CompletionSnapshot {
            items: items.into(),
            pending_provider_count,
            failures: failures.into(),
        };
    }
}

/// A `completion` contract provider a completion asks, labelled for its rows
/// and failures; registration order ranks its items.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompletionProviderRegistration {
    pub id: ProviderRegistrationId,
    pub extension: ExtensionId,
    pub lifecycle: ExtensionLifecycleId,
    pub label: String,
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{
        CompletionController, CompletionItem, CompletionItemId, CompletionProviderRegistration,
        CompletionSnapshot, CompletionSurface,
    };
    use super::{CompletionRequest, CompletionResponse, CompletionResultItem};
    use crate::matching::{DEFAULT_STYLES, MatchStyle};
    use knot_protocol::{ExtensionId, ExtensionLifecycleId, ProviderRegistrationId};

    fn provider(id: u64, label: &str) -> CompletionProviderRegistration {
        CompletionProviderRegistration {
            id: ProviderRegistrationId::new(id),
            extension: ExtensionId::new(id),
            lifecycle: ExtensionLifecycleId::new(1),
            label: label.into(),
        }
    }

    #[test]
    fn a_request_crosses_as_json_and_its_result_parses_into_items() {
        let request = CompletionRequest {
            registration: ProviderRegistrationId::new(4),
            revision: 2,
            cursor_byte_offset: 7,
            prefix: "fo".into(),
            generation: 3,
        };
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&request.argument("doc")).unwrap(),
            serde_json::json!({
                "document": "doc", "revision": 2, "cursorByteOffset": 7, "prefix": "fo",
            })
        );
        assert_eq!(
            request.response(Ok(
                r#"[{"label":"foo","insertText":"foo()","kind":1}]"#.into()
            )),
            CompletionResponse {
                registration: request.registration,
                revision: 2,
                generation: 3,
                result: Ok(vec![CompletionResultItem {
                    label: "foo".into(),
                    insert_text: "foo()".into(),
                }]),
            }
        );
        for invalid in [r#"[{"label":"foo"}]"#, r#""foo""#, "null"] {
            let message = request.response(Ok(invalid.into())).result.unwrap_err();
            assert!(message.contains("label, insertText"), "{message}");
        }
        assert_eq!(
            request.response(Err("broke".into())).result,
            Err("broke".into())
        );
    }

    #[test]
    fn merge_is_deterministic_across_arrival_order_and_deduplicates_insertion_text() {
        fn merged(reverse: bool) -> Vec<(String, String)> {
            let (first, second) = (provider(1, "first"), provider(2, "second"));
            let mut controller = CompletionController::new(
                4,
                0..3,
                "foo".into(),
                vec![MatchStyle::Prefix],
                7,
                vec![first.clone(), second.clone()],
            );
            let responses = [
                CompletionResponse {
                    registration: first.id,
                    revision: 4,
                    generation: 7,
                    result: Ok(vec![
                        CompletionResultItem {
                            label: "fooOne".into(),
                            insert_text: "shared".into(),
                        },
                        CompletionResultItem {
                            label: "FooTwo".into(),
                            insert_text: "two".into(),
                        },
                    ]),
                },
                CompletionResponse {
                    registration: second.id,
                    revision: 4,
                    generation: 7,
                    result: Ok(vec![
                        CompletionResultItem {
                            label: "fooThree".into(),
                            insert_text: "three".into(),
                        },
                        CompletionResultItem {
                            label: "fooDuplicate".into(),
                            insert_text: "shared".into(),
                        },
                        CompletionResultItem {
                            label: "bar".into(),
                            insert_text: "excluded".into(),
                        },
                    ]),
                },
            ];
            for response in if reverse {
                responses.into_iter().rev().collect::<Vec<_>>()
            } else {
                responses.into_iter().collect()
            } {
                assert!(controller.apply_response(response));
            }
            controller
                .snapshot()
                .items
                .iter()
                .map(|item| (item.label.clone(), item.provider_label.clone()))
                .collect()
        }

        let expected = vec![
            ("fooOne".into(), "first".into()),
            ("FooTwo".into(), "first".into()),
            ("fooThree".into(), "second".into()),
        ];
        assert_eq!(merged(false), expected);
        assert_eq!(merged(true), expected);
    }

    #[test]
    fn superseded_duplicate_and_failed_responses_are_isolated() {
        let (first, second) = (provider(1, "first"), provider(2, "second"));
        let mut controller = CompletionController::new(
            2,
            0..0,
            String::new(),
            DEFAULT_STYLES.to_vec(),
            3,
            vec![first.clone(), second.clone()],
        );

        assert!(!controller.apply_response(CompletionResponse {
            registration: first.id,
            revision: 2,
            generation: 2,
            result: Ok(Vec::new()),
        }));
        assert!(controller.apply_response(CompletionResponse {
            registration: first.id,
            revision: 2,
            generation: 3,
            result: Ok(vec![CompletionResultItem {
                label: "visible".into(),
                insert_text: "visible".into(),
            }]),
        }));
        assert!(!controller.apply_response(CompletionResponse {
            registration: first.id,
            revision: 2,
            generation: 3,
            result: Ok(Vec::new()),
        }));
        assert!(controller.apply_response(CompletionResponse {
            registration: second.id,
            revision: 2,
            generation: 3,
            result: Err("recoverable".into()),
        }));

        assert_eq!(controller.snapshot().items[0].label, "visible");
        assert_eq!(controller.snapshot().pending_provider_count, 0);
        assert_eq!(controller.snapshot().failures[0].provider_label, "second");
    }

    #[test]
    fn surface_updates_preserve_selection_while_replacement_resets_it() {
        fn snapshot(items: &[(u64, &str)]) -> CompletionSnapshot {
            CompletionSnapshot {
                items: items
                    .iter()
                    .map(|(id, label)| CompletionItem {
                        id: CompletionItemId(*id),
                        label: (*label).into(),
                        insert_text: (*label).into(),
                        provider_label: "fixture".into(),
                        label_matches: Vec::new(),
                    })
                    .collect::<Vec<_>>()
                    .into(),
                pending_provider_count: 0,
                failures: Arc::from([]),
            }
        }

        let mut list = CompletionSurface::attach(snapshot(&[(1, "one"), (2, "two")]));
        list.move_selection(1);
        assert_eq!(list.selected_item(), Some(CompletionItemId(2)));
        let reordered = snapshot(&[(3, "three"), (2, "two"), (1, "one")]);
        list.update(reordered);
        assert_eq!(list.selected_item(), Some(CompletionItemId(2)));
    }

    #[test]
    fn single_steps_wrap_while_larger_jumps_stop_at_the_ends() {
        let items = (1..=3)
            .map(|id| CompletionItem {
                id: CompletionItemId(id),
                label: format!("item{id}"),
                insert_text: format!("item{id}"),
                provider_label: "fixture".into(),
                label_matches: Vec::new(),
            })
            .collect::<Vec<_>>();
        let mut list = CompletionSurface::attach(CompletionSnapshot {
            items: items.into(),
            pending_provider_count: 0,
            failures: Arc::from([]),
        });
        list.move_selection(-1);
        assert_eq!(list.selected_item(), Some(CompletionItemId(3)));
        list.move_selection(1);
        assert_eq!(list.selected_item(), Some(CompletionItemId(1)));
        list.move_selection(10);
        assert_eq!(list.selected_item(), Some(CompletionItemId(3)));
        list.move_selection(-10);
        assert_eq!(list.selected_item(), Some(CompletionItemId(1)));
    }
}
