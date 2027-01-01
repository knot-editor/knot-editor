//! What tests observe of the binding registry.

use super::*;

impl BindingRegistry {
    /// Reads a canonical key sequence from the merged map.
    pub fn resolve(&self, key: &str, view: Option<&str>) -> Option<BindingResolution> {
        self.resolve_in(key, view, &[])
    }

    /// Reads a canonical key sequence for a focused view holding `contexts`.
    pub fn resolve_in(
        &self,
        key: &str,
        view: Option<&str>,
        contexts: &[&str],
    ) -> Option<BindingResolution> {
        self.active.get(key)?.resolve(view, contexts).cloned()
    }

    pub fn keys(&self) -> Vec<String> {
        let mut keys = self.active.keys().cloned().collect::<Vec<_>>();
        keys.sort();
        keys
    }
}
