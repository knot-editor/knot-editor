//! The document's text objects, cached for one text and syntax state.

use std::sync::Arc;

use super::BufferModel;
use crate::syntax::textobjects::TextObjects;

/// The text objects computed for one text and syntax state.
pub(super) struct CachedTextObjects {
    revision: u64,
    syntax: Option<u64>,
    objects: Arc<TextObjects>,
}

impl BufferModel {
    /// The objects the `textobjects` queries of every layer capture; none
    /// without a syntax state or query.
    pub fn text_objects(&self) -> Arc<TextObjects> {
        let revision = self.revision();
        let syntax = self.syntax_generation();
        if let Some(cached) = &*self.text_objects.borrow()
            && cached.revision == revision
            && cached.syntax == syntax
        {
            return Arc::clone(&cached.objects);
        }
        let objects = Arc::new(
            self.syntax
                .as_ref()
                .map(|syntax| syntax.text_objects(&self.buffer.snapshot()))
                .unwrap_or_default(),
        );
        *self.text_objects.borrow_mut() = Some(CachedTextObjects {
            revision,
            syntax,
            objects: Arc::clone(&objects),
        });
        objects
    }
}
