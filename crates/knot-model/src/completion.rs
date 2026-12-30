//! Completion sessions: requests to the registered providers, the aggregated
//! items and failures they answer with, and the list selection. A session
//! asks its providers once and refilters their items natively, with the
//! user's match styles, as the typed prefix changes; a provider whose answer
//! is `incomplete` is asked again for each new prefix.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

use knot_protocol::{ExtensionId, ExtensionLifecycleId, ProviderRegistrationId};

use crate::matching::{MatchStyle, Matcher, Query};

/// What opened a completion.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CompletionTrigger {
    /// The user asked for the list.
    Invoked,
    /// Typing a word character opened it.
    Typed,
    /// Typing a provider's trigger character opened it.
    Character(char),
}

impl CompletionTrigger {
    fn json(&self) -> serde_json::Value {
        match self {
            Self::Invoked => serde_json::json!({ "kind": "invoked" }),
            Self::Typed => serde_json::json!({ "kind": "typed" }),
            Self::Character(character) => {
                serde_json::json!({ "kind": "character", "character": character.to_string() })
            }
        }
    }
}

/// The kind of a candidate, which selects its row's icon `completion.<kind>`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CompletionKind {
    #[default]
    Text,
    Word,
    Keyword,
    Snippet,
    Function,
    Method,
    Constructor,
    Variable,
    Constant,
    Field,
    Property,
    Class,
    Interface,
    Struct,
    Enum,
    Module,
    Type,
    Unit,
    Value,
    File,
    Folder,
    Color,
    Event,
    Operator,
    Reference,
}

impl CompletionKind {
    /// The kind names a contract result may use, in the order of
    /// [`CompletionKind::icon`]'s table.
    pub const NAMES: [&'static str; 25] = [
        "text",
        "word",
        "keyword",
        "snippet",
        "function",
        "method",
        "constructor",
        "variable",
        "constant",
        "field",
        "property",
        "class",
        "interface",
        "struct",
        "enum",
        "module",
        "type",
        "unit",
        "value",
        "file",
        "folder",
        "color",
        "event",
        "operator",
        "reference",
    ];

    /// The icon name this kind paints.
    pub fn icon(self) -> &'static str {
        match self {
            Self::Text => "completion.text",
            Self::Word => "completion.word",
            Self::Keyword => "completion.keyword",
            Self::Snippet => "completion.snippet",
            Self::Function => "completion.function",
            Self::Method => "completion.method",
            Self::Constructor => "completion.constructor",
            Self::Variable => "completion.variable",
            Self::Constant => "completion.constant",
            Self::Field => "completion.field",
            Self::Property => "completion.property",
            Self::Class => "completion.class",
            Self::Interface => "completion.interface",
            Self::Struct => "completion.struct",
            Self::Enum => "completion.enum",
            Self::Module => "completion.module",
            Self::Type => "completion.type",
            Self::Unit => "completion.unit",
            Self::Value => "completion.value",
            Self::File => "completion.file",
            Self::Folder => "completion.folder",
            Self::Color => "completion.color",
            Self::Event => "completion.event",
            Self::Operator => "completion.operator",
            Self::Reference => "completion.reference",
        }
    }
}

/// One provider's request of an open completion. The provider receives it as
/// the JSON argument of `provideCompletions`, with the document it completes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompletionRequest {
    pub registration: ProviderRegistrationId,
    pub revision: u64,
    pub cursor_byte_offset: usize,
    pub prefix: String,
    pub language_id: Option<String>,
    pub trigger: CompletionTrigger,
    pub generation: u64,
    /// Which of the session's requests to this provider this is; only the
    /// answer to the latest one applies.
    pub sequence: u64,
}

impl CompletionRequest {
    /// The JSON argument `provideCompletions` receives for `document`.
    pub fn argument(&self, document: &str) -> String {
        serde_json::json!({
            "document": document,
            "revision": self.revision,
            "cursorByteOffset": self.cursor_byte_offset,
            "prefix": self.prefix,
            "languageId": self.language_id,
            "trigger": self.trigger.json(),
        })
        .to_string()
    }

    /// The response a provider call settles this request with: the answer in
    /// its JSON result, or why it failed.
    pub fn response(&self, result: Result<String, String>) -> CompletionResponse {
        CompletionResponse {
            registration: self.registration,
            revision: self.revision,
            generation: self.generation,
            sequence: self.sequence,
            result: result.and_then(|text| {
                serde_json::from_str(&text).map_err(|error| {
                    format!("completions must be {{ items, incomplete? }}: {error}")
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
    #[serde(default)]
    pub kind: CompletionKind,
    #[serde(default)]
    pub detail: Option<String>,
    /// What the matcher matches instead of the label.
    #[serde(default)]
    pub filter_text: Option<String>,
}

impl CompletionResultItem {
    /// A candidate with only the required fields.
    pub fn new(label: impl Into<String>, insert_text: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            insert_text: insert_text.into(),
            kind: CompletionKind::default(),
            detail: None,
            filter_text: None,
        }
    }
}

/// A provider's answer: its candidates, and whether they depend on the
/// prefix it was asked for, so that a longer prefix needs a new request.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompletionResult {
    pub items: Vec<CompletionResultItem>,
    #[serde(default)]
    pub incomplete: bool,
}

/// A provider's answer to one request: its result or its failure message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompletionResponse {
    pub registration: ProviderRegistrationId,
    pub revision: u64,
    pub generation: u64,
    pub sequence: u64,
    pub result: Result<CompletionResult, String>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct CompletionItemId(u64);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompletionItem {
    pub id: CompletionItemId,
    pub label: String,
    pub insert_text: String,
    pub provider_label: String,
    pub kind: CompletionKind,
    pub detail: Option<String>,
    /// The byte ranges of `label` the prefix matched; empty when the match
    /// was on its `filter_text`.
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
    /// Whether its answer depends on the prefix it was asked for.
    incomplete: bool,
    /// The prefix of its latest request, once it was asked.
    asked_prefix: Option<String>,
    /// The sequence of the request whose answer is awaited.
    awaiting: Option<u64>,
}

impl SessionProvider {
    /// Whether the provider owes the session an answer it has not been asked
    /// for: the first one, or a new one for `prefix` when its last answer
    /// was incomplete.
    fn is_due(&self, prefix: &str) -> bool {
        match self.state {
            ProviderState::Pending => self.asked_prefix.is_none(),
            ProviderState::Successful(_) => {
                self.incomplete && self.asked_prefix.as_deref() != Some(prefix)
            }
            ProviderState::Failed(_) => false,
        }
    }

    /// Whether the session still waits for it: it was asked, or is to be.
    fn is_pending(&self, prefix: &str) -> bool {
        matches!(self.state, ProviderState::Pending)
            || self.awaiting.is_some()
            || self.is_due(prefix)
    }
}

/// One completion session: the word prefix it completes, as of the buffer
/// revision it last followed, and its providers' answers.
pub struct CompletionController {
    revision: u64,
    prefix_range: Range<usize>,
    prefix: String,
    language_id: Option<String>,
    trigger: CompletionTrigger,
    styles: Vec<MatchStyle>,
    generation: u64,
    next_item_id: u64,
    next_sequence: u64,
    providers: HashMap<ProviderRegistrationId, SessionProvider>,
    matcher: Matcher,
    snapshot: CompletionSnapshot,
}

/// What opens a session: where it completes and who it asks.
pub struct CompletionOpening {
    pub revision: u64,
    /// The word before the caret, and its text.
    pub prefix_range: Range<usize>,
    pub prefix: String,
    pub language_id: Option<String>,
    pub trigger: CompletionTrigger,
    pub styles: Vec<MatchStyle>,
    pub generation: u64,
    pub registrations: Vec<CompletionProviderRegistration>,
}

impl CompletionController {
    pub fn new(opening: CompletionOpening) -> Self {
        let pending_provider_count = opening.registrations.len();
        let providers = opening
            .registrations
            .into_iter()
            .map(|registration| {
                (
                    registration.id,
                    SessionProvider {
                        registration,
                        state: ProviderState::Pending,
                        incomplete: false,
                        asked_prefix: None,
                        awaiting: None,
                    },
                )
            })
            .collect();
        Self {
            revision: opening.revision,
            prefix_range: opening.prefix_range,
            prefix: opening.prefix,
            language_id: opening.language_id,
            trigger: opening.trigger,
            styles: opening.styles,
            generation: opening.generation,
            next_item_id: 1,
            next_sequence: 0,
            providers,
            matcher: Matcher::new(),
            snapshot: CompletionSnapshot {
                items: Arc::from([]),
                pending_provider_count,
                failures: Arc::from([]),
            },
        }
    }

    /// The requests the session owes its providers, oldest registration
    /// first: the first one to each, and a new one to each provider whose
    /// answer is incomplete for the prefix it was asked about. A new request
    /// supersedes the provider's earlier one.
    pub fn take_requests(&mut self) -> Vec<(CompletionProviderRegistration, CompletionRequest)> {
        let mut due = self
            .providers
            .values()
            .filter(|provider| provider.is_due(&self.prefix))
            .map(|provider| provider.registration.clone())
            .collect::<Vec<_>>();
        due.sort_by_key(|provider| provider.id.value());
        due.into_iter()
            .map(|registration| {
                let sequence = self.next_sequence;
                self.next_sequence += 1;
                let provider = self
                    .providers
                    .get_mut(&registration.id)
                    .expect("a due provider is in the session");
                provider.asked_prefix = Some(self.prefix.clone());
                provider.awaiting = Some(sequence);
                let request = CompletionRequest {
                    registration: registration.id,
                    revision: self.revision,
                    cursor_byte_offset: self.prefix_range.end,
                    prefix: self.prefix.clone(),
                    language_id: self.language_id.clone(),
                    trigger: self.trigger.clone(),
                    generation: self.generation,
                    sequence,
                };
                (registration, request)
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

    /// Merge a provider's answer to this session's request, which replaces
    /// the provider's earlier items. An answer to a request made at an
    /// earlier prefix still applies: its items refilter for the current one.
    pub fn apply_response(&mut self, response: CompletionResponse) -> bool {
        if response.generation != self.generation {
            return false;
        }
        let Some(provider) = self.providers.get_mut(&response.registration) else {
            return false;
        };
        if provider.awaiting != Some(response.sequence) {
            return false;
        }
        provider.awaiting = None;
        provider.state = match response.result {
            Ok(result) => {
                provider.incomplete = result.incomplete;
                ProviderState::Successful(
                    result
                        .items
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
                )
            }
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
            if provider.is_pending(&self.prefix) {
                pending_provider_count += 1;
            }
            match &provider.state {
                ProviderState::Pending => {}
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
            .map(|(_, item)| {
                item.item
                    .filter_text
                    .as_deref()
                    .unwrap_or(item.item.label.as_str())
            })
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
                        kind: item.item.kind,
                        detail: item.item.detail.clone(),
                        label_matches: if item.item.filter_text.is_some() {
                            Vec::new()
                        } else {
                            found.ranges
                        },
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
    /// The characters that open a completion asking this provider alone.
    pub trigger_characters: Vec<char>,
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{
        CompletionController, CompletionItem, CompletionItemId, CompletionProviderRegistration,
        CompletionSnapshot, CompletionSurface,
    };
    use super::{
        CompletionKind, CompletionOpening, CompletionRequest, CompletionResponse, CompletionResult,
        CompletionResultItem, CompletionTrigger,
    };
    use crate::matching::{DEFAULT_STYLES, MatchStyle};
    use knot_protocol::{ExtensionId, ExtensionLifecycleId, ProviderRegistrationId};

    fn provider(id: u64, label: &str) -> CompletionProviderRegistration {
        CompletionProviderRegistration {
            id: ProviderRegistrationId::new(id),
            extension: ExtensionId::new(id),
            lifecycle: ExtensionLifecycleId::new(1),
            label: label.into(),
            trigger_characters: Vec::new(),
        }
    }

    fn opening(
        revision: u64,
        prefix: &str,
        generation: u64,
        styles: Vec<MatchStyle>,
        registrations: Vec<CompletionProviderRegistration>,
    ) -> CompletionOpening {
        CompletionOpening {
            revision,
            prefix_range: 0..prefix.len(),
            prefix: prefix.into(),
            language_id: None,
            trigger: CompletionTrigger::Invoked,
            styles,
            generation,
            registrations,
        }
    }

    fn answer(
        request: &CompletionRequest,
        items: Vec<CompletionResultItem>,
        incomplete: bool,
    ) -> CompletionResponse {
        CompletionResponse {
            registration: request.registration,
            revision: request.revision,
            generation: request.generation,
            sequence: request.sequence,
            result: Ok(CompletionResult { items, incomplete }),
        }
    }

    #[test]
    fn a_request_crosses_as_json_and_its_result_parses_into_items() {
        let mut request = CompletionRequest {
            registration: ProviderRegistrationId::new(4),
            revision: 2,
            cursor_byte_offset: 7,
            prefix: "fo".into(),
            language_id: Some("rust".into()),
            trigger: CompletionTrigger::Invoked,
            generation: 3,
            sequence: 5,
        };
        let argument = |request: &CompletionRequest| {
            serde_json::from_str::<serde_json::Value>(&request.argument("doc")).unwrap()
        };
        assert_eq!(
            argument(&request),
            serde_json::json!({
                "document": "doc", "revision": 2, "cursorByteOffset": 7, "prefix": "fo",
                "languageId": "rust", "trigger": { "kind": "invoked" },
            })
        );
        request.language_id = None;
        request.trigger = CompletionTrigger::Character('.');
        let json = argument(&request);
        assert_eq!(json["languageId"], serde_json::Value::Null);
        assert_eq!(
            json["trigger"],
            serde_json::json!({ "kind": "character", "character": "." })
        );
        request.trigger = CompletionTrigger::Typed;
        assert_eq!(
            argument(&request)["trigger"],
            serde_json::json!({ "kind": "typed" })
        );

        assert_eq!(
            request.response(Ok(r#"{"items":[
                {"label":"foo","insertText":"foo()","kind":"function","detail":"fn()","filterText":"fo"},
                {"label":"bar","insertText":"bar"}
            ],"incomplete":true}"#
                .into())),
            CompletionResponse {
                registration: request.registration,
                revision: 2,
                generation: 3,
                sequence: 5,
                result: Ok(CompletionResult {
                    items: vec![
                        CompletionResultItem {
                            label: "foo".into(),
                            insert_text: "foo()".into(),
                            kind: CompletionKind::Function,
                            detail: Some("fn()".into()),
                            filter_text: Some("fo".into()),
                        },
                        CompletionResultItem::new("bar", "bar"),
                    ],
                    incomplete: true,
                }),
            }
        );
        let complete = request
            .response(Ok(r#"{"items":[]}"#.into()))
            .result
            .unwrap();
        assert!(!complete.incomplete);
        for invalid in [
            r#"[{"label":"foo","insertText":"foo"}]"#,
            r#"{"items":[{"label":"foo"}]}"#,
            r#"{"items":[{"label":"a","insertText":"a","kind":"widget"}]}"#,
            "null",
        ] {
            let message = request.response(Ok(invalid.into())).result.unwrap_err();
            assert!(message.contains("items, incomplete"), "{message}");
        }
        assert_eq!(
            request.response(Err("broke".into())).result,
            Err("broke".into())
        );
    }

    #[test]
    fn every_kind_has_a_native_icon_and_the_extension_api_lists_the_same_names() {
        for name in CompletionKind::NAMES {
            let kind: CompletionKind = serde_json::from_str(&format!("\"{name}\"")).unwrap();
            assert_eq!(kind.icon(), format!("completion.{name}"));
            assert!(
                crate::icons::NATIVE_ICONS
                    .iter()
                    .any(|(icon, _)| *icon == kind.icon()),
                "{name}"
            );
        }
        let bootstrap = include_str!("../../knot-host/src/js/bootstrap/contracts.ts");
        let list = bootstrap
            .split("const completionKinds = [")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .expect("bootstrap lists the completion kinds");
        let declared = list
            .split(',')
            .map(|name| name.trim().trim_matches('"'))
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>();
        assert_eq!(declared, CompletionKind::NAMES);
    }

    #[test]
    fn merge_is_deterministic_across_arrival_order_and_deduplicates_insertion_text() {
        fn merged(reverse: bool) -> Vec<(String, String)> {
            let (first, second) = (provider(1, "first"), provider(2, "second"));
            let mut controller = CompletionController::new(opening(
                4,
                "foo",
                7,
                vec![MatchStyle::Prefix],
                vec![first.clone(), second.clone()],
            ));
            let requests = controller.take_requests();
            let responses = [
                answer(
                    &requests[0].1,
                    vec![
                        CompletionResultItem::new("fooOne", "shared"),
                        CompletionResultItem::new("FooTwo", "two"),
                    ],
                    false,
                ),
                answer(
                    &requests[1].1,
                    vec![
                        CompletionResultItem::new("fooThree", "three"),
                        CompletionResultItem::new("fooDuplicate", "shared"),
                        CompletionResultItem::new("bar", "excluded"),
                    ],
                    false,
                ),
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
        let mut controller = CompletionController::new(opening(
            2,
            "",
            3,
            DEFAULT_STYLES.to_vec(),
            vec![first.clone(), second.clone()],
        ));
        let requests = controller.take_requests();

        let mut wrong_generation = answer(&requests[0].1, Vec::new(), false);
        wrong_generation.generation = 2;
        assert!(!controller.apply_response(wrong_generation));
        let visible = answer(
            &requests[0].1,
            vec![CompletionResultItem::new("visible", "visible")],
            false,
        );
        assert!(controller.apply_response(visible));
        assert!(!controller.apply_response(answer(&requests[0].1, Vec::new(), false)));
        assert!(controller.apply_response(CompletionResponse {
            result: Err("recoverable".into()),
            ..answer(&requests[1].1, Vec::new(), false)
        }));

        assert_eq!(controller.snapshot().items[0].label, "visible");
        assert_eq!(controller.snapshot().pending_provider_count, 0);
        assert_eq!(controller.snapshot().failures[0].provider_label, "second");
        assert!(controller.take_requests().is_empty());
    }

    #[test]
    fn an_incomplete_provider_is_asked_again_and_its_new_items_replace_the_old() {
        let (complete, incomplete) = (provider(1, "complete"), provider(2, "incomplete"));
        let mut controller = CompletionController::new(opening(
            1,
            "f",
            1,
            vec![MatchStyle::Prefix],
            vec![complete.clone(), incomplete.clone()],
        ));
        let first = controller.take_requests();
        assert_eq!(first.len(), 2);
        controller.apply_response(answer(
            &first[0].1,
            vec![CompletionResultItem::new("foo", "foo")],
            false,
        ));
        controller.apply_response(answer(
            &first[1].1,
            vec![CompletionResultItem::new("fa", "fa")],
            true,
        ));
        assert!(controller.take_requests().is_empty());

        // The prefix grows: only the incomplete provider is asked, and its old
        // items stay listed (refiltered) until it answers.
        controller.refilter(2, 0..2, "fo".into());
        let again = controller.take_requests();
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].0.id, incomplete.id);
        assert_eq!(again[0].1.prefix, "fo");
        assert_ne!(again[0].1.sequence, first[1].1.sequence);
        assert_eq!(
            controller
                .snapshot()
                .items
                .iter()
                .map(|item| item.label.as_str())
                .collect::<Vec<_>>(),
            ["foo"]
        );
        // Its answer is awaited, so the session stays open on its account.
        assert_eq!(controller.snapshot().pending_provider_count, 1);
        assert!(controller.take_requests().is_empty());

        // The answer to the superseded request no longer applies.
        assert!(!controller.apply_response(answer(
            &first[1].1,
            vec![CompletionResultItem::new("stale", "stale")],
            true,
        )));
        controller.apply_response(answer(
            &again[0].1,
            vec![CompletionResultItem::new("fox", "fox")],
            true,
        ));
        assert_eq!(
            controller
                .snapshot()
                .items
                .iter()
                .map(|item| item.label.as_str())
                .collect::<Vec<_>>(),
            ["foo", "fox"]
        );
    }

    #[test]
    fn an_incomplete_answer_to_an_outdated_prefix_is_asked_again() {
        let slow = provider(1, "slow");
        let mut controller = CompletionController::new(opening(
            1,
            "f",
            1,
            vec![MatchStyle::Prefix],
            vec![slow.clone()],
        ));
        let first = controller.take_requests();
        controller.refilter(2, 0..2, "fo".into());
        // Still waiting for its first answer: nothing to supersede yet.
        assert!(controller.take_requests().is_empty());
        controller.apply_response(answer(
            &first[0].1,
            vec![CompletionResultItem::new("foo", "foo")],
            true,
        ));
        let again = controller.take_requests();
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].1.prefix, "fo");
    }

    #[test]
    fn a_complete_provider_is_not_asked_again_and_filter_text_replaces_the_label_for_matching() {
        let words = provider(1, "words");
        let mut controller = CompletionController::new(opening(
            1,
            "re",
            1,
            vec![MatchStyle::Prefix],
            vec![words.clone()],
        ));
        let request = controller.take_requests();
        controller.apply_response(answer(
            &request[0].1,
            vec![
                CompletionResultItem {
                    kind: CompletionKind::Method,
                    detail: Some("Result".into()),
                    ..CompletionResultItem::new("read()", "read")
                },
                CompletionResultItem {
                    filter_text: Some("remove".into()),
                    ..CompletionResultItem::new("delete", "delete")
                },
                CompletionResultItem::new("other", "other"),
            ],
            false,
        ));
        let items = &controller.snapshot().items;
        assert_eq!(
            items
                .iter()
                .map(|item| item.label.as_str())
                .collect::<Vec<_>>(),
            ["read()", "delete"]
        );
        assert_eq!(items[0].kind, CompletionKind::Method);
        assert_eq!(items[0].detail.as_deref(), Some("Result"));
        assert_eq!(items[0].label_matches, vec![0..2]);
        assert!(items[1].label_matches.is_empty());
        controller.refilter(2, 0..3, "rea".into());
        assert!(controller.take_requests().is_empty());
        assert_eq!(controller.snapshot().items.len(), 1);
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
                        kind: CompletionKind::Text,
                        detail: None,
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
                kind: CompletionKind::Text,
                detail: None,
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
