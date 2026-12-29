//! Keeping the list of a tree in step with the rows it shows.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::{ListOffset, Pixels, px};
use knot_model::tree::{Rows, VisibleRow};

use super::TreeView;

impl TreeView {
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
}
