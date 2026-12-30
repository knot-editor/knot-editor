//! The annotation lane of one view: runs of lines, each labeled with short
//! text, such as blame. Each extension lifecycle owns one set per editor. A
//! run is anchored from the start of its first line to the end of its last,
//! so edits move and stretch it and a deletion consuming its text removes it.
//! The lane shows the latest nonempty set. Presentation state, never
//! recorded.

use knot_protocol::{
    ContributionCommand, ExtensionKey,
    contributions::{check_hover, check_one_line},
};

use super::*;

/// One run of the lane: `text` on the first of `lines` (`end` exclusive),
/// with `hover` and `command` over all of them.
#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = Annotation::check)]
pub struct Annotation {
    pub lines: Range<usize>,
    pub text: String,
    /// The color key of the text; the lane's default without one.
    pub color: Option<String>,
    /// The color key that fills the run's rows in the lane.
    pub background: Option<String>,
    pub hover: Option<String>,
    pub command: Option<ContributionCommand>,
}

impl Annotation {
    fn check(&self) -> Result<(), DecodeError> {
        if self.lines.is_empty() {
            return Err(DecodeError::out_of_range("must not be empty").within("lines"));
        }
        check_one_line(&self.text)?;
        check_hover(self.hover.as_ref())
    }
}

/// One lifecycle's annotations on this view, each anchored by its lines.
pub(super) struct AnnotationSet {
    owner: ExtensionKey,
    items: Vec<(AnchoredRangeId, Annotation)>,
}

impl EditorState {
    /// Replace `owner`'s annotations on this view; an empty list clears them.
    /// Runs past the last line are dropped and runs that end past it are cut
    /// there. The set becomes the one the lane shows.
    pub fn set_annotations(
        &mut self,
        owner: ExtensionKey,
        items: Vec<Annotation>,
        buffer: &mut BufferModel,
    ) {
        self.remove_annotations(owner, buffer);
        let line_count = buffer.line_count();
        let items: Vec<_> = items
            .into_iter()
            .filter(|item| item.lines.start < item.lines.end.min(line_count))
            .map(|item| {
                let last = item.lines.end.min(line_count) - 1;
                let bytes = buffer.line_range(item.lines.start).start..buffer.line_range(last).end;
                (buffer.add_view_range(bytes), item)
            })
            .collect();
        if !items.is_empty() {
            self.annotation_sets.push(AnnotationSet { owner, items });
        }
        self.project_annotations(buffer);
    }

    /// Drop `owner`'s annotations on this view, if it has any.
    pub(super) fn remove_annotations(&mut self, owner: ExtensionKey, buffer: &mut BufferModel) {
        self.annotation_sets.retain(|set| {
            if set.owner != owner {
                return true;
            }
            for (id, _) in &set.items {
                buffer.remove_view_position(Some(*id));
            }
            false
        });
        self.project_annotations(buffer);
    }

    /// Release every annotation's anchor, as the editor goes away.
    pub(super) fn release_annotations(&mut self, buffer: &mut BufferModel) {
        for set in std::mem::take(&mut self.annotation_sets) {
            for (id, _) in set.items {
                buffer.remove_view_position(Some(id));
            }
        }
        self.annotations.clear();
    }

    /// The runs the lane shows, ascending and disjoint, at their current
    /// lines.
    pub fn annotations(&self) -> &[Annotation] {
        &self.annotations
    }

    /// Resolve the latest set's runs to lines. A run whose text was consumed
    /// is gone; one that an edit joined onto an earlier run's last line
    /// starts after it.
    pub(super) fn project_annotations(&mut self, model: &BufferModel) {
        self.annotations.clear();
        let Some(set) = self.annotation_sets.last() else {
            return;
        };
        let mut runs: Vec<Annotation> = set
            .items
            .iter()
            .filter_map(|(id, item)| {
                let range = model.resolve_view_position(Some(*id))?;
                let lines = model.line_of_offset(range.start)..model.line_of_offset(range.end) + 1;
                Some(Annotation {
                    lines,
                    ..item.clone()
                })
            })
            .collect();
        runs.sort_by_key(|run| run.lines.start);
        let mut next = 0;
        for mut run in runs {
            run.lines.start = run.lines.start.max(next);
            if run.lines.start < run.lines.end {
                next = run.lines.end;
                self.annotations.push(run);
            }
        }
    }
}
