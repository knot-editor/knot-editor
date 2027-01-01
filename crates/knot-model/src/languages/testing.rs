//! What tests observe of the language registry.

use super::*;

impl LanguageRegistry {
    /// The editing configuration of the registration that defines `id`.
    pub fn editing(&self, id: &str) -> Option<Arc<crate::editing::EditingConfiguration>> {
        self.resolve(id)
            .map(|language| Arc::clone(language.editing()))
    }
}
