//! The flat rows a tree shows, and keeping its list in step with them.

use std::collections::{HashMap, HashSet};
use std::ops::{Deref, Range};
use std::rc::Rc;

use gpui::{ListOffset, Pixels, SharedString, px};

use super::edit::{EditTarget, TreeEdit};
use super::{TreeCollapsibleState, TreeGroupStyle, TreeItem, TreeItemKind, TreeView};

#[derive(Clone, PartialEq)]
pub(super) enum VisibleRow {
    Item {
        item: Rc<TreeItem>,
        parent_id: Option<String>,
        depth: usize,
        /// Whether the row keeps a slot for the expand arrow, which lines
        /// it up with siblings that can expand.
        arrow_slot: bool,
    },
    /// The new row an edit is typing, first among its parent's children.
    Draft {
        icon: Option<knot_protocol::IconRef>,
        depth: usize,
    },
    /// What is wrong with the text of an edit, under its row.
    EditMessage { message: SharedString, depth: usize },
    /// The end of a parent's children that are loading, failed to load, or
    /// have more to load.
    End {
        parent_id: Option<String>,
        depth: usize,
        /// Why the last request failed.
        error: Option<SharedString>,
    },
}

impl VisibleRow {
    /// Whether `other` is the same row, whatever it shows now.
    fn is_same(&self, other: &Self) -> bool {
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
pub(super) struct Rows {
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
    pub(super) fn item(&self, index: usize) -> Option<&Rc<TreeItem>> {
        match self.rows.get(index)? {
            VisibleRow::Item { item, .. } => Some(item),
            _ => None,
        }
    }

    /// The items among the rows, with their indexes.
    pub(super) fn items(&self) -> impl Iterator<Item = (usize, &Rc<TreeItem>)> {
        (0..self.rows.len()).filter_map(|index| Some((index, self.item(index)?)))
    }

    /// The index of the row of item `id`.
    pub(super) fn position(&self, id: &str) -> Option<usize> {
        self.items()
            .find(|(_, item)| item.id == id)
            .map(|(index, _)| index)
    }

    /// The indexes in `range` of rows the selection can move to.
    pub(super) fn selectable(&self, range: Range<usize>) -> impl DoubleEndedIterator<Item = usize> {
        range.filter(|index| self.item(*index).is_some_and(|item| item.selectable))
    }

    /// The end rows in `range` whose next page can load, with their parents.
    pub(super) fn pages_within(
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
fn failure_text(error: &str, paging: bool) -> SharedString {
    let reason = error.lines().next().unwrap_or_default();
    let reason = reason.strip_prefix("Error: ").unwrap_or(reason);
    let failure = if paging {
        "Couldn't load more"
    } else {
        "Couldn't load"
    };
    format!("{failure}: {reason}").into()
}

impl TreeView {
    /// Forget the flattened rows, after a change to something they show: the
    /// loaded children, the expanded rows, or the edit.
    pub(super) fn rows_changed(&mut self) {
        *self.rows.get_mut() = None;
    }

    /// The rows the tree shows, before scrolling.
    pub(super) fn visible_rows(&self) -> Rc<Rows> {
        self.rows
            .borrow_mut()
            .get_or_insert_with(|| {
                let mut rows = Rows::default();
                self.append_children(None, 0, true, &mut HashSet::new(), &mut rows);
                Rc::new(rows)
            })
            .clone()
    }

    /// Bring the list in step with `rows` in a window whose rem is
    /// `rem_size`. Only the rows that changed are measured again, and the
    /// scroll position stays on the row it was on.
    pub(super) fn sync_list(&mut self, rows: &Rc<Rows>, rem_size: Pixels) {
        if self.measured_rem != rem_size {
            self.measured_rem = rem_size;
            self.list.remeasure();
        }
        if Rc::ptr_eq(&self.listed, rows) {
            return;
        }
        let old = std::mem::replace(&mut self.listed, rows.clone());
        let same = |(old, new): &(&VisibleRow, &VisibleRow)| old.is_same(new);
        let head = old.iter().zip(rows.iter()).take_while(same).count();
        let tail = old[head..]
            .iter()
            .rev()
            .zip(rows[head..].iter().rev())
            .take_while(same)
            .count();
        let (old_end, new_end) = (old.len() - tail, rows.len() - tail);
        if head < old_end || head < new_end {
            let top = self.list.logical_scroll_top();
            self.list.splice(head..old_end, new_end - head);
            if top.item_ix == 0 && top.offset_in_item == px(0.) {
                // A tree at its top shows the rows that arrive there.
                self.list.scroll_to(top);
            } else if (head..old_end).contains(&top.item_ix) {
                self.keep_scroll(&old, rows, top, old_end, head..new_end);
            }
        }
        self.remeasure_changed(&old, rows, 0, 0..head);
        self.remeasure_changed(&old, rows, old_end, new_end..rows.len());
    }

    /// Scroll back to the row that was at `top` among the `old` rows, or to
    /// the first one after it, up to `old_end`, that is still in the
    /// `replaced` range of `rows`.
    fn keep_scroll(
        &self,
        old: &Rows,
        rows: &Rows,
        top: ListOffset,
        old_end: usize,
        replaced: Range<usize>,
    ) {
        let places = replaced
            .filter_map(|index| Some((rows.item(index)?.id.as_str(), index)))
            .collect::<HashMap<_, _>>();
        let kept = (top.item_ix..old_end)
            .find_map(|index| Some((index, *places.get(old.item(index)?.id.as_str())?)));
        if let Some((index, item_ix)) = kept {
            self.list.scroll_to(ListOffset {
                item_ix,
                offset_in_item: if index == top.item_ix {
                    top.offset_in_item
                } else {
                    px(0.)
                },
            });
        }
    }

    /// Measure again the rows of `range` that differ from the same `old`
    /// rows, which start at `old_start`. The first row of a tree has no room
    /// above it, so a row that starts or stops being first differs too.
    fn remeasure_changed(&self, old: &Rows, rows: &Rows, old_start: usize, range: Range<usize>) {
        let mut changed: Option<Range<usize>> = None;
        for index in range.clone() {
            let before = old_start + index - range.start;
            if old[before] == rows[index] && (before == 0) == (index == 0) {
                continue;
            }
            match &mut changed {
                Some(run) if run.end == index => run.end += 1,
                _ => {
                    if let Some(run) = changed.replace(index..index + 1) {
                        self.list.remeasure_items(run);
                    }
                }
            }
        }
        if let Some(run) = changed {
            self.list.remeasure_items(run);
        }
    }

    fn append_children(
        &self,
        parent_id: Option<&str>,
        depth: usize,
        top_level: bool,
        visited: &mut HashSet<String>,
        rows: &mut Rows,
    ) {
        let key = parent_id.map(str::to_owned);
        let Some(state) = self.children.get(&key) else {
            return;
        };
        if let Some(TreeEdit {
            target: EditTarget::New { parent, icon },
            message,
            ..
        }) = &self.edit
            && parent_id == Some(parent.as_str())
        {
            rows.rows.push(VisibleRow::Draft {
                icon: icon.clone(),
                depth,
            });
            if let Some(message) = message {
                rows.rows.push(VisibleRow::EditMessage {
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
            rows.rows.push(VisibleRow::Item {
                item: item.clone(),
                parent_id: key.clone(),
                depth,
                arrow_slot,
            });
            if let Some(TreeEdit {
                target: EditTarget::Label(id),
                message: Some(message),
                ..
            }) = &self.edit
                && *id == item.id
            {
                rows.rows.push(VisibleRow::EditMessage {
                    message: message.clone(),
                    depth,
                });
            }
            // A caps group's rows line up with its title, which stands
            // apart by its look; a bold title's rows nest under it as a
            // folder's do. A collapsible title hides them while collapsed.
            if item.kind == TreeItemKind::Group {
                if item.collapsible_state == TreeCollapsibleState::None
                    || self.expanded.contains(&item.id)
                {
                    match item.group_style {
                        TreeGroupStyle::Caps => {
                            self.append_children(Some(&item.id), depth, true, visited, rows)
                        }
                        TreeGroupStyle::Bold => {
                            self.append_children(Some(&item.id), depth + 1, false, visited, rows)
                        }
                    }
                }
            } else if self.expanded.contains(&item.id) {
                self.append_children(Some(&item.id), depth + 1, false, visited, rows);
            }
        }
        if state.more && !state.loading && state.error.is_none() {
            rows.pages.push((rows.rows.len(), key.clone()));
        }
        if state.loading || state.more || state.error.is_some() {
            rows.rows.push(VisibleRow::End {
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
}
