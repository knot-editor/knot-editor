//! The terminal side of file links: finding the window that holds a session
//! and delegating to the shared [file location](super::file_locations) code.

use super::*;
use crate::app::terminal::links::{FileLocation, FileSearch};

impl KnotWindow {
    /// The window whose workbench holds a tab of `session`.
    fn holding_terminal(session: &Entity<TerminalSession>, cx: &App) -> Option<Entity<Self>> {
        let id = cx
            .try_global::<ApplicationTerminalSessions>()?
            .0
            .borrow()
            .sessions
            .iter()
            .find_map(|(id, candidate)| (candidate == session).then_some(*id))?;
        windows(cx).into_iter().find(|window| {
            window
                .read(cx)
                .workbench
                .read(cx)
                .terminal_tab(id)
                .is_some()
        })
    }

    /// Where `session` looks up printed file locations: its current
    /// directory, then the workspace folders of the window holding it. None
    /// without a local file provider.
    pub(crate) fn terminal_file_search(
        session: &Entity<TerminalSession>,
        cx: &App,
    ) -> Option<FileSearch> {
        let window = Self::holding_terminal(session, cx);
        Self::file_search(window.as_ref(), session.read(cx).current_directory(), cx)
    }

    /// Opens the only one of `locations`, or lists them under `anchor` to
    /// choose from, in the window holding `session`.
    pub(crate) fn open_terminal_files(
        session: &Entity<TerminalSession>,
        locations: &[FileLocation],
        anchor: Bounds<Pixels>,
        cx: &mut App,
    ) {
        if let Some(window) = Self::holding_terminal(session, cx) {
            Self::open_file_locations(&window, locations, anchor, cx);
        }
    }
}
