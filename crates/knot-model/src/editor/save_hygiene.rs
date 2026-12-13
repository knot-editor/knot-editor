//! Save hygiene: trimming trailing whitespace and ending the file with a line
//! terminator, as one undoable edit.

use super::*;

impl EditorState {
    /// Clean the text up for a save as the settings of this editor's document
    /// ask. The line of the cursor keeps its trailing whitespace, so saving
    /// mid-line never eats indentation just typed.
    pub fn clean_up_for_save(&mut self, buffer: &mut BufferModel) {
        self.clean_up(Some(self.cursor_line), buffer);
    }

    /// Clean the text up as [`Self::clean_up_for_save`], trimming every line:
    /// for a document with no editor showing it.
    pub fn clean_up_all_for_save(&mut self, buffer: &mut BufferModel) {
        self.clean_up(None, buffer);
    }

    fn clean_up(&mut self, skip: Option<usize>, buffer: &mut BufferModel) {
        let model = &*buffer;
        let mut edits = match self.settings.trim_trailing_whitespace {
            TrimTrailingWhitespace::Off => Vec::new(),
            TrimTrailingWhitespace::All => trailing_whitespace_edits(model, skip, None),
            TrimTrailingWhitespace::Modified => {
                trailing_whitespace_edits(model, skip, Some(&model.changed_lines()))
            }
        };
        if self.settings.insert_final_newline {
            add_final_newline(model, &mut edits);
        }
        self.commit_cleanup(edits, buffer);
    }

    /// Remove the spaces and tabs that end every line, the cursor's included.
    pub(crate) fn trim_trailing_whitespace(&mut self, buffer: &mut BufferModel) {
        let edits = trailing_whitespace_edits(&*buffer, None, None);
        self.commit_cleanup(edits, buffer);
    }

    /// Commit the cleanup as one undo step, keeping the selection on the same
    /// text. An offset at an insertion stays before it, so a caret at the end
    /// of the text does not move to a new line.
    fn commit_cleanup(&mut self, edits: Vec<(Range<usize>, String)>, buffer: &mut BufferModel) {
        let state = self.history_view_state(&*buffer);
        let (anchor, caret) = (
            map_offset(&edits, state.anchor, true),
            map_offset(&edits, state.caret, true),
        );
        self.commit_edits(edits, anchor, caret, buffer);
    }
}

/// Deletions of the spaces and tabs ending each line except `skip`, limited to
/// the lines in `only` when given.
fn trailing_whitespace_edits(
    model: &BufferModel,
    skip: Option<usize>,
    only: Option<&[Range<usize>]>,
) -> Vec<(Range<usize>, String)> {
    (0..model.line_count())
        .filter(|line| Some(*line) != skip)
        .filter(|line| only.is_none_or(|only| only.iter().any(|range| range.contains(line))))
        .filter_map(|line| {
            let content = content_range(model, line);
            let text = model.read(content.clone());
            let kept = text.trim_end_matches([' ', '\t']).len();
            (kept < text.len()).then(|| (content.start + kept..content.end, String::new()))
        })
        .collect()
}

/// Make `edits` end a non-empty text with the buffer's line terminator, unless
/// the text already ends with one or the edits leave it empty.
fn add_final_newline(model: &BufferModel, edits: &mut Vec<(Range<usize>, String)>) {
    let end = model.len();
    let trims_last = edits.last().is_some_and(|(range, _)| range.end == end);
    let last = line_text(model, model.line_count() - 1);
    let last_empty =
        last.is_empty() || (trims_last && last.trim_end_matches([' ', '\t']).is_empty());
    if end == 0 || last_empty {
        return;
    }
    let ending = model.line_ending().to_owned();
    match edits.last_mut() {
        // The last line's trimmed tail becomes the terminator.
        Some((range, text)) if range.end == end => *text = ending,
        _ => edits.push((end..end, ending)),
    }
}
