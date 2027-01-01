//! Controls through which tests drive and observe the folder configs.

use super::*;

impl ProductExtensionHost {
    /// Each configured root, with whether its lifecycle is live.
    pub(crate) fn folder_config_states(&self) -> std::collections::BTreeMap<String, bool> {
        self.folder_configs
            .iter()
            .map(|(folder, config)| (folder.clone(), config.key.is_some()))
            .collect()
    }
}
