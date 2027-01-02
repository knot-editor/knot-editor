//! What the keyboard and the pointer do to a tree: speed search over the
//! loaded rows, arrow navigation, action focus, running rows, and activation.

use std::collections::HashMap;
use std::ops::Range;

use knot_protocol::{
    CommandArgumentValue, TreeAction, TreeCollapsibleState, TreeItem, TreeItemKind,
};

use super::{SelectionMode, TreeEffect, TreeState, VisibleRow, selectable_position};
use crate::keys::{Keystroke, Modifiers};
use crate::matching::{MatchStyle, Matcher, Query};

/// How a row was activated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TreeGesture {
    Click,
    DoubleClick,
    MiddleClick,
    RightClick,
    Enter,
}

impl TreeGesture {
    /// The gesture's name in the extension API.
    pub fn name(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::DoubleClick => "doubleClick",
            Self::MiddleClick => "middleClick",
            Self::RightClick => "rightClick",
            Self::Enter => "enter",
        }
    }

    /// Whether the gesture expands or collapses an expandable row.
    fn toggles(self) -> bool {
        matches!(self, Self::Click | Self::Enter)
    }
}

/// Keyboard action mode: the row whose actions are being navigated, or frame
/// actions when no row qualifies.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActionFocus {
    pub row: Option<String>,
    pub index: usize,
}

/// Typeahead over the loaded rows: the typed query, the rows it matches in
/// display order with the label ranges to highlight, and the current match.
#[derive(Debug)]
pub struct SpeedSearch {
    pub query: String,
    pub matches: Vec<String>,
    pub ranges: HashMap<String, Vec<Range<usize>>>,
    pub current: usize,
}

/// The character a key types, if it types one.
pub fn typed_character(keystroke: &Keystroke) -> Option<char> {
    let modifiers = &keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
        return None;
    }
    let text = match (&keystroke.key_char, keystroke.key.as_str()) {
        (Some(text), _) => text.clone(),
        (None, "space") => " ".to_owned(),
        (None, key) if key.chars().count() == 1 && modifiers.shift => key.to_uppercase(),
        (None, key) if key.chars().count() == 1 => key.to_owned(),
        _ => return None,
    };
    let mut chars = text.chars();
    let character = chars.next()?;
    (chars.next().is_none() && !character.is_control()).then_some(character)
}

impl TreeState {
    pub fn search(&self) -> Option<&SpeedSearch> {
        self.search.as_ref()
    }

    pub fn action_focus(&self) -> Option<&ActionFocus> {
        self.action_focus.as_ref()
    }

    pub fn clear_action_focus(&mut self) {
        self.action_focus = None;
    }

    /// Replace the toolbar actions, dropping a focus on one that is gone.
    pub fn set_frame_actions(&mut self, actions: Vec<TreeAction>) {
        self.frame_actions = actions;
        if self
            .action_focus
            .as_ref()
            .is_some_and(|focus| focus.row.is_none() && focus.index >= self.frame_actions.len())
        {
            self.action_focus = None;
        }
    }

    pub fn frame_actions(&self) -> &[TreeAction] {
        &self.frame_actions
    }

    /// The frame actions the toolbar shows as buttons.
    pub fn frame_bar_actions(&self) -> Vec<TreeAction> {
        let mut actions = self.frame_actions.clone();
        actions.retain(|action| !action.menu_only);
        actions
    }

    /// The frame actions the options menu of the pane showing this tree
    /// lists.
    pub fn frame_menu_actions(&self) -> Vec<TreeAction> {
        let mut actions = self.frame_actions.clone();
        actions.retain(|action| action.menu_only);
        actions
    }

    /// Every action of a row.
    pub fn actions_for_row(&self, id: &str) -> Vec<TreeAction> {
        self.item(id)
            .map(|item| item.actions.clone())
            .unwrap_or_default()
    }

    /// The actions the context menu of `rows` offers: every one of a lone
    /// row, and of several the first row's `multiple` ones whose command all
    /// the others have too.
    pub fn actions_for_rows(&self, rows: &[String]) -> Vec<TreeAction> {
        if let [row] = rows {
            return self.actions_for_row(row);
        }
        let items = self.items_of(rows);
        let Some((first, rest)) = items.split_first() else {
            return Vec::new();
        };
        let mut actions = first.actions.clone();
        actions.retain(|action| {
            action.multiple
                && rest
                    .iter()
                    .all(|item| multiple_action(item, &action.command).is_some())
        });
        actions
    }

    /// The actions a row shows as buttons.
    pub fn inline_actions_for_row(&self, id: &str) -> Vec<TreeAction> {
        let mut actions = self.actions_for_row(id);
        actions.retain(|action| !action.menu_only);
        actions
    }

    /// The command row `row` is running.
    pub fn running(&self, row: &str) -> Option<&str> {
        self.running.get(row).map(String::as_str)
    }

    /// Show row `row` running `command`; its other actions wait for it.
    pub fn start_running(&mut self, row: String, command: String) {
        self.running.insert(row, command);
    }

    pub fn finish_running(&mut self, row: &str) {
        self.running.remove(row);
    }

    /// Run `action`, which the context menu or a button offered for `rows`,
    /// or the frame when there are none; nothing while one of the rows runs a
    /// command. Of several, the rows that lost the action since are left out.
    /// An action that is not `multiple` but runs on several rows is a
    /// `resource` menu item, which acts on their resources.
    pub fn invoke_action(&self, rows: Vec<String>, action: TreeAction) -> Option<TreeEffect> {
        let provider = self.provider?;
        if rows.iter().any(|row| self.running.contains_key(row)) {
            return None;
        }
        let (rows, arguments) = match rows.as_slice() {
            [_] if action.multiple => (rows, CommandArgumentValue::Array(vec![action.arguments])),
            _ if !action.multiple || rows.is_empty() => (rows, action.arguments),
            _ => {
                let (rows, arguments): (Vec<_>, Vec<_>) = self
                    .items_of(&rows)
                    .into_iter()
                    .filter_map(|item| {
                        let action = multiple_action(item, &action.command)?;
                        Some((item.id.clone(), action.arguments.clone()))
                    })
                    .unzip();
                if rows.is_empty() {
                    return None;
                }
                (rows, CommandArgumentValue::Array(arguments))
            }
        };
        let resources = rows
            .iter()
            .map(|row| self.item(row).and_then(|item| item.resource.clone()))
            .collect();
        Some(TreeEffect::Invoke {
            provider,
            command: action.command,
            arguments,
            resources,
            rows,
        })
    }

    /// Set the command that Enter runs on several selected rows.
    pub fn set_open_selection(&mut self, command: Option<String>) {
        self.open_selection = command;
    }

    /// Run the command for opening the selected rows, with an array of their
    /// `arguments`.
    fn open_selected(&self) -> Option<TreeEffect> {
        let arguments = self
            .items_of(&self.selection().ids)
            .into_iter()
            .map(|item| item.arguments.clone())
            .collect();
        Some(TreeEffect::Invoke {
            provider: self.provider?,
            command: self.open_selection.clone()?,
            arguments: CommandArgumentValue::Array(arguments),
            resources: Vec::new(),
            rows: Vec::new(),
        })
    }

    /// Click row `id`, the `count`th time in a row, with the modifiers of
    /// macOS lists when `mac`. With modifiers the click only changes which
    /// rows are selected, unless the tree selects one at most.
    pub fn click(
        &mut self,
        id: &str,
        count: usize,
        modifiers: &Modifiers,
        mac: bool,
    ) -> Vec<TreeEffect> {
        let multiple = self.selection.mode == SelectionMode::Multiple;
        let toggle = if mac {
            modifiers.platform
        } else {
            modifiers.control
        };
        let effect = match (multiple && modifiers.shift, multiple && toggle) {
            (false, false) => {
                let gesture = if count >= 2 {
                    TreeGesture::DoubleClick
                } else {
                    TreeGesture::Click
                };
                return self.activate(id, gesture);
            }
            (true, true) if !mac => self.add_range(id),
            (true, _) => self.select_range(id),
            (false, true) => self.toggle_selected(id),
        };
        self.action_focus = None;
        Vec::from_iter(effect)
    }

    /// Activate row `id` with `gesture`: select it, and toggle it or run its
    /// command.
    pub fn activate(&mut self, id: &str, gesture: TreeGesture) -> Vec<TreeEffect> {
        let mut effects = Vec::new();
        let Some(item) = self.item(id).cloned() else {
            return effects;
        };
        if item.selectable {
            effects.extend(self.select(Some(id.to_owned())));
        }
        // A group header organizes rows and exposes actions; it only
        // toggles when it is collapsible.
        if item.kind == TreeItemKind::Group && item.collapsible_state == TreeCollapsibleState::None
        {
            return effects;
        }
        match item.collapsible_state {
            TreeCollapsibleState::None => {
                if let (Some(provider), Some(command)) = (self.provider, item.command) {
                    let arguments = CommandArgumentValue::Object(
                        [
                            (
                                "gesture".to_owned(),
                                CommandArgumentValue::String(gesture.name().to_owned()),
                            ),
                            ("arguments".to_owned(), item.arguments),
                        ]
                        .into(),
                    );
                    effects.push(TreeEffect::Invoke {
                        provider,
                        command,
                        arguments,
                        resources: vec![item.resource],
                        rows: Vec::new(),
                    });
                }
            }
            _ if gesture.toggles() => effects.extend(self.toggle_expanded(id)),
            _ => {}
        }
        self.refresh_search(true);
        effects
    }

    /// Collapse row `id` if it is expanded, otherwise expand it.
    fn toggle_expanded(&mut self, id: &str) -> Vec<TreeEffect> {
        self.collapse(id)
            .unwrap_or_else(|| Vec::from_iter(self.expand(id)))
    }

    /// Match the query against the visible rows and move to the best match,
    /// or keep the current one when `keep_current` and it still matches.
    pub(super) fn refresh_search(&mut self, keep_current: bool) {
        let Some(search) = self.search.take() else {
            return;
        };
        let rows = self.rows();
        let labels = rows
            .items()
            .filter(|(_, item)| item.selectable)
            .map(|(_, item)| (&item.id, &item.label.text))
            .collect::<Vec<_>>();
        let styles = [MatchStyle::Substring, MatchStyle::Flex];
        // Speed search ignores case, so the query is never smart-cased.
        let query = Query::new(&search.query.to_lowercase(), &styles);
        let ranked = Matcher::new().rank(
            &query,
            &labels
                .iter()
                .map(|(_, label)| label.as_str())
                .collect::<Vec<_>>(),
        );
        let best = ranked.first().map(|(index, _)| labels[*index].0.clone());
        let mut found = ranked.iter().map(|(index, _)| *index).collect::<Vec<_>>();
        found.sort_unstable();
        let matches = found
            .iter()
            .map(|index| labels[*index].0.clone())
            .collect::<Vec<_>>();
        let ranges = ranked
            .into_iter()
            .map(|(index, found)| (labels[index].0.clone(), found.ranges))
            .collect();
        let previous = keep_current
            .then(|| search.matches.get(search.current))
            .flatten()
            .filter(|id| matches.contains(id))
            .cloned();
        let current = previous
            .or(best)
            .and_then(|id| matches.iter().position(|candidate| *candidate == id))
            .unwrap_or(0);
        self.search = Some(SpeedSearch {
            query: search.query,
            matches,
            ranges,
            current,
        });
    }

    /// Select the current search match and scroll it into view.
    fn select_search_match(&mut self) -> Vec<TreeEffect> {
        let Some(id) = self
            .search
            .as_ref()
            .and_then(|search| search.matches.get(search.current).cloned())
        else {
            return Vec::new();
        };
        let position = self.rows().position(&id);
        let mut effects = Vec::from_iter(self.select(Some(id)));
        effects.extend(position.map(TreeEffect::Scroll));
        effects
    }

    /// Handle a key while the search is active or starting; none when the
    /// key belongs to ordinary navigation.
    fn search_key(&mut self, keystroke: &Keystroke) -> Option<Vec<TreeEffect>> {
        let key = keystroke.key.to_lowercase();
        let Some(search) = &mut self.search else {
            let character = typed_character(keystroke).filter(|c| !c.is_whitespace())?;
            self.search = Some(SpeedSearch {
                query: character.to_string(),
                matches: Vec::new(),
                ranges: HashMap::new(),
                current: 0,
            });
            self.refresh_search(false);
            return Some(self.select_search_match());
        };
        match key.as_str() {
            "escape" => self.search = None,
            "backspace" => {
                search.query.pop();
                if search.query.is_empty() {
                    self.search = None;
                } else {
                    self.refresh_search(false);
                    return Some(self.select_search_match());
                }
            }
            "up" | "down" => {
                let count = search.matches.len();
                if count > 0 {
                    search.current = if key == "down" {
                        (search.current + 1) % count
                    } else {
                        (search.current + count - 1) % count
                    };
                    return Some(self.select_search_match());
                }
            }
            // Enter and the other navigation keys act on the selected row
            // and end the search.
            "enter" | "left" | "right" | "home" | "end" | "pageup" | "pagedown" | "tab" => {
                self.search = None;
                return None;
            }
            _ => {
                search.query.push(typed_character(keystroke)?);
                self.refresh_search(false);
                return Some(self.select_search_match());
            }
        }
        Some(Vec::new())
    }

    /// Enter keyboard action mode for the current row, falling back to the
    /// frame's toolbar when that row exposes no actions.
    pub fn enter_action_focus(&mut self) {
        if let Some(lead) = self.lead().map(str::to_owned)
            && !self.running.contains_key(&lead)
            && !self.inline_actions_for_row(&lead).is_empty()
        {
            self.action_focus = Some(ActionFocus {
                row: Some(lead),
                index: 0,
            });
        } else if !self.frame_bar_actions().is_empty() {
            self.action_focus = Some(ActionFocus {
                row: None,
                index: 0,
            });
        }
    }

    /// Handle a key in action mode; none when the key is not for it.
    fn action_key(&mut self, key: &str) -> Option<ActionKey> {
        let focus = self.action_focus.clone()?;
        let actions = match &focus.row {
            Some(row) => self.inline_actions_for_row(row),
            None => self.frame_bar_actions(),
        };
        if actions.is_empty() {
            // The focused row disappeared (for example after a refresh); let
            // the arrow still move the row cursor.
            self.action_focus = None;
            return None;
        }
        // A running row's actions are all disabled: there is nothing to
        // move to or run.
        let busy = focus
            .row
            .as_ref()
            .is_some_and(|row| self.running.contains_key(row));
        let mut effects = Vec::new();
        match key {
            "up" | "down" | "enter" | "space" if busy => {}
            "up" | "down" => {
                let index = if key == "up" {
                    focus.index.saturating_sub(1)
                } else {
                    (focus.index + 1).min(actions.len() - 1)
                };
                self.action_focus = Some(ActionFocus {
                    row: focus.row,
                    index,
                });
            }
            "enter" | "space" => {
                let action = actions[focus.index.min(actions.len() - 1)].clone();
                effects.extend(self.invoke_action(Vec::from_iter(focus.row), action));
            }
            "escape" | "left" => self.action_focus = None,
            _ => return Some(ActionKey::Unclaimed),
        }
        Some(ActionKey::Claimed(effects))
    }

    /// Handle a key: action mode, then speed search, then navigation among
    /// the rows, with the modifiers of macOS lists when `mac`. None when the
    /// tree ignores it.
    pub fn key_down(&mut self, keystroke: &Keystroke, mac: bool) -> Option<Vec<TreeEffect>> {
        let key = keystroke.key.to_lowercase();
        match self.action_key(&key) {
            Some(ActionKey::Claimed(effects)) => return Some(effects),
            Some(ActionKey::Unclaimed) => return None,
            None => {}
        }
        if let Some(effects) = self.search_key(keystroke) {
            return Some(effects);
        }
        let rows = self.rows();
        let first = rows.selectable(0..rows.len()).next()?;
        let current = self
            .lead()
            .and_then(|lead| selectable_position(&rows, lead));
        let multiple = self.selection.mode == SelectionMode::Multiple;
        let modifiers = &keystroke.modifiers;
        // Ctrl alone acts on the lead where Cmd is not the command key.
        let lead_only = multiple && !mac && modifiers.control && !modifiers.shift;
        let step = if lead_only {
            Step::Lead
        } else if multiple && modifiers.shift {
            Step::Extend
        } else {
            Step::Replace
        };
        let row = |flat: usize| match &rows[flat] {
            VisibleRow::Item {
                item, parent_id, ..
            } => (item, parent_id),
            _ => unreachable!("only items are selectable"),
        };
        let flat = match key.as_str() {
            "up" => match current {
                None => first,
                Some(flat) => match rows.selectable(0..flat).next_back() {
                    Some(previous) => previous,
                    None => return self.step_past_edge(step),
                },
            },
            "down" => match current {
                None => first,
                Some(flat) => match rows.selectable(flat + 1..rows.len()).next() {
                    Some(next) => next,
                    None => {
                        return self
                            .wait_for_more(flat)
                            .or_else(|| self.step_past_edge(step));
                    }
                },
            },
            "home" => first,
            "end" => rows
                .selectable(first..rows.len())
                .next_back()
                .unwrap_or(first),
            "left" => {
                let (item, parent) = row(current?);
                let mut effects = Vec::new();
                if let Some(collapsed) = self.collapse(&item.id) {
                    effects.extend(collapsed);
                    self.refresh_search(true);
                } else if let Some(parent) = parent.as_deref()
                    && self.item(parent).is_some_and(|item| item.selectable)
                {
                    effects.extend(self.select(Some(parent.to_owned())));
                }
                return Some(effects);
            }
            "right" => {
                // With no row cursor, enter the frame's own actions.
                if let Some((item, _)) = current.map(row)
                    && item.collapsible_state != TreeCollapsibleState::None
                {
                    return Some(self.toggle_expanded(&item.id));
                }
                self.enter_action_focus();
                return Some(Vec::new());
            }
            "enter" => {
                let id = match self.selection().ids.as_slice() {
                    [] => row(current.unwrap_or(first)).0.id.clone(),
                    [id] => id.clone(),
                    _ => return Some(Vec::from_iter(self.open_selected())),
                };
                return Some(self.activate(&id, TreeGesture::Enter));
            }
            "a" if multiple
                && !modifiers.shift
                && !modifiers.alt
                && modifiers.platform == mac
                && modifiers.control != mac =>
            {
                self.action_focus = None;
                self.search = None;
                return Some(Vec::from_iter(self.select_all()));
            }
            "space" if lead_only => {
                let id = &row(current?).0.id;
                return Some(Vec::from_iter(self.toggle_selected(id)));
            }
            _ => return None,
        };
        let id = &row(flat).0.id;
        let mut effects = Vec::from_iter(match step {
            Step::Replace => self.select(Some(id.clone())),
            Step::Extend => self.select_range(id),
            Step::Lead => self.move_lead(id),
        });
        self.action_focus = None;
        effects.push(TreeEffect::Scroll(flat));
        Some(effects)
    }

    /// What an arrow does at the first or last row: it belongs to the tree's
    /// parent, unless it acts on the selected rows.
    fn step_past_edge(&mut self, step: Step) -> Option<Vec<TreeEffect>> {
        match step {
            Step::Replace if self.selection().ids.len() > 1 => {
                let lead = self.lead().map(str::to_owned);
                Some(Vec::from_iter(self.select(lead)))
            }
            Step::Replace => None,
            Step::Extend | Step::Lead => Some(Vec::new()),
        }
    }

    /// What Down does on the last selectable row, `flat`: it stays in the
    /// tree when more rows are to come after it, retrying the ones that
    /// failed.
    fn wait_for_more(&mut self, flat: usize) -> Option<Vec<TreeEffect>> {
        let rows = self.rows();
        let mut effects = None;
        for row in &rows[flat + 1..] {
            if let VisibleRow::End { parent_id, .. } = row
                && self.has_more(parent_id)
            {
                effects
                    .get_or_insert_with(Vec::new)
                    .extend(self.retry(parent_id));
            }
        }
        effects
    }

    /// Select the first selectable row, or the last when `last`, as arrows
    /// entering the tree from a neighbor do; none when no row can take the
    /// selection.
    pub fn select_edge(&mut self, last: bool) -> Option<Vec<TreeEffect>> {
        let rows = self.rows();
        let mut found = rows.selectable(0..rows.len());
        let flat = if last {
            found.next_back()
        } else {
            found.next()
        }?;
        let mut effects = Vec::from_iter(self.select(rows.item(flat).map(|item| item.id.clone())));
        self.action_focus = None;
        self.search = None;
        effects.push(TreeEffect::Scroll(flat));
        Some(effects)
    }

    /// Select no row, as when arrows leave the tree for a neighbor.
    pub fn clear_selection(&mut self) -> Option<TreeEffect> {
        let effect = self.select(None);
        self.action_focus = None;
        self.search = None;
        effect
    }
}

/// The action of `item` that runs `command` and takes several rows.
fn multiple_action<'a>(item: &'a TreeItem, command: &str) -> Option<&'a TreeAction> {
    item.actions
        .iter()
        .find(|action| action.multiple && action.command == command)
}

/// What a navigation key does with the row it moves to.
#[derive(Clone, Copy)]
enum Step {
    /// Select it alone.
    Replace,
    /// Select the range from the anchor to it.
    Extend,
    /// Only move the keyboard there.
    Lead,
}

/// What action mode did with a key.
enum ActionKey {
    Claimed(Vec<TreeEffect>),
    Unclaimed,
}
