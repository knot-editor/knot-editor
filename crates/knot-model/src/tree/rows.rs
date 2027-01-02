//! The flat rows a tree shows.

use std::collections::HashSet;
use std::ops::{Deref, Range};
use std::rc::Rc;

use knot_protocol::{IconRef, TreeCollapsibleState, TreeGroupStyle, TreeItem, TreeItemKind};

use super::{EditTarget, RowEdit, TreeState};

#[derive(Clone, PartialEq)]
pub enum VisibleRow {
    Item {
        item: Rc<TreeItem>,
        parent_id: Option<String>,
        depth: usize,
        /// Whether the row keeps a slot for the expand arrow, which lines
        /// it up with siblings that can expand.
        arrow_slot: bool,
    },
    /// The new row an edit is typing, first among its parent's children.
    Draft { icon: Option<IconRef>, depth: usize },
    /// What is wrong with the text of an edit, under its row.
    EditMessage { message: String, depth: usize },
    /// The end of a parent's children that are loading for the first time,
    /// failed to load, or have more to load.
    End {
        parent_id: Option<String>,
        depth: usize,
        /// Why the last request failed.
        error: Option<String>,
    },
}

impl VisibleRow {
    /// Whether `other` is the same row, whatever it shows now.
    pub fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Item { item: a, .. }, Self::Item { item: b, .. }) => a.id == b.id,
            (Self::Draft { .. }, Self::Draft { .. })
            | (Self::EditMessage { .. }, Self::EditMessage { .. }) => true,
            (Self::End { parent_id: a, .. }, Self::End { parent_id: b, .. }) => a == b,
            _ => false,
        }
    }
}

/// The rows of a tree in display order.
#[derive(Default)]
pub struct Rows {
    rows: Vec<VisibleRow>,
    /// The end rows whose next page can load, with their parents.
    pages: Vec<(usize, Option<String>)>,
}

impl Deref for Rows {
    type Target = [VisibleRow];

    fn deref(&self) -> &[VisibleRow] {
        &self.rows
    }
}

impl Rows {
    /// The rows `tree` shows.
    pub(super) fn flatten(tree: &TreeState) -> Self {
        let mut rows = Self::default();
        rows.append_children(tree, None, 0, true, &mut HashSet::new());
        rows
    }

    fn append_children(
        &mut self,
        tree: &TreeState,
        parent_id: Option<&str>,
        depth: usize,
        top_level: bool,
        visited: &mut HashSet<String>,
    ) {
        let key = parent_id.map(str::to_owned);
        let Some(state) = tree.children.get(&key) else {
            return;
        };
        if let Some(RowEdit {
            target: EditTarget::New { parent, icon },
            message,
            ..
        }) = &tree.edit
            && parent_id == Some(parent.as_str())
        {
            self.rows.push(VisibleRow::Draft {
                icon: icon.clone(),
                depth,
            });
            if let Some(message) = message {
                self.rows.push(VisibleRow::EditMessage {
                    message: message.clone(),
                    depth,
                });
            }
        }
        // Top-level rows start at the left edge, under a group's title,
        // unless a sibling has an arrow to line up with; nested rows keep
        // the slot so they line up with their parent's icon.
        let arrow_slot = !top_level
            || state.items.iter().any(|item| {
                item.kind != TreeItemKind::Group
                    && item.collapsible_state != TreeCollapsibleState::None
            });
        for item in &state.items {
            if !visited.insert(item.id.clone()) {
                continue;
            }
            self.rows.push(VisibleRow::Item {
                item: item.clone(),
                parent_id: key.clone(),
                depth,
                arrow_slot,
            });
            if let Some(RowEdit {
                target: EditTarget::Label(id),
                message: Some(message),
                ..
            }) = &tree.edit
                && *id == item.id
            {
                self.rows.push(VisibleRow::EditMessage {
                    message: message.clone(),
                    depth,
                });
            }
            // A caps group's rows line up with its title, which stands
            // apart by its look; a bold title's rows nest under it as a
            // folder's do. A collapsible title hides them while collapsed.
            if item.kind == TreeItemKind::Group {
                if item.collapsible_state == TreeCollapsibleState::None
                    || tree.expanded.contains(&item.id)
                {
                    match item.group_style {
                        TreeGroupStyle::Caps => {
                            self.append_children(tree, Some(&item.id), depth, true, visited)
                        }
                        TreeGroupStyle::Bold => {
                            self.append_children(tree, Some(&item.id), depth + 1, false, visited)
                        }
                    }
                }
            } else if tree.expanded.contains(&item.id) {
                self.append_children(tree, Some(&item.id), depth + 1, false, visited);
            }
        }
        if state.more && !state.loading && state.error.is_none() {
            self.pages.push((self.rows.len(), key.clone()));
        }
        // Loading again what is already shown adds no row, which would shift
        // the ones below for a moment.
        if (state.loading && !state.loaded) || state.more || state.error.is_some() {
            self.rows.push(VisibleRow::End {
                parent_id: key,
                depth,
                error: state
                    .error
                    .as_ref()
                    .filter(|_| !state.loading)
                    .map(|error| failure_text(error, state.paging)),
            });
        }
    }

    pub fn item(&self, index: usize) -> Option<&Rc<TreeItem>> {
        match self.rows.get(index)? {
            VisibleRow::Item { item, .. } => Some(item),
            _ => None,
        }
    }

    /// The items among the rows, with their indexes.
    pub fn items(&self) -> impl Iterator<Item = (usize, &Rc<TreeItem>)> {
        (0..self.rows.len()).filter_map(|index| Some((index, self.item(index)?)))
    }

    /// The index of the row of item `id`.
    pub fn position(&self, id: &str) -> Option<usize> {
        self.items()
            .find(|(_, item)| item.id == id)
            .map(|(index, _)| index)
    }

    /// The indexes in `range` of rows the selection can move to.
    pub fn selectable(&self, range: Range<usize>) -> impl DoubleEndedIterator<Item = usize> {
        range.filter(|index| self.item(*index).is_some_and(|item| item.selectable))
    }

    /// The end rows in `range` whose next page can load, with their parents.
    pub fn pages_within(
        &self,
        range: Range<usize>,
    ) -> impl Iterator<Item = &(usize, Option<String>)> {
        self.pages
            .iter()
            .filter(move |(index, _)| range.contains(index))
    }
}

/// What a row says of children that failed to load with `error`, which may
/// come with its stack: the first line alone, without its `Error:` prefix.
fn failure_text(error: &str, paging: bool) -> String {
    let reason = error.lines().next().unwrap_or_default();
    let reason = reason.strip_prefix("Error: ").unwrap_or(reason);
    let failure = if paging {
        "Couldn't load more"
    } else {
        "Couldn't load"
    };
    format!("{failure}: {reason}")
}
