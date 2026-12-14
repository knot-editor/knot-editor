//! The window side of terminal file links: where a terminal looks up the
//! file locations it prints, and opening one.

use super::*;
use crate::app::file_index::ApplicationFileIndex;
use crate::app::product::dropdown::open_choice_dropdown;
use crate::app::resource::ResourceUri;
use crate::app::terminal::links::{FileLocation, FileSearch};
use knot_model::popup_list::Choice;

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
        let file_root = ResourceUri::parse("file:///").ok()?;
        let provider = cx
            .try_global::<ApplicationFileSystems>()?
            .0
            .provider(&file_root)
            .ok()?;
        let folders = Self::holding_terminal(session, cx)
            .map(|window| {
                window
                    .read(cx)
                    .workspace
                    .snapshot()
                    .roots()
                    .iter()
                    .filter_map(|root| {
                        let index = ApplicationFileIndex::covering(cx, &root.uri)?;
                        Some((root.uri.clone(), index))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(FileSearch {
            cwd: session.read(cx).current_directory(),
            folders,
            policy: crate::app::settings::files_ignore_policy(cx),
            provider,
        })
    }

    /// Opens the only one of `locations`, or lists them under `anchor` to
    /// choose from.
    pub(crate) fn open_terminal_files(
        session: &Entity<TerminalSession>,
        locations: &[FileLocation],
        anchor: Bounds<Pixels>,
        cx: &mut App,
    ) {
        if let [location] = locations {
            Self::open_terminal_file(session, location, cx);
            return;
        }
        let Some(window) = Self::holding_terminal(session, cx) else {
            return;
        };
        let Some(handle) = cx
            .try_global::<ApplicationWindows>()
            .and_then(|windows| windows.native_window(window.entity_id()))
        else {
            return;
        };
        let roots: Vec<ResourceUri> = window
            .read(cx)
            .workspace
            .snapshot()
            .roots()
            .iter()
            .map(|root| root.uri.clone())
            .collect();
        let choices = locations
            .iter()
            .enumerate()
            .map(|(index, location)| Choice {
                id: index.to_string(),
                label: location.uri.relative_path(&roots),
                ..Default::default()
            })
            .collect();
        let session = session.downgrade();
        let locations = locations.to_vec();
        // The click's window update is still running; open it once it ends.
        cx.defer(move |cx| {
            open_choice_dropdown(
                handle,
                anchor,
                choices,
                move |id, cx| {
                    if let (Some(session), Some(location)) = (
                        session.upgrade(),
                        id.parse::<usize>()
                            .ok()
                            .and_then(|index| locations.get(index)),
                    ) {
                        Self::open_terminal_file(&session, location, cx);
                    }
                },
                cx,
            )
        });
    }

    /// Opens `location` in the center of the window holding `session`, with
    /// the caret at its position, and focuses it.
    pub(crate) fn open_terminal_file(
        session: &Entity<TerminalSession>,
        location: &FileLocation,
        cx: &mut App,
    ) {
        let Some(window) = Self::holding_terminal(session, cx) else {
            return;
        };
        let position = location
            .line
            .map(|line| (line as usize, location.column.map(|column| column as usize)));
        let request = OpenRequest::from_uri_for_product(location.uri.clone());
        window.update(cx, |this, cx| {
            let target = OpenTarget {
                window: cx.entity().downgrade(),
                workbench: this.workbench.downgrade(),
                tab: None,
            };
            // A failure raises its own notice; nothing waits for the result.
            drop(this.start_open_operation_with(
                request,
                target,
                operations::OpenOptions {
                    kind: Some(ResourceKind::File),
                    position,
                    ..Default::default()
                },
                cx,
            ));
        });
    }
}
