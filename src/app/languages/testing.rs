//! Controls through which tests drive and observe the languages.

use super::*;

/// The editing configuration of a registered language ID.
pub(crate) fn editing_configuration(
    id: &str,
    cx: &App,
) -> Option<Arc<editing::EditingConfiguration>> {
    cx.try_global::<ApplicationLanguages>()
        .and_then(|languages| languages.registry.editing(id))
}

pub(crate) fn registry(cx: &App) -> &LanguageRegistry {
    &cx.global::<ApplicationLanguages>().registry
}
