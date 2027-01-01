//! Controls through which tests drive and observe the settings.

use super::*;

/// Drop a document's own `editor.indentSize` and `editor.tabSize`, so its
/// sizes follow the language and global settings again.
pub(crate) fn reset_document_sizes(document: uuid::Uuid, cx: &mut App) {
    let scope = document_scope(document);
    let store = &mut cx.default_global::<ApplicationSettings>().0;
    store.reset(EDITOR_TAB_SIZE.key(), &scope);
    store.reset(EDITOR_INDENT_SIZE.key(), &scope);
}

#[cfg(test)]
/// Write a document's own `editor.tabSize` value, which beats language and
/// global values.
pub(crate) fn set_document_tab_size(document: uuid::Uuid, size: usize, cx: &mut App) {
    set_for_document(EDITOR_TAB_SIZE, size as i64, document, cx);
}
