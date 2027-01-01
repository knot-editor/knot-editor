//! Controls through which tests drive and observe the session.

use super::*;

impl TerminalSession {
    /// Whether output waits to go quiet before the session checks its
    /// directory and program.
    pub(crate) fn quiet_check_pending(&self) -> bool {
        self.last_output.is_some()
    }

    /// The title the running program set, whatever the label shows.
    pub(crate) fn program_title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub(crate) fn working_directory(&self) -> Option<&std::path::Path> {
        self.options.working_directory.as_deref()
    }
}
