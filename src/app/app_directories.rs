//! The directories that hold the user's personal configuration and the
//! application log, resolved once at startup.

use std::path::PathBuf;

use gpui::Global;

pub(crate) struct ApplicationDirectories {
    /// The personal configuration directory, or why it cannot be determined.
    pub(crate) config: Result<PathBuf, String>,
    pub(crate) log: Option<PathBuf>,
}

impl Global for ApplicationDirectories {}

impl ApplicationDirectories {
    /// The user's directories on this platform.
    pub(crate) fn resolve() -> Self {
        Self {
            config: crate::app::personal_config::user_config_root(),
            log: crate::app::logging::log_directory(),
        }
    }
}
