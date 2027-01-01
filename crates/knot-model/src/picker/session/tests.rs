use super::*;
use crate::matching::DEFAULT_STYLES;

fn session(entries: Vec<PickerEntry>) -> PickerSession {
    PickerSession::new(Some("Pick".into()), Some(entries))
}

fn supplied() -> PickerSession {
    PickerSession::new(Some("Pick".into()), None)
}

fn leaf(label: &str) -> PickerEntry {
    PickerEntry {
        id: Some(label.to_owned()),
        ..PickerEntry::new(label)
    }
}

fn opening(label: &str) -> PickerEntry {
    PickerEntry {
        opens: true,
        ..leaf(label)
    }
}

fn with_actions(label: &str, actions: &[&str]) -> PickerEntry {
    PickerEntry {
        actions: path(actions),
        ..leaf(label)
    }
}

fn action(id: &str) -> PickerAction {
    PickerAction {
        id: id.to_owned(),
        label: id.to_uppercase(),
        icon: None,
    }
}

fn level(title: &str, entries: Option<Vec<PickerEntry>>) -> PickerLevel {
    PickerLevel {
        title: title.to_owned(),
        entries,
        tabs: Vec::new(),
        initial_tab: 0,
        sections: Vec::new(),
        actions: Vec::new(),
    }
}

fn tabs() -> Vec<PickerTab> {
    ["all", "files", "actions"]
        .map(|id| PickerTab {
            id: id.into(),
            label: id.to_uppercase(),
            placeholder: (id != "actions").then(|| format!("Search {id}")),
        })
        .into()
}

fn path(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn ask(query: &str, tab: Option<&str>) -> PickerAsk {
    PickerAsk {
        query: query.to_owned(),
        tab: tab.map(str::to_owned),
        toggled: Vec::new(),
    }
}

fn answer(ids: &[&str], more: bool) -> SuppliedRows {
    SuppliedRows {
        entries: ids.iter().map(|id| leaf(id)).collect(),
        more,
        ..SuppliedRows::default()
    }
}

fn labels(session: &PickerSession) -> Vec<&str> {
    let list = session.list();
    list.matches()
        .iter()
        .map(|found| list.entry(found.entry).label.as_str())
        .collect()
}

fn events(effects: impl IntoIterator<Item = PickerEffect>) -> Vec<PickerEvent> {
    effects
        .into_iter()
        .filter_map(|effect| match effect {
            PickerEffect::Emit(event) => Some(event),
            _ => None,
        })
        .collect()
}

fn edit(session: &mut PickerSession, query: &str) -> Vec<PickerEvent> {
    events(
        session
            .edit_query(query, &DEFAULT_STYLES)
            .unwrap_or_default(),
    )
}

/// Accept the highlighted row, which opens a list.
fn open(session: &mut PickerSession) -> PickerOpen {
    match events(session.confirm()).as_slice() {
        [PickerEvent::Open(open)] => open.clone(),
        other => panic!("expected an open: {other:?}"),
    }
}

/// Accept the highlighted row and answer with `level`.
fn enter_level(session: &mut PickerSession, level: PickerLevel) -> Vec<PickerEffect> {
    let open = open(session);
    session.answer_open(&open, Some(level)).expect("awaited")
}

fn press(session: &mut PickerSession, key: &str) -> Option<Vec<PickerEvent>> {
    let keystroke = Keystroke::parse(key).unwrap();
    session
        .key_before_field(&keystroke)
        .or_else(|| session.key_after_field(&keystroke))
        .map(events)
}

#[test]
fn the_marked_row_starts_highlighted() {
    let marked = PickerEntry {
        selected: true,
        ..leaf("b")
    };
    assert_eq!(session(vec![leaf("a"), marked]).selected_entry(), Some(1));
}

#[test]
fn typing_filters_and_reports_the_highlight_only_when_it_changes() {
    let mut session = session(vec![leaf("Alpha"), leaf("Beta"), leaf("Gamma")]);
    assert_eq!(edit(&mut session, "a"), []);
    assert_eq!(edit(&mut session, "mx"), [PickerEvent::Highlighted(None)]);
    assert_eq!(edit(&mut session, "m"), [PickerEvent::Highlighted(Some(2))]);
    assert_eq!(labels(&session), ["Gamma"]);
    // The field announcing the text the session holds changes nothing.
    assert_eq!(session.edit_query("m", &DEFAULT_STYLES), None);
}

#[test]
fn confirm_accepts_the_selection_and_does_nothing_without_matches() {
    let mut session = session(vec![leaf("Alpha"), leaf("Beta")]);
    session.move_selection(10);
    assert_eq!(events(session.confirm()), [PickerEvent::Confirmed(1)]);
    edit(&mut session, "zzz");
    assert_eq!(session.selected_entry(), None);
    assert_eq!(session.confirm(), []);
    session.set_accepts_query(true);
    assert_eq!(
        events(session.confirm()),
        [PickerEvent::QueryAccepted(ask("zzz", None), None)]
    );
}

#[test]
fn a_disabled_row_cannot_be_accepted() {
    let disabled = PickerEntry {
        disabled: true,
        ..leaf("a")
    };
    let mut session = session(vec![disabled]);
    assert_eq!(session.confirm(), []);
    assert_eq!(session.confirm_alternate(), []);
}

#[test]
fn the_alternate_key_names_the_row_only_when_the_rows_answer_the_field() {
    let mut session = supplied();
    session.supply(&[], &ask("", None), answer(&["a"], false));
    assert_eq!(
        events(session.confirm_alternate()),
        [PickerEvent::Alternate(0)]
    );
    session.set_accepts_query(true);
    assert_eq!(
        events(session.confirm_alternate()),
        [PickerEvent::QueryAccepted(ask("", None), Some(0))]
    );
    edit(&mut session, "x");
    assert_eq!(
        events(session.confirm_alternate()),
        [PickerEvent::QueryAccepted(ask("x", None), None)]
    );
}

#[test]
fn supplied_rows_show_as_given_and_stale_answers_drop() {
    let mut session = supplied();
    session.supply(&[], &ask("", None), answer(&["zed", "alpha"], false));
    // Typing asks for the query and keeps the rows until it is answered.
    assert_eq!(
        edit(&mut session, "a"),
        [PickerEvent::Queried(ask("a", None))]
    );
    assert_eq!(
        session.supply(&[], &ask("", None), answer(&["stale"], false)),
        None
    );
    assert_eq!(labels(&session), ["zed", "alpha"]);
    // The matcher plays no part, and the first row is reported even though
    // its index stays.
    let effects = session
        .supply(&[], &ask("a", None), answer(&["omega", "beta"], false))
        .unwrap();
    assert_eq!(
        effects,
        [
            PickerEffect::ScrollToTop,
            PickerEffect::Emit(PickerEvent::Highlighted(Some(0)))
        ]
    );
    assert_eq!(labels(&session), ["omega", "beta"]);
}

#[test]
fn a_later_answer_keeps_the_highlighted_row_while_it_is_there() {
    let mut session = supplied();
    let ask = ask("", None);
    session.supply(&[], &ask, answer(&["a", "b"], true));
    session.move_selection(1);
    // The kept row is neither reported nor scrolled to.
    assert_eq!(
        session.supply(&[], &ask, answer(&["z", "a", "b"], true)),
        Some(Vec::new())
    );
    assert_eq!(session.selected_entry(), Some(2));
    let effects = session.supply(&[], &ask, answer(&["z", "a"], false));
    assert_eq!(
        events(effects.unwrap()),
        [PickerEvent::Highlighted(Some(0))]
    );
}

#[test]
fn enter_on_rows_for_older_text_waits_for_the_answer() {
    let mut session = supplied();
    session.supply(&[], &ask("", None), answer(&["old"], false));
    edit(&mut session, "ab");
    assert_eq!(events(session.confirm()), [PickerEvent::Pending]);
    // A second Enter announces nothing new, and other keys are swallowed.
    assert_eq!(session.confirm(), []);
    assert_eq!(press(&mut session, "down"), Some(vec![]));
    assert!(session.frozen());
    // An answer to an older query does not release it.
    assert_eq!(
        session.supply(&[], &ask("", None), answer(&["stale"], false)),
        None
    );
    let effects = session.supply(&[], &ask("ab", None), answer(&["new"], false));
    assert_eq!(
        events(effects.unwrap()),
        [PickerEvent::Highlighted(Some(0)), PickerEvent::Confirmed(0)]
    );
    assert!(!session.frozen());
}

#[test]
fn enter_with_no_rows_yet_waits_for_some_or_the_last_answer() {
    let mut session = supplied();
    let ask = ask("", None);
    session.supply(&[], &ask, answer(&[], true));
    assert_eq!(events(session.confirm()), [PickerEvent::Pending]);
    session.supply(&[], &ask, answer(&[], true));
    assert!(session.frozen());
    assert_eq!(session.end_answers(&[], &ask), Some(Vec::new()));
    assert!(!session.frozen());
}

#[test]
fn escape_dismisses_a_picker_that_waits() {
    let mut session = supplied();
    session.confirm();
    assert_eq!(
        press(&mut session, "escape"),
        Some(vec![PickerEvent::Dismissed])
    );
}

#[test]
fn a_toggle_asks_again_and_drops_rows_for_the_old_toggles() {
    let toggle = |id: &str| PickerToggle {
        id: id.to_owned(),
        icon: knot_protocol::IconRef::Name("x".into()),
        tooltip: None,
        toggled: false,
    };
    let on = PickerAsk {
        toggled: path(&["regex"]),
        ..ask("", None)
    };
    let mut session = supplied();
    session.set_toggles(vec![toggle("case"), toggle("regex")]);
    assert_eq!(session.flip_toggle("missing"), None);
    let effects = session.flip_toggle("regex").unwrap();
    assert_eq!(events(effects), [PickerEvent::Queried(on.clone())]);
    assert_eq!(
        session.supply(&[], &ask("", None), answer(&["old"], false)),
        None
    );
    assert!(session.supply(&[], &on, answer(&["new"], false)).is_some());
    assert_eq!(labels(&session), ["new"]);
}

#[test]
fn a_tab_change_asks_again_and_answers_for_another_tab_drop() {
    let mut session = supplied();
    session.set_tabs(tabs(), 0, &DEFAULT_STYLES);
    session.supply(&[], &ask("", Some("all")), answer(&["everything"], false));
    let effects = session.cycle_tab(1, &DEFAULT_STYLES).unwrap();
    assert_eq!(
        events(effects),
        [PickerEvent::Queried(ask("", Some("files")))]
    );
    // The old rows stay until the new tab is answered.
    assert_eq!(
        session.supply(&[], &ask("", Some("all")), answer(&["stale"], false)),
        None
    );
    assert_eq!(labels(&session), ["everything"]);
    session.supply(&[], &ask("", Some("files")), answer(&["main.rs"], false));
    assert_eq!(labels(&session), ["main.rs"]);
    // Enter on rows for another tab waits for the answer, and the tab stays
    // meanwhile.
    session.cycle_tab(1, &DEFAULT_STYLES);
    assert_eq!(events(session.confirm()), [PickerEvent::Pending]);
    assert_eq!(session.cycle_tab(1, &DEFAULT_STYLES), Some(Vec::new()));
    assert_eq!(session.ask(), ask("", Some("actions")));
}

#[test]
fn supplied_rows_can_switch_the_tab_without_asking_again() {
    let mut session = supplied();
    session.set_tabs(tabs(), 0, &DEFAULT_STYLES);
    let all = ask("", Some("all"));
    session.supply(&[], &all, answer(&["one"], false));
    assert_eq!(session.show_tab("nowhere"), None);
    assert_eq!(
        session.show_tab("files"),
        Some(vec![PickerEffect::SetPlaceholder("Search files".into())])
    );
    // The rows answer the new tab, so a later answer for it applies and one
    // for the old tab does not.
    assert!(session.is_answered());
    let files = ask("", Some("files"));
    assert!(
        session
            .supply(&[], &files, answer(&["two"], false))
            .is_some()
    );
    assert_eq!(session.supply(&[], &all, answer(&[], false)), None);
    assert_eq!(labels(&session), ["two"]);
}

#[test]
fn a_tab_without_a_placeholder_shows_the_title() {
    let mut session = session(Vec::new());
    assert_eq!(session.placeholder(), "Pick");
    session.set_tabs(tabs(), 1, &DEFAULT_STYLES);
    assert_eq!(session.placeholder(), "Search files");
    session.cycle_tab(1, &DEFAULT_STYLES);
    assert_eq!(session.placeholder(), "Pick");
    session.cycle_tab(1, &DEFAULT_STYLES);
    assert_eq!(session.placeholder(), "Search all");
}

#[test]
fn actions_replace_the_rows_and_leaving_restores_the_query_and_highlight() {
    let mut session = session(vec![
        with_actions("one", &["open"]),
        with_actions("two", &["rename", "open"]),
        with_actions("three", &[]),
    ]);
    session.set_actions(vec![action("open"), action("rename")]);
    // Rows that offer actions show the hint.
    assert_eq!(session.list().entry(0).hint.as_deref(), Some("→"));
    assert_eq!(session.list().entry(2).hint, None);
    edit(&mut session, "t");
    assert_eq!(labels(&session), ["two", "three"]);
    // The row's own actions, in its order, under an empty query.
    assert_eq!(
        session.show_actions(),
        Some(vec![
            PickerEffect::SetText(String::new()),
            PickerEffect::SetPlaceholder("two".into()),
            PickerEffect::ScrollToTop,
        ])
    );
    assert_eq!(labels(&session), ["RENAME", "OPEN"]);
    assert_eq!((session.query(), session.rows_query()), ("", "t"));
    assert_eq!(session.show_actions(), None);
    // Moving between actions is not reported as a highlight.
    assert_eq!(events(session.move_selection(1)), []);
    assert_eq!(
        session.go_back(),
        Some(vec![
            PickerEffect::SetText("t".into()),
            PickerEffect::SetPlaceholder("Pick".into()),
            PickerEffect::ScrollToSelected,
        ])
    );
    assert_eq!(session.go_back(), None);
    assert_eq!(session.query(), "t");
    assert_eq!(labels(&session), ["two", "three"]);
    // A row without actions has none to show.
    session.move_selection(1);
    assert_eq!(session.show_actions(), None);
}

#[test]
fn choosing_an_action_names_the_row_the_action_and_the_query() {
    let mut session = session(vec![with_actions("one", &["open", "rename"])]);
    session.set_actions(vec![action("open"), action("rename")]);
    edit(&mut session, "o");
    let chosen = [PickerEvent::Action(
        "one".into(),
        "rename".into(),
        "o".into(),
    )];
    assert_eq!(session.run_action("delete"), None);
    assert_eq!(events(session.run_action("rename").unwrap()), chosen);
    session.show_actions();
    session.move_selection(1);
    assert_eq!(events(session.confirm()), chosen);
}

#[test]
fn leaving_the_actions_asks_again_only_for_an_unfinished_list() {
    let rows = |more| SuppliedRows {
        entries: vec![with_actions("a", &["go"])],
        more,
        ..SuppliedRows::default()
    };
    let ask = ask("", None);
    let mut session = supplied();
    session.set_actions(vec![action("go")]);
    session.supply(&[], &ask, rows(false));
    session.show_actions().unwrap();
    assert_eq!(events(session.go_back().unwrap()), []);
    session.supply(&[], &ask, rows(true));
    session.show_actions().unwrap();
    // Answers do not reach a list set aside.
    assert_eq!(session.supply(&[], &ask, rows(false)), None);
    assert_eq!(
        events(session.go_back().unwrap()),
        [PickerEvent::Queried(ask)]
    );
}

#[test]
fn an_opening_row_freezes_the_picker_until_its_list_is_answered() {
    let mut session = session(vec![leaf("plain"), opening("repo")]);
    session.move_selection(1);
    let open = open(&mut session);
    assert_eq!(open.path, ["repo"]);
    assert!(session.frozen());
    assert_eq!(session.confirm(), []);
    // An answer for another row is ignored.
    let other = PickerOpen {
        path: path(&["other"]),
        ..open.clone()
    };
    assert_eq!(
        session.answer_open(&other, Some(level("Other", Some(vec![])))),
        None
    );
    let repo = level("Repo", Some(vec![leaf("pull"), opening("stash")]));
    assert_eq!(
        session.answer_open(&open, Some(repo)),
        Some(vec![
            PickerEffect::SetText(String::new()),
            PickerEffect::SetPlaceholder("Repo".into()),
            PickerEffect::ScrollToTop,
            PickerEffect::Emit(PickerEvent::Highlighted(Some(0))),
        ])
    );
    assert_eq!(session.path(), ["repo"]);
    assert_eq!(session.title(), Some("Repo"));
    assert_eq!(labels(&session), ["pull", "stash"]);
}

#[test]
fn a_late_answer_to_an_earlier_open_of_the_same_row_is_ignored() {
    let mut session = session(vec![opening("repo")]);
    let first = open(&mut session);
    assert_eq!(session.cancel_open(), Some(Vec::new()));
    assert!(!session.frozen());
    let second = open(&mut session);
    assert_eq!(session.answer_open(&first, None), None);
    assert_eq!(
        session.answer_open(&first, Some(level("Stale", Some(vec![])))),
        None
    );
    assert!(session.is_opening());
    assert!(session.answer_open(&second, None).is_some());
    assert!(!session.is_opening());
}

#[test]
fn going_back_restores_each_level_with_its_query_and_highlight() {
    let mut session = session(vec![leaf("alpha"), opening("beta"), opening("gamma")]);
    edit(&mut session, "a");
    session.move_selection(2);
    let gamma = level("Gamma", Some(vec![leaf("one"), opening("two")]));
    enter_level(&mut session, gamma);
    assert_eq!(session.query(), "");
    session.move_selection(1);
    enter_level(&mut session, level("Two", Some(vec![leaf("deep")])));
    assert_eq!(session.path(), ["gamma", "two"]);
    // The top level's query is the one remembered.
    assert_eq!(session.rows_query(), "a");
    let effects = session.go_back().unwrap();
    assert_eq!(events(effects), [PickerEvent::Highlighted(Some(1))]);
    assert_eq!(session.path(), ["gamma"]);
    assert_eq!(labels(&session), ["one", "two"]);
    session.go_back().unwrap();
    assert_eq!((session.title(), session.query()), (Some("Pick"), "a"));
    assert_eq!(session.selected_entry(), Some(2));
    assert_eq!(session.go_back(), None);
}

#[test]
fn the_trail_names_the_lists_down_to_the_one_shown() {
    let mut session = session(vec![opening("fruit")]);
    assert!(session.trail().is_empty());
    assert_eq!(session.titles(), ["Pick"]);
    let mut fruit = level("Fruit", Some(vec![with_actions("apple", &["eat"])]));
    fruit.actions = vec![action("eat")];
    enter_level(&mut session, fruit);
    assert_eq!(session.trail(), ["Pick", "Fruit"]);
    // The action list shows under the title of its list.
    session.show_actions().unwrap();
    assert_eq!(session.trail(), ["Pick", "Fruit"]);
    session.go_back();
    assert_eq!(session.trail(), ["Pick", "Fruit"]);
    session.go_back();
    assert!(session.trail().is_empty());
}

#[test]
fn left_in_an_empty_field_and_escape_pop_a_level_and_escape_at_the_top_dismisses() {
    let mut session = session(vec![opening("repo")]);
    let repo = || level("Repo", Some(vec![leaf("pull")]));
    enter_level(&mut session, repo());
    // ← with text in the field is the field's.
    edit(&mut session, "p");
    assert_eq!(press(&mut session, "left"), None);
    edit(&mut session, "");
    press(&mut session, "left").unwrap();
    assert!(session.path().is_empty());
    enter_level(&mut session, repo());
    press(&mut session, "escape").unwrap();
    assert!(session.path().is_empty());
    assert_eq!(
        press(&mut session, "escape"),
        Some(vec![PickerEvent::Dismissed])
    );
}

#[test]
fn a_picker_shown_for_a_row_below_trails_its_titles_and_steps_back_to_it() {
    let mut session = session(vec![opening("repo")]);
    session.set_under(vec!["Palette".into()]);
    assert_eq!(session.trail(), ["Palette", "Pick"]);
    enter_level(&mut session, level("Repo", Some(vec![leaf("pull")])));
    assert_eq!(session.trail(), ["Palette", "Pick", "Repo"]);
    // Esc pops its own level first, then steps back below.
    press(&mut session, "escape").unwrap();
    assert!(session.path().is_empty());
    assert_eq!(press(&mut session, "left"), Some(vec![PickerEvent::Back]));
}

#[test]
fn actions_inside_a_level_come_from_that_level() {
    let mut session = session(vec![opening("repo")]);
    let mut branches = level(
        "Branches",
        Some(vec![with_actions("main", &["checkout"]), leaf("plain")]),
    );
    branches.actions = vec![action("checkout")];
    enter_level(&mut session, branches);
    session.show_actions().unwrap();
    assert_eq!(labels(&session), ["CHECKOUT"]);
    assert_eq!(session.path(), ["repo"]);
    assert_eq!(
        events(session.confirm()),
        [PickerEvent::Action(
            "main".into(),
            "checkout".into(),
            String::new()
        )]
    );
    // Leaving the action list returns to the level, not above it.
    session.go_back();
    assert_eq!(session.path(), ["repo"]);
    assert_eq!(labels(&session), ["main", "plain"]);
}

#[test]
fn a_queried_level_asks_for_its_rows_and_drops_answers_for_other_levels() {
    let mut session = session(vec![opening("repo")]);
    let top = ask("", None);
    let effects = enter_level(&mut session, level("Files", None));
    assert_eq!(
        events(effects),
        [
            PickerEvent::Queried(top.clone()),
            PickerEvent::Highlighted(None)
        ]
    );
    // An answer meant for the top level does not apply.
    assert_eq!(session.supply(&[], &top, answer(&["stale"], false)), None);
    session.supply(&path(&["repo"]), &top, answer(&["main.rs"], false));
    assert_eq!(labels(&session), ["main.rs"]);
    session.go_back();
    assert_eq!(labels(&session), ["repo"]);
}

#[test]
fn stepping_right_opens_a_row_that_opens_and_otherwise_shows_actions() {
    let mut repo = opening("repo");
    repo.actions = path(&["more"]);
    let mut session = session(vec![repo, with_actions("file", &["more"]), leaf("plain")]);
    session.set_actions(vec![action("more")]);
    // The caret must be at the end of the query.
    assert_eq!(session.step_right(false), None);
    // Its actions stay reachable without stepping right.
    session.show_actions().unwrap();
    session.go_back();
    let effects = session.step_right(true).unwrap();
    assert!(matches!(
        events(effects).as_slice(),
        [PickerEvent::Open(open)] if open.path == ["repo"]
    ));
    session.cancel_open();
    session.move_selection(1);
    session.step_right(true).unwrap();
    assert_eq!(labels(&session), ["MORE"]);
    session.go_back();
    session.move_selection(1);
    assert_eq!(session.step_right(true), None);
}
