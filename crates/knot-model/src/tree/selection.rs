//! Which rows of a tree are selected, and the transitions between selections.
//!
//! A selected row is either visible or missing: a refresh that leaves a row
//! out keeps it, so that it is selected again when it comes back, while
//! collapsing a folder deselects the rows it hides. Missing and unselectable
//! rows are never reported.

use std::collections::HashSet;

use knot_protocol::{
    TreeCollapsibleState, TreeItem, TreeItemKind,
    declarations::{HostArguments, HostSuccess},
};

use super::{Rows, TreeEffect, TreeState};

/// How many rows of a tree can be selected at once.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, HostArguments)]
pub enum SelectionMode {
    #[default]
    Multiple,
    /// At most one: every transition selects its row alone.
    Single,
}

/// What is selected in a tree, as its provider is told.
#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize, HostSuccess)]
pub struct TreeSelection {
    /// The row the keyboard is on, which may not be selected itself.
    pub lead: Option<String>,
    /// The selected rows, in display order.
    pub ids: Vec<String>,
}

#[derive(Default)]
pub(super) struct Selection {
    pub(super) mode: SelectionMode,
    rows: HashSet<String>,
    lead: Option<String>,
    /// Where a range starts.
    anchor: Option<String>,
    reported: TreeSelection,
}

impl Selection {
    /// Forget every row, without reporting it.
    pub(super) fn reset(&mut self) {
        *self = Self {
            mode: self.mode,
            ..Self::default()
        };
    }
}

impl TreeState {
    pub fn set_selection_mode(&mut self, mode: SelectionMode) {
        self.selection.mode = mode;
    }

    pub fn selection_mode(&self) -> SelectionMode {
        self.selection.mode
    }

    /// The row the keyboard is on, even while a refresh leaves it out.
    pub fn lead(&self) -> Option<&str> {
        self.selection.lead.as_deref()
    }

    /// The selection among the rows the tree shows.
    pub fn selection(&self) -> &TreeSelection {
        &self.selection.reported
    }

    /// Whether the row of `item`, which the tree shows, is selected.
    pub fn is_selected(&self, item: &TreeItem) -> bool {
        item.selectable && self.selection.rows.contains(&item.id)
    }

    /// Whether several of the rows the tree shows are selected.
    pub fn several_selected(&self) -> bool {
        self.selection.reported.ids.len() > 1
    }

    /// Select row `id` alone, or none.
    pub fn select(&mut self, id: Option<String>) -> Option<TreeEffect> {
        self.selection.rows = id.iter().cloned().collect();
        self.selection.anchor = id.clone();
        self.selection.lead = id;
        self.report_selection()
    }

    /// Select row `id` if it is not selected, otherwise deselect it. The next
    /// range starts there.
    pub fn toggle_selected(&mut self, id: &str) -> Option<TreeEffect> {
        selectable_position(&self.rows(), id)?;
        if self.selection.mode == SelectionMode::Single {
            return self.select(Some(id.to_owned()));
        }
        self.forget_missing();
        if !self.selection.rows.remove(id) {
            self.selection.rows.insert(id.to_owned());
        }
        self.selection.anchor = Some(id.to_owned());
        self.selection.lead = Some(id.to_owned());
        self.report_selection()
    }

    /// Select the rows from the anchor to row `id`, and no others.
    pub fn select_range(&mut self, id: &str) -> Option<TreeEffect> {
        self.extend_to(id, false)
    }

    /// Select the rows from the anchor to row `id` besides the selected ones.
    pub fn add_range(&mut self, id: &str) -> Option<TreeEffect> {
        self.extend_to(id, true)
    }

    fn extend_to(&mut self, id: &str, keep: bool) -> Option<TreeEffect> {
        let rows = self.rows();
        let target = selectable_position(&rows, id)?;
        if self.selection.mode == SelectionMode::Single {
            return self.select(Some(id.to_owned()));
        }
        let start = [&self.selection.anchor, &self.selection.lead]
            .into_iter()
            .flatten()
            .find_map(|id| selectable_position(&rows, id))
            .unwrap_or(target);
        if keep {
            self.forget_missing();
        } else {
            self.selection.rows.clear();
        }
        let range = start.min(target)..start.max(target) + 1;
        self.selection.rows.extend(
            rows.selectable(range)
                .filter_map(|flat| Some(rows.item(flat)?.id.clone())),
        );
        self.selection.anchor = rows.item(start).map(|item| item.id.clone());
        self.selection.lead = Some(id.to_owned());
        self.report_selection()
    }

    /// Move the keyboard to row `id`, leaving the selected rows as they are.
    pub fn move_lead(&mut self, id: &str) -> Option<TreeEffect> {
        selectable_position(&self.rows(), id)?;
        if self.selection.mode == SelectionMode::Single {
            return self.select(Some(id.to_owned()));
        }
        self.selection.lead = Some(id.to_owned());
        self.report_selection()
    }

    /// Select every row the tree shows; nothing in single mode.
    pub fn select_all(&mut self) -> Option<TreeEffect> {
        if self.selection.mode == SelectionMode::Single {
            return None;
        }
        let rows = self.rows();
        let ids = rows
            .selectable(0..rows.len())
            .filter_map(|flat| Some(rows.item(flat)?.id.clone()))
            .collect::<Vec<_>>();
        if self.selection.reported.lead.is_none() {
            self.selection.lead = ids.first().cloned();
        }
        self.selection.rows = ids.into_iter().collect();
        self.report_selection()
    }

    /// Whether every selected row can be dragged, so that one of them drags
    /// them all.
    pub fn selection_draggable(&self) -> bool {
        self.items_of(&self.selection.reported.ids)
            .iter()
            .all(|item| item.draggable)
    }

    /// Start dragging row `id`: the rows that go along, in display order. They
    /// are the selected ones if it is among them; otherwise it goes alone, and
    /// becomes the selection.
    pub fn start_drag(&mut self, id: &str) -> (Vec<&TreeItem>, Option<TreeEffect>) {
        if self.selection.reported.ids.iter().any(|row| row == id) {
            return (self.items_of(&self.selection.reported.ids), None);
        }
        let effect = if selectable_position(&self.rows(), id).is_some() {
            self.select(Some(id.to_owned()))
        } else {
            None
        };
        (self.item(id).into_iter().collect(), effect)
    }

    /// Deselect the rows that collapsed ancestors hide. `collapsed` is the
    /// folder that just collapsed: the keyboard moves there from a row it
    /// hides, and it is selected if no selected row is left.
    pub(super) fn deselect_hidden(&mut self, collapsed: Option<&str>) -> Option<TreeEffect> {
        let selection = &self.selection;
        if selection.rows.is_empty() && selection.lead.is_none() {
            return None;
        }
        let rows = self.rows();
        let visible = rows
            .items()
            .map(|(_, item)| item.id.as_str())
            .collect::<HashSet<_>>();
        let loaded = self.loaded_ids();
        let hidden = |id: &str| loaded.contains(id) && !visible.contains(id);
        let folder = collapsed
            .filter(|id| selectable_position(&rows, id).is_some())
            .map(str::to_owned);
        let mut kept = selection.rows.clone();
        kept.retain(|id| !hidden(id));
        if kept.is_empty() && !selection.rows.is_empty() {
            kept.extend(folder.clone());
        }
        let moved = |id: &Option<String>| match id {
            Some(id) if hidden(id) => folder.clone(),
            id => id.clone(),
        };
        let lead = moved(&selection.lead);
        let anchor = moved(&selection.anchor);
        self.selection.rows = kept;
        self.selection.lead = lead;
        self.selection.anchor = anchor;
        self.report_selection()
    }

    /// Drop the rows a refresh left out, so that adding to a selection never
    /// brings them back.
    fn forget_missing(&mut self) {
        self.selection.rows = self.selection.reported.ids.iter().cloned().collect();
    }

    /// Tell the provider what is selected, unless it was told already.
    fn report_selection(&mut self) -> Option<TreeEffect> {
        let rows = self.rows();
        let selection = TreeSelection {
            lead: self
                .lead()
                .filter(|id| selectable_position(&rows, id).is_some())
                .map(str::to_owned),
            ids: if self.selection.rows.is_empty() {
                Vec::new()
            } else {
                rows.items()
                    .filter(|(_, item)| item.selectable && self.selection.rows.contains(&item.id))
                    .map(|(_, item)| item.id.clone())
                    .collect()
            },
        };
        if self.selection.reported == selection {
            return None;
        }
        self.selection.reported = selection.clone();
        Some(TreeEffect::SelectionChanged {
            provider: self.provider?,
            selection,
        })
    }

    /// The rows that are loaded and whose ancestors all are, expanded or not.
    fn loaded_ids(&self) -> HashSet<&str> {
        let mut ids = HashSet::new();
        let mut parents = vec![None];
        while let Some(parent) = parents.pop() {
            for item in self.children(&parent) {
                if ids.insert(item.id.as_str())
                    && (item.kind == TreeItemKind::Group
                        || item.collapsible_state != TreeCollapsibleState::None)
                {
                    parents.push(Some(item.id.clone()));
                }
            }
        }
        ids
    }
}

/// The index of row `id`, if it is shown and can be selected.
pub(super) fn selectable_position(rows: &Rows, id: &str) -> Option<usize> {
    rows.position(id)
        .filter(|flat| rows.item(*flat).is_some_and(|item| item.selectable))
}
