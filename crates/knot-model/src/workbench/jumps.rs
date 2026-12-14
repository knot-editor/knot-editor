//! A window's history of the positions jumps left from, across documents.
//!
//! As in Vim, recording appends at the end wherever Back had stepped to, an
//! earlier entry at the same place is dropped so the list never holds one
//! place twice, and the oldest entry goes past [`LIMIT`]. Entries are opaque:
//! the caller says where each one is now through a key (a document and line),
//! or `None` once its text is gone, so the rules need no buffer.

use super::DocumentId;
use crate::resource::ResourceUri;

/// How many entries a history keeps; recording more drops the oldest.
pub const LIMIT: usize = 100;

/// How many lines a caret move must exceed to record the position it left.
pub const LARGE_MOVE_LINES: usize = 10;

/// Whether a caret move from `from` to `to` (zero-based lines) is large
/// enough to record.
pub fn is_large_move(from: usize, to: usize) -> bool {
    from.abs_diff(to) > LARGE_MOVE_LINES
}

/// The result of a step: the entry to go to, if the history holds one that
/// far, and the entries no longer held.
#[derive(Debug, Eq, PartialEq)]
pub struct Step<T> {
    pub target: Option<T>,
    pub removed: Vec<T>,
}

#[derive(Clone, Debug)]
pub struct JumpHistory<T> {
    entries: Vec<T>,
    /// The entry Back and Forward count from; the length while no step back
    /// is in progress.
    index: usize,
}

impl<T> Default for JumpHistory<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            index: 0,
        }
    }
}

impl<T: Clone> JumpHistory<T> {
    pub fn entries(&self) -> &[T] {
        &self.entries
    }

    pub fn index(&self) -> usize {
        self.index
    }

    /// Records a jump from `entry`, at `key`, and ends any step back. Returns
    /// the entries no longer held: ones whose text is gone, the earlier one
    /// at the same key, and the oldest past the limit.
    pub fn record<K: Eq>(
        &mut self,
        entry: T,
        key: K,
        mut key_of: impl FnMut(&T) -> Option<K>,
    ) -> Vec<T> {
        let mut removed = self.remove(|other| key_of(other).is_none_or(|at| at == key));
        self.entries.push(entry);
        if self.entries.len() > LIMIT {
            removed.extend(self.entries.drain(..self.entries.len() - LIMIT));
        }
        self.index = self.entries.len();
        removed
    }

    /// Steps `count` entries back (negative) or forward and returns the entry
    /// to go to. Stepping back from the end first records `current`, an entry
    /// and its key, so Forward comes back to it; otherwise `current` is
    /// returned among the removed entries.
    pub fn step<K: Eq>(
        &mut self,
        count: isize,
        current: Option<(T, K)>,
        mut key_of: impl FnMut(&T) -> Option<K>,
    ) -> Step<T> {
        let mut removed = self.remove(|entry| key_of(entry).is_none());
        let outside = |history: &Self| {
            let to = history.index as isize + count;
            to < 0 || to >= history.entries.len() as isize
        };
        if count == 0 || outside(self) {
            removed.extend(current.map(|(entry, _)| entry));
            return Step {
                target: None,
                removed,
            };
        }
        match current {
            Some((entry, key)) if self.index == self.entries.len() => {
                removed.extend(self.record(entry, key, key_of));
                self.index -= 1;
                if (self.index as isize + count) < 0 {
                    return Step {
                        target: None,
                        removed,
                    };
                }
            }
            current => removed.extend(current.map(|(entry, _)| entry)),
        }
        self.index = (self.index as isize + count) as usize;
        Step {
            target: Some(self.entries[self.index].clone()),
            removed,
        }
    }

    /// Replaces each entry with what `map` returns for it, dropping the ones
    /// it maps to `None` and keeping the index on the same entry.
    pub fn retain_map(&mut self, mut map: impl FnMut(T) -> Option<T>) {
        let mut kept = Vec::with_capacity(self.entries.len());
        let mut index = self.index;
        for (at, entry) in std::mem::take(&mut self.entries).into_iter().enumerate() {
            match map(entry) {
                Some(entry) => kept.push(entry),
                None if at < self.index => index -= 1,
                None => {}
            }
        }
        self.entries = kept;
        self.index = index;
    }

    /// Removes the entries `drop` matches, keeping the index on the same entry.
    fn remove(&mut self, mut drop: impl FnMut(&T) -> bool) -> Vec<T> {
        let mut removed = Vec::new();
        for at in (0..self.entries.len()).rev() {
            if !drop(&self.entries[at]) {
                continue;
            }
            removed.push(self.entries.remove(at));
            if at < self.index {
                self.index -= 1;
            }
        }
        removed
    }
}

/// A recorded position: an anchor in an open document, or a file position
/// once its document closed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum JumpEntry<A> {
    Open {
        document: DocumentId,
        anchor: A,
    },
    Closed {
        uri: ResourceUri,
        line: usize,
        column: usize,
    },
}

impl<A: Clone> JumpHistory<JumpEntry<A>> {
    /// Converts the entries of `document`, which is closing, to positions in
    /// its file `uri`: `locate` gives each anchor's line and column, or
    /// `None` once its text is gone. Without a file, its entries are dropped.
    pub fn close_document(
        &mut self,
        document: DocumentId,
        uri: Option<&ResourceUri>,
        mut locate: impl FnMut(&A) -> Option<(usize, usize)>,
    ) {
        self.retain_map(|entry| match entry {
            JumpEntry::Open {
                document: open,
                anchor,
            } if open == document => {
                let (line, column) = locate(&anchor)?;
                Some(JumpEntry::Closed {
                    uri: uri?.clone(),
                    line,
                    column,
                })
            }
            entry => Some(entry),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Entries are names whose line the test's `lines` map gives.
    fn line_of<'a>(lines: &'a [(&'a str, usize)]) -> impl FnMut(&&str) -> Option<usize> + 'a {
        |entry| {
            lines
                .iter()
                .find(|(name, _)| name == entry)
                .map(|(_, line)| *line)
        }
    }

    fn history(entries: &[(&'static str, usize)]) -> JumpHistory<&'static str> {
        let mut history = JumpHistory::default();
        for (entry, line) in entries {
            history.record(*entry, *line, line_of(entries));
        }
        history
    }

    #[test]
    fn large_moves_exceed_ten_lines() {
        assert!(!is_large_move(5, 15));
        assert!(is_large_move(5, 16));
        assert!(is_large_move(16, 5));
    }

    #[test]
    fn recording_drops_the_earlier_entry_at_the_same_key() {
        let lines = [("a", 1), ("b", 5), ("c", 1)];
        let mut history = history(&lines[..2]);
        let removed = history.record("c", 1, line_of(&lines));
        assert_eq!(removed, vec!["a"]);
        assert_eq!(history.entries(), ["b", "c"]);
        assert_eq!(history.index(), 2);
    }

    #[test]
    fn recording_drops_entries_whose_text_is_gone() {
        let mut history = history(&[("a", 1), ("b", 2)]);
        let removed = history.record("c", 3, line_of(&[("b", 2)]));
        assert_eq!(removed, vec!["a"]);
        assert_eq!(history.entries(), ["b", "c"]);
    }

    #[test]
    fn recording_past_the_limit_drops_the_oldest() {
        let mut history = JumpHistory::default();
        for line in 0..=LIMIT {
            history.record(line, line, |entry| Some(*entry));
        }
        assert_eq!(history.entries().len(), LIMIT);
        assert_eq!(history.entries()[0], 1);
    }

    #[test]
    fn stepping_back_from_the_end_records_the_current_position() {
        let lines = [("a", 1), ("b", 2), ("here", 9)];
        let mut history = history(&lines[..2]);
        let step = history.step(-1, Some(("here", 9)), line_of(&lines));
        assert_eq!(step.target, Some("b"));
        assert!(step.removed.is_empty());
        assert_eq!(history.entries(), ["a", "b", "here"]);

        let step = history.step(1, Some(("b2", 2)), line_of(&lines));
        assert_eq!(step.target, Some("here"));
        assert_eq!(step.removed, vec!["b2"]);
    }

    #[test]
    fn stepping_back_from_the_end_on_the_last_entry_line_replaces_it() {
        let lines = [("a", 1), ("b", 2), ("here", 2)];
        let mut history = history(&lines[..2]);
        let step = history.step(-1, Some(("here", 2)), line_of(&lines));
        assert_eq!(step.target, Some("a"));
        assert_eq!(step.removed, vec!["b"]);
        assert_eq!(history.entries(), ["a", "here"]);
    }

    #[test]
    fn stepping_back_without_a_current_position_records_nothing() {
        let lines = [("a", 1), ("b", 2)];
        let mut history = history(&lines);
        let step = history.step(-1, None, line_of(&lines));
        assert_eq!(step.target, Some("b"));
        assert_eq!(history.entries(), ["a", "b"]);
        assert_eq!(history.index(), 1);
    }

    #[test]
    fn a_count_steps_several_entries() {
        let lines = [("a", 1), ("b", 2), ("c", 3), ("here", 9)];
        let mut history = history(&lines[..3]);
        assert_eq!(
            history.step(-3, Some(("here", 9)), line_of(&lines)).target,
            Some("a")
        );
        assert_eq!(
            history.step(2, Some(("a", 1)), line_of(&lines)).target,
            Some("c")
        );
    }

    #[test]
    fn a_step_past_either_end_goes_nowhere() {
        let lines = [("a", 1), ("here", 9)];
        let mut history = history(&lines[..1]);
        let step = history.step(1, Some(("here", 9)), line_of(&lines));
        assert_eq!(step.target, None);
        assert_eq!(step.removed, vec!["here"]);
        let step = history.step(-2, Some(("here", 9)), line_of(&lines));
        assert_eq!(step.target, None);
        assert_eq!(history.entries(), ["a"]);
        assert_eq!(history.index(), 1);
    }

    #[test]
    fn recording_after_stepping_back_appends_at_the_end() {
        let lines = [("a", 1), ("b", 2), ("here", 9), ("new", 4)];
        let mut history = history(&lines[..2]);
        history.step(-2, Some(("here", 9)), line_of(&lines));
        assert_eq!(history.index(), 0);
        history.record("new", 4, line_of(&lines));
        assert_eq!(history.entries(), ["a", "b", "here", "new"]);
        assert_eq!(history.index(), 4);
    }

    #[test]
    fn a_step_skips_entries_whose_text_is_gone() {
        let mut history = history(&[("a", 1), ("b", 2)]);
        let step = history.step(-1, Some(("here", 9)), line_of(&[("a", 1), ("here", 9)]));
        assert_eq!(step.target, Some("a"));
        assert_eq!(step.removed, vec!["b"]);
    }

    #[test]
    fn retain_map_keeps_the_index_on_the_same_entry() {
        let lines = [("a", 1), ("b", 2), ("c", 3), ("here", 9)];
        let mut history = history(&lines[..3]);
        history.step(-1, Some(("here", 9)), line_of(&lines));
        assert_eq!(history.index(), 2);
        history.retain_map(|entry| (entry != "a").then_some(entry));
        assert_eq!(history.entries(), ["b", "c", "here"]);
        assert_eq!(history.index(), 1);
    }

    /// Open entries keyed by their anchor, as if each sat on its own line.
    fn anchor_of(entry: &JumpEntry<u32>) -> Option<u32> {
        match entry {
            JumpEntry::Open { anchor, .. } => Some(*anchor),
            JumpEntry::Closed { .. } => None,
        }
    }

    #[test]
    fn closing_a_document_converts_its_entries_to_file_positions() {
        let open = DocumentId::new(1);
        let other = DocumentId::new(2);
        let uri = ResourceUri::parse("file:///a.txt").unwrap();
        let mut history = JumpHistory::default();
        for (document, anchor) in [(open, 1), (other, 2), (open, 3)] {
            history.record(JumpEntry::Open { document, anchor }, anchor, anchor_of);
        }
        // Anchor 3's text was deleted.
        history.close_document(open, Some(&uri), |anchor| (*anchor == 1).then_some((4, 2)));
        assert_eq!(
            history.entries(),
            [
                JumpEntry::Closed {
                    uri,
                    line: 4,
                    column: 2
                },
                JumpEntry::Open {
                    document: other,
                    anchor: 2
                },
            ]
        );
    }

    #[test]
    fn closing_a_fileless_document_drops_its_entries() {
        let open = DocumentId::new(1);
        let other = DocumentId::new(2);
        let mut history = JumpHistory::default();
        for (document, anchor) in [(open, 1), (other, 2)] {
            history.record(JumpEntry::Open { document, anchor }, anchor, anchor_of);
        }
        history.close_document(open, None, |_| Some((0, 0)));
        assert_eq!(
            history.entries(),
            [JumpEntry::Open {
                document: other,
                anchor: 2
            }]
        );
        assert_eq!(history.index(), 1);
    }
}
