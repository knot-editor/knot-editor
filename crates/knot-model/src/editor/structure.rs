//! Expand Selection and Shrink Selection over the syntax tree. Expanding
//! remembers the selection it replaced, so shrinking returns through them.
//! The stack holds while the text and the selection stay what the last
//! expansion or shrink left; an edit or any other selection change drops it.

use super::*;

/// The selections expansions replaced, outermost last, valid while the
/// buffer's revision and the selected range stay the same.
pub struct Expansions {
    revision: u64,
    current: Range<usize>,
    /// Each replaced selection's anchor and caret.
    previous: Vec<(usize, usize)>,
}

impl EditorState {
    /// Select the smallest syntax node larger than the selection that holds
    /// it. Nothing changes where there is none.
    pub(crate) fn expand_selection(&mut self, buffer: &mut BufferModel) {
        let state = self.history_view_state(buffer);
        let range = state.anchor.min(state.caret)..state.anchor.max(state.caret);
        let Some(target) = buffer.expanded_selection(range.clone()) else {
            return;
        };
        let mut previous = self
            .live_expansions(buffer, &range)
            .map(|expansions| expansions.previous)
            .unwrap_or_default();
        previous.push((state.anchor, state.caret));
        self.set_selection(target.start, target.end, Reveal::Nearest, buffer);
        self.expansions = Some(Expansions {
            revision: buffer.revision(),
            current: target,
            previous,
        });
    }

    /// Return to the selection the last expansion replaced. Nothing changes
    /// without one.
    pub(crate) fn shrink_selection(&mut self, buffer: &mut BufferModel) {
        let state = self.history_view_state(buffer);
        let range = state.anchor.min(state.caret)..state.anchor.max(state.caret);
        let Some(mut expansions) = self.live_expansions(buffer, &range) else {
            return;
        };
        let Some((anchor, caret)) = expansions.previous.pop() else {
            return;
        };
        self.set_selection(anchor, caret, Reveal::Nearest, buffer);
        if !expansions.previous.is_empty() {
            expansions.current = anchor.min(caret)..anchor.max(caret);
            self.expansions = Some(expansions);
        }
    }

    /// The expansions, taken, when they still describe the text and the
    /// selected `range`.
    fn live_expansions(
        &mut self,
        buffer: &BufferModel,
        range: &Range<usize>,
    ) -> Option<Expansions> {
        self.expansions.take().filter(|expansions| {
            expansions.revision == buffer.revision() && expansions.current == *range
        })
    }
}
