//! The document's symbols, cached for one text and syntax state.

use std::sync::Arc;

use super::BufferModel;
use crate::syntax::symbols::DocumentSymbol;

/// The symbols computed for one text and syntax state.
pub(super) struct CachedSymbols {
    revision: u64,
    syntax: Option<u64>,
    symbols: Arc<[DocumentSymbol]>,
}

impl BufferModel {
    /// The document's symbols from its language's `symbols` query, nested by
    /// containment; empty without a syntax state or query.
    pub fn document_symbols(&self) -> Arc<[DocumentSymbol]> {
        let revision = self.revision();
        let syntax = self.syntax_generation();
        if let Some(cached) = &*self.document_symbols.borrow()
            && cached.revision == revision
            && cached.syntax == syntax
        {
            return Arc::clone(&cached.symbols);
        }
        let symbols: Arc<[DocumentSymbol]> = self
            .syntax
            .as_ref()
            .map_or_else(Vec::new, |syntax| syntax.symbols(&self.buffer.snapshot()))
            .into();
        *self.document_symbols.borrow_mut() = Some(CachedSymbols {
            revision,
            syntax,
            symbols: Arc::clone(&symbols),
        });
        symbols
    }

    /// What identifies the symbols [`Self::document_symbols`] returns: they
    /// change only when this does.
    pub fn symbols_version(&self) -> (u64, Option<u64>) {
        (self.revision(), self.syntax_generation())
    }
}
