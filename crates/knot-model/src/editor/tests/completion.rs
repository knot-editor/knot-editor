//! Completion sessions: following edits in their word, refiltering, closing,
//! and accepting with Enter's and Tab's ranges.

use knot_protocol::{ExtensionId, ExtensionKey, ExtensionLifecycleId};

use super::*;
use crate::completion::{
    CompletionProviderRegistration, CompletionResponse, CompletionResult, CompletionResultItem,
    CompletionTrigger,
};

fn providers() -> Vec<CompletionProviderRegistration> {
    vec![CompletionProviderRegistration {
        id: ProviderRegistrationId::new(1),
        owner: ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1)),
        label: "fixture".into(),
        trigger_characters: Vec::new(),
    }]
}

fn answer(request: &CompletionRequest, labels: &[&str], incomplete: bool) -> CompletionResponse {
    CompletionResponse {
        registration: request.registration,
        revision: request.revision,
        generation: request.generation,
        sequence: request.sequence,
        result: Ok(CompletionResult {
            items: labels
                .iter()
                .map(|label| CompletionResultItem::new(*label, *label))
                .collect(),
            incomplete,
        }),
    }
}

impl Fixture {
    /// Open a completion at `caret` and answer it with `labels`.
    fn complete(&mut self, caret: Position, labels: &[&str]) {
        self.place(caret, caret);
        let request = self.open();
        assert!(
            self.editor
                .apply_completion_response(answer(&request, labels, false), &self.buffer)
        );
    }

    /// Open a completion at the caret; returns its request.
    fn open(&mut self) -> CompletionRequest {
        self.editor
            .start_completion(providers(), CompletionTrigger::Invoked, &self.buffer)
            .remove(0)
            .1
    }

    /// The labels the list shows, or `None` when it is closed.
    fn listed(&self) -> Option<Vec<String>> {
        let surface = self.editor.completion_surface()?;
        Some(
            surface
                .snapshot()
                .items
                .iter()
                .map(|item| item.label.clone())
                .collect(),
        )
    }

    fn accept(&mut self, replace_suffix: bool) -> Option<Vec<RecordedCommand>> {
        self.editor
            .accept_selected_completion(replace_suffix, &mut self.buffer)
    }
}

fn labels(labels: &[&str]) -> Option<Vec<String>> {
    Some(labels.iter().map(|label| (*label).to_owned()).collect())
}

#[test]
fn the_list_refilters_natively_as_the_prefix_changes() {
    let mut f = Fixture::new("fo");
    f.complete((0, 2), &["foobar", "fizz", "foo", "bar"]);
    assert_eq!(f.listed(), labels(&["foobar", "foo"]));
    f.type_text("ob");
    assert_eq!(f.listed(), labels(&["foobar"]));
    f.run("editor.delete-backward");
    // An item that only repeats the prefix is hidden.
    assert_eq!(f.text(), "foo");
    assert_eq!(f.listed(), labels(&["foobar"]));
    f.run("editor.delete-backward");
    f.run("editor.delete-backward");
    assert_eq!(f.listed(), labels(&["foobar", "fizz", "foo"]));
    let surface = f.editor.completion_surface().unwrap();
    assert_eq!(surface.snapshot().items[0].label_matches, vec![0..1]);
}

#[test]
fn an_answer_to_an_earlier_prefix_still_applies() {
    let mut f = Fixture::new("f");
    f.place((0, 1), (0, 1));
    let request = f.open();
    f.type_text("o");
    assert!(
        f.editor
            .apply_completion_response(answer(&request, &["fizz", "foo"], false), &f.buffer)
    );
    assert_eq!(f.listed(), labels(&["foo"]));
}

#[test]
fn the_completion_closes_when_the_caret_leaves_the_word() {
    let mut f = Fixture::new("x fo");
    f.complete((0, 4), &["foo"]);
    f.type_text(" ");
    assert_eq!(f.listed(), None);

    let mut f = Fixture::new("x fo");
    f.complete((0, 4), &["foo"]);
    f.run("editor.move-left");
    assert_eq!(f.listed(), labels(&["foo"]));
    f.run("editor.move-left");
    assert_eq!(f.listed(), labels(&["foo"]));
    f.run("editor.move-left");
    assert_eq!(f.listed(), None);

    // Nothing left to show closes it.
    let mut f = Fixture::new("fo");
    f.complete((0, 2), &["foo"]);
    f.type_text("x");
    assert_eq!(f.listed(), None);
    let mut f = Fixture::new("fo");
    f.complete((0, 2), &["foo"]);
    f.type_text("o");
    assert_eq!(f.listed(), None);

    let mut f = Fixture::new("fo");
    f.complete((0, 2), &["foo"]);
    f.run("editor.undo");
    assert_eq!(f.listed(), None);
}

#[test]
fn an_edit_from_elsewhere_closes_the_completion() {
    let mut f = Fixture::new("fo");
    f.complete((0, 2), &["foo"]);
    assert!(f.buffer.replace(0..0, "x").unwrap());
    f.editor.buffer_changed(&mut f.buffer);
    assert_eq!(f.listed(), None);
    assert_eq!(f.accept(false), None);
    assert_eq!(f.text(), "xfo");
}

#[test]
fn the_word_splits_at_the_caret_by_word_segmentation() {
    let model = BufferModel::from_text("x.héllo wörld\n日本");
    let word = |caret| {
        let (prefix, suffix) = crate::editor::completion::completion_word(&model, caret);
        (model.read(prefix), model.read(suffix))
    };
    assert_eq!(word(5), ("hé".into(), "llo".into()));
    assert_eq!(word(2), ("".into(), "héllo".into()));
    assert_eq!(word(8), ("héllo".into(), "".into()));
    assert_eq!(word(9), ("".into(), "wörld".into()));
    assert_eq!(word(15), ("wörld".into(), "".into()));
    // Ideographs are words of their own.
    assert_eq!(word(model.len()), ("本".into(), "".into()));
}

#[test]
fn enter_replaces_the_prefix_and_tab_the_whole_word() {
    let mut f = Fixture::new("föoo bar");
    f.complete((0, 3), &["förest"]);
    assert_eq!(
        f.accept(false),
        Some(vec![RecordedCommand::typed("förest", 2)])
    );
    assert_eq!(f.text(), "förestoo bar");
    assert_eq!(f.editor.caret(), (0, 7));
    assert_eq!(f.listed(), None);
    f.run("editor.undo");
    assert_eq!(f.text(), "föoo bar");

    f.complete((0, 3), &["förest"]);
    let delete = RecordedCommand {
        command: commands::DELETE_FORWARD_COMMAND.into(),
        arguments: knot_protocol::CommandArgumentValue::Null,
    };
    assert_eq!(
        f.accept(true),
        Some(vec![
            delete.clone(),
            delete,
            RecordedCommand::typed("förest", 2)
        ])
    );
    assert_eq!(f.text(), "förest bar");
    assert_eq!(f.accept(false), None);
}

#[test]
fn the_completion_key_context_holds_while_the_list_shows() {
    let mut f = Fixture::new("fo");
    f.complete((0, 2), &["foo", "food"]);
    assert_eq!(f.editor.key_contexts(), [COMPLETION_KEY_CONTEXT]);
    assert!(f.editor.move_completion_selection(1));
    assert_eq!(
        f.accept(false),
        Some(vec![RecordedCommand::typed("food", 2)])
    );
    assert!(f.editor.key_contexts().is_empty());
    assert!(!f.editor.move_completion_selection(1));
}

#[test]
fn an_incomplete_provider_is_asked_again_as_the_word_grows() {
    let mut f = Fixture::new("f");
    f.place((0, 1), (0, 1));
    let request = f.open();
    assert_eq!(request.language_id, None);
    assert_eq!(request.trigger, CompletionTrigger::Invoked);
    assert!(
        f.editor
            .apply_completion_response(answer(&request, &["fab", "fbb"], true), &f.buffer)
    );
    assert!(f.editor.take_completion_requests().is_empty());

    f.type_text("a");
    let again = f.editor.take_completion_requests();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].1.prefix, "fa");
    assert_eq!(again[0].1.revision, f.buffer.revision());
    assert_eq!(f.listed(), labels(&["fab"]));
    assert!(
        f.editor
            .apply_completion_response(answer(&again[0].1, &["fac", "fad"], true), &f.buffer)
    );
    // The answer replaced the provider's items, so the old ones are gone.
    assert_eq!(f.listed(), labels(&["fac", "fad"]));
}

fn dotted_providers() -> Vec<CompletionProviderRegistration> {
    let mut dotted = providers();
    dotted[0].trigger_characters = vec!['.'];
    let mut plain = providers();
    plain[0].id = ProviderRegistrationId::new(2);
    dotted.extend(plain);
    dotted
}

#[test]
fn typing_a_word_character_schedules_a_completion_after_the_delay() {
    let mut f = Fixture::new("");
    f.type_text("f");
    assert_eq!(
        f.editor
            .completion_after_typing("f", &dotted_providers(), &f.buffer),
        TypedCompletion::After(30)
    );
    assert!(f.editor.completion_is_due(&f.buffer));
}

#[test]
fn typing_that_leaves_no_word_at_the_caret_schedules_nothing() {
    let mut f = Fixture::new("");
    f.type_text("a ");
    let typed = |f: &Fixture, text| {
        f.editor
            .completion_after_typing(text, &dotted_providers(), &f.buffer)
    };
    assert_eq!(typed(&f, " "), TypedCompletion::None);
    assert!(!f.editor.completion_is_due(&f.buffer));

    // Deleting never opens one.
    let mut f = Fixture::new("foo");
    f.place((0, 3), (0, 3));
    f.run("editor.delete-backward");
    assert!(f.editor.completion_is_due(&f.buffer));
    assert_eq!(typed(&f, ""), TypedCompletion::None);

    // A selection or an open list leaves nothing to schedule.
    let mut f = Fixture::new("foo");
    f.place((0, 0), (0, 3));
    assert_eq!(typed(&f, "o"), TypedCompletion::None);
    let mut f = Fixture::new("fo");
    f.complete((0, 2), &["foo"]);
    assert_eq!(typed(&f, "o"), TypedCompletion::None);
    assert!(!f.editor.completion_is_due(&f.buffer));
}

#[test]
fn completion_auto_off_schedules_nothing_but_trigger_characters_still_open() {
    let settings = EditorSettings {
        completion_auto: false,
        ..EditorSettings::default()
    };
    let mut f = Fixture::over(BufferModel::from_text(""), settings);
    f.type_text("f");
    assert_eq!(
        f.editor
            .completion_after_typing("f", &dotted_providers(), &f.buffer),
        TypedCompletion::None
    );
    f.type_text(".");
    assert!(matches!(
        f.editor
            .completion_after_typing(".", &dotted_providers(), &f.buffer),
        TypedCompletion::Open { .. }
    ));
}

#[test]
fn a_trigger_character_opens_at_once_for_the_providers_that_declared_it() {
    let mut f = Fixture::new("");
    f.type_text("a.");
    let TypedCompletion::Open {
        providers,
        character,
    } = f
        .editor
        .completion_after_typing(".", &dotted_providers(), &f.buffer)
    else {
        panic!("a trigger character opens a completion");
    };
    assert_eq!(character, '.');
    assert_eq!(
        providers.iter().map(|p| p.id.value()).collect::<Vec<_>>(),
        vec![1]
    );
    let requests =
        f.editor
            .start_completion(providers, CompletionTrigger::Character('.'), &f.buffer);
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].1.trigger, CompletionTrigger::Character('.'));
    assert_eq!(requests[0].1.prefix, "");
}

#[test]
fn a_dismissed_word_opens_no_other_completion() {
    let mut f = Fixture::new("fo");
    f.complete((0, 2), &["food"]);
    f.editor.reject_completion();
    f.type_text("o");
    assert!(!f.editor.completion_is_due(&f.buffer));
    f.type_text(" f");
    assert!(f.editor.completion_is_due(&f.buffer));
}

#[test]
fn a_completion_with_nothing_to_show_yet_has_no_list() {
    let mut f = Fixture::new("fo");
    f.place((0, 2), (0, 2));
    f.open();
    assert_eq!(f.listed(), None);
    assert!(f.editor.key_contexts().is_empty());
}
