//! Looking up and opening file locations in a window, shared by the terminal
//! and the editors: the search over a base folder and the workspace, opening
//! one location, and choosing among several.

use super::*;
use crate::app::file_index::ApplicationFileIndex;
use crate::app::product::dropdown::open_choice_dropdown;
use crate::app::resource::ResourceUri;
use crate::app::terminal::links::{FileLocation, FileSearch};
use knot_model::popup_list::Choice;

impl KnotWindow {
    /// Where file locations are looked up: `base`, then the workspace
    /// folders of `window`. None without a local file provider.
    pub(crate) fn file_search(
        window: Option<&Entity<Self>>,
        base: Option<std::path::PathBuf>,
        cx: &App,
    ) -> Option<FileSearch> {
        let file_root = ResourceUri::parse("file:///").ok()?;
        let provider = cx
            .try_global::<ApplicationFileSystems>()?
            .0
            .provider(&file_root)
            .ok()?;
        let folders = window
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
            cwd: base,
            folders,
            policy: crate::app::settings::files_ignore_policy(cx),
            provider,
        })
    }

    /// Opens the only one of `locations`, or lists them under `anchor` to
    /// choose from.
    pub(crate) fn open_file_locations(
        window: &Entity<Self>,
        locations: &[FileLocation],
        anchor: Bounds<Pixels>,
        cx: &mut App,
    ) {
        if let [location] = locations {
            Self::open_file_location(window, location, cx);
            return;
        }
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
        let window = window.downgrade();
        let locations = locations.to_vec();
        // The click's window update is still running; open it once it ends.
        cx.defer(move |cx| {
            open_choice_dropdown(
                handle,
                anchor,
                choices,
                move |id, cx| {
                    if let (Some(window), Some(location)) = (
                        window.upgrade(),
                        id.parse::<usize>()
                            .ok()
                            .and_then(|index| locations.get(index)),
                    ) {
                        Self::open_file_location(&window, location, cx);
                    }
                },
                cx,
            )
        });
    }

    /// Opens `location` in the center of `window`, with the caret at its
    /// position, and focuses it.
    pub(crate) fn open_file_location(window: &Entity<Self>, location: &FileLocation, cx: &mut App) {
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
