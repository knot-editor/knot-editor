//! HTTP(S) destinations and file-location candidates in the displayed
//! terminal frame.

use std::{path::PathBuf, sync::Arc, sync::Mutex};

use knot_model::file_links::{FileLinkSearch, FileTarget, find_file_links, resolve_file_link};
use knot_model::files::{FileIndex, IgnorePolicy};
use knot_model::filesystem::FileSystemProvider;
use knot_model::links::{find_links, http_destination};
use knot_model::resource::ResourceUri;
use knot_terminal::{Cell, CellWidth, Point, RenderState, Terminal, local_directory};

use super::session::lock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LinkTarget {
    pub(crate) destination: LinkDestination,
    explicit: bool,
    pub(crate) cells: Vec<(usize, usize)>,
}

/// What activating a link opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LinkDestination {
    Url(String),
    File(FileLocation),
    /// A location several files match, to choose from.
    Files(Vec<FileLocation>),
}

/// An existing file and the 1-based position a printed location names in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileLocation {
    pub(crate) uri: ResourceUri,
    pub(crate) line: Option<u32>,
    pub(crate) column: Option<u32>,
}

impl LinkTarget {
    pub(crate) fn contains(&self, column: usize, row: usize) -> bool {
        self.cells.contains(&(column, row))
    }

    #[cfg(test)]
    pub(crate) fn url(&self) -> Option<&str> {
        match &self.destination {
            LinkDestination::Url(url) => Some(url),
            LinkDestination::File(_) | LinkDestination::Files(_) => None,
        }
    }
}

/// A printed or OSC 8 file location whose existence is not yet known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileCandidate {
    pub(crate) target: FileTarget,
    pub(crate) line: Option<u32>,
    pub(crate) column: Option<u32>,
    pub(crate) cells: Vec<(usize, usize)>,
}

/// The files each of a grid's candidates names, in candidate order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ResolvedFiles {
    pub(crate) candidates: Vec<FileCandidate>,
    pub(crate) matches: Vec<Vec<ResourceUri>>,
}

/// Where written file locations are looked up.
pub(crate) struct FileSearch {
    /// The folder a relative path is tried in first.
    pub(crate) base: Option<PathBuf>,
    pub(crate) folders: Vec<(ResourceUri, Arc<FileIndex>)>,
    pub(crate) policy: IgnorePolicy,
    pub(crate) provider: Arc<dyn FileSystemProvider>,
}

impl FileSearch {
    /// The existing files `target` names.
    pub(crate) async fn find(&self, target: &FileTarget) -> Vec<ResourceUri> {
        let folders: Vec<(ResourceUri, &FileIndex)> = self
            .folders
            .iter()
            .map(|(root, index)| (root.clone(), &**index))
            .collect();
        let search = FileLinkSearch {
            base: self.base.as_deref(),
            folders: &folders,
            policy: &self.policy,
        };
        resolve_file_link(target, &search, &*self.provider).await
    }

    pub(crate) async fn resolve(&self, candidates: Vec<FileCandidate>) -> ResolvedFiles {
        let mut matches = Vec::with_capacity(candidates.len());
        for candidate in &candidates {
            matches.push(self.find(&candidate.target).await);
        }
        ResolvedFiles {
            candidates,
            matches,
        }
    }
}

/// What link detection reads from one displayed cell.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LinkCell {
    text: String,
    width: CellWidth,
    hidden: bool,
    /// Whether the cell has an OSC 8 hyperlink, and its URI once resolved.
    hyperlink: Option<Option<String>>,
}

/// The displayed cells, collected row by row from a frame.
#[derive(Default)]
pub(crate) struct LinkGridBuilder {
    cells: Vec<LinkCell>,
    wrapped: Vec<bool>,
}

impl LinkGridBuilder {
    pub(crate) fn push(&mut self, cell: &Cell) {
        self.cells.push(LinkCell {
            text: cell.text.to_owned(),
            width: cell.width,
            hidden: cell.style.invisible,
            hyperlink: cell.hyperlink.then_some(None),
        });
    }

    pub(crate) fn end_row(&mut self, wrapped: bool) {
        self.wrapped.push(wrapped);
    }

    /// The grid, reading the URIs of hyperlinked cells from `terminal`,
    /// which shows the same frame.
    pub(crate) fn finish(mut self, terminal: &Terminal) -> LinkGrid {
        let rows = self.wrapped.len();
        let columns = self.cells.len().checked_div(rows).unwrap_or(0);
        for (index, cell) in self.cells.iter_mut().enumerate() {
            if let Some(uri) = &mut cell.hyperlink {
                *uri = terminal.hyperlink(Point::new(
                    (index % columns) as u16,
                    (index / columns) as u16,
                ));
            }
        }
        let mut grid = LinkGrid {
            columns,
            rows,
            cells: self.cells,
            wrapped: self.wrapped,
            links: Vec::new(),
            files: Vec::new(),
        };
        grid.find_links();
        grid
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LinkGrid {
    columns: usize,
    rows: usize,
    cells: Vec<LinkCell>,
    wrapped: Vec<bool>,
    links: Vec<LinkTarget>,
    files: Vec<FileCandidate>,
}

impl LinkGrid {
    /// The links of the frame `terminal` displays now, read through `state`.
    pub(crate) fn capture(state: &mut RenderState, terminal: &Mutex<Terminal>) -> Self {
        state.update(terminal);
        let mut builder = LinkGridBuilder::default();
        let mut rows = state.rows();
        while let Some(mut row) = rows.next() {
            let wrapped = row.wrapped();
            let mut cells = row.cells();
            while let Some(cell) = cells.next() {
                builder.push(&cell);
            }
            builder.end_row(wrapped);
        }
        builder.finish(&lock(terminal))
    }

    pub(crate) fn links_contain(&self, target: &LinkTarget) -> bool {
        self.links.contains(target)
    }

    pub(crate) fn at(&self, column: usize, row: usize) -> Option<&LinkTarget> {
        self.links.iter().find(|link| link.contains(column, row))
    }

    pub(crate) fn file_candidates(&self) -> &[FileCandidate] {
        &self.files
    }

    /// Makes links of the candidates `resolved` found as one file each, when
    /// it resolved this grid's candidates.
    pub(crate) fn add_files(&mut self, resolved: &ResolvedFiles) {
        if resolved.candidates != self.files {
            return;
        }
        for (candidate, matches) in self.files.iter().zip(&resolved.matches) {
            let locations: Vec<FileLocation> = matches
                .iter()
                .map(|uri| FileLocation {
                    uri: uri.clone(),
                    line: candidate.line,
                    column: candidate.column,
                })
                .collect();
            let destination = match locations.len() {
                0 => continue,
                1 => LinkDestination::File(locations.into_iter().next().unwrap()),
                _ => LinkDestination::Files(locations),
            };
            self.links.push(LinkTarget {
                destination,
                explicit: false,
                cells: candidate.cells.clone(),
            });
        }
    }

    fn find_links(&mut self) {
        for (index, cell) in self.cells.iter().enumerate() {
            let Some(Some(uri)) = &cell.hyperlink else {
                continue;
            };
            let coordinate = (index % self.columns, index / self.columns);
            if let Some(path) = local_directory(uri).filter(|_| uri.starts_with("file:")) {
                let target = FileTarget::Path(path.to_string_lossy().into_owned());
                match self.files.last_mut() {
                    Some(last) if last.target == target && last.line.is_none() => {
                        last.cells.push(coordinate);
                    }
                    _ => self.files.push(FileCandidate {
                        target,
                        line: None,
                        column: None,
                        cells: vec![coordinate],
                    }),
                }
                continue;
            }
            let Some(uri) = http_destination(uri) else {
                continue;
            };
            if let Some(target) = self.links.iter_mut().find(|target| {
                target.explicit
                    && matches!(&target.destination, LinkDestination::Url(url) if *url == uri)
            }) {
                target.cells.push(coordinate);
            } else {
                self.links.push(LinkTarget {
                    destination: LinkDestination::Url(uri),
                    explicit: true,
                    cells: vec![coordinate],
                });
            }
        }
        let mut text = String::new();
        let mut coordinates = Vec::new();
        for row in 0..self.rows {
            for column in 0..self.columns {
                let cell = &self.cells[row * self.columns + column];
                if matches!(cell.width, CellWidth::SpacerTail | CellWidth::SpacerHead) {
                    continue;
                }
                let start = text.len();
                // Explicit destinations, including unsupported schemes, are authoritative.
                if cell.hyperlink.is_some() || cell.hidden || cell.text.is_empty() {
                    text.push(' ');
                } else {
                    text.push_str(&cell.text);
                }
                coordinates.push((start..text.len(), (column, row)));
                if cell.width == CellWidth::Wide && column + 1 < self.columns {
                    coordinates.push((start..text.len(), (column + 1, row)));
                }
            }
            let wrapped = self.wrapped[row];
            if !wrapped || row + 1 == self.rows {
                self.detect(&text, &coordinates, wrapped);
                text.clear();
                coordinates.clear();
            }
        }
    }

    fn detect(
        &mut self,
        text: &str,
        coordinates: &[(std::ops::Range<usize>, (usize, usize))],
        clipped: bool,
    ) {
        let cells_of = |range: &std::ops::Range<usize>| -> Vec<(usize, usize)> {
            coordinates
                .iter()
                .filter(|(cell, _)| cell.start < range.end && cell.end > range.start)
                .map(|(_, point)| *point)
                .collect()
        };
        let http = find_links(text, clipped);
        for link in &http {
            self.links.push(LinkTarget {
                destination: LinkDestination::Url(link.uri.clone()),
                explicit: false,
                cells: cells_of(&link.range),
            });
        }
        for link in find_file_links(text, clipped, false) {
            if http
                .iter()
                .any(|h| h.range.start < link.range.end && h.range.end > link.range.start)
            {
                continue;
            }
            self.files.push(FileCandidate {
                target: link.target,
                line: link.line,
                column: link.column,
                cells: cells_of(&link.range),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knot_terminal::{Scroll, TerminalSize};

    fn terminal(columns: u16, rows: u16, bytes: &[u8]) -> Mutex<Terminal> {
        let size = TerminalSize {
            columns,
            rows,
            cell_width: 8,
            cell_height: 16,
        };
        let mut terminal = Terminal::new(size, 100);
        terminal.write(bytes);
        Mutex::new(terminal)
    }

    fn capture(terminal: &Mutex<Terminal>) -> LinkGrid {
        LinkGrid::capture(&mut RenderState::new(), terminal)
    }

    fn grid(columns: u16, rows: u16, bytes: &[u8]) -> LinkGrid {
        capture(&terminal(columns, rows, bytes))
    }

    #[test]
    fn explicit_destination_overrides_visible_label() {
        let grid = grid(
            80,
            3,
            b"\x1b]8;id=one;https://destination.test/path\x1b\\https://label.test\x1b]8;;\x1b\\",
        );
        let link = grid.at(0, 0).unwrap();
        assert_eq!(link.url(), Some("https://destination.test/path"));
        assert!(link.contains(17, 0));
        assert_eq!(grid.links.len(), 1);
    }

    #[test]
    fn unsupported_explicit_scheme_blocks_detection() {
        let grid = grid(
            80,
            3,
            b"\x1b]8;;ftp://host/a\x1b\\https://label.test\x1b]8;;\x1b\\",
        );
        assert!(grid.links.is_empty());
        assert!(grid.files.is_empty());
    }

    #[test]
    fn explicit_local_file_destination_is_a_candidate() {
        let (uri, path): (&[u8], _) = if cfg!(windows) {
            (b"file:///C:/tmp/a%20b.rs", "C:\\tmp\\a b.rs")
        } else {
            (b"file:///tmp/a%20b.rs", "/tmp/a b.rs")
        };
        let grid = grid(
            80,
            3,
            &[b"\x1b]8;;", uri, b"\x1b\\src/main.rs:3\x1b]8;;\x1b\\"].concat(),
        );
        assert!(grid.links.is_empty());
        assert_eq!(grid.files.len(), 1);
        assert_eq!(grid.files[0].target, FileTarget::Path(path.into()));
        assert_eq!(grid.files[0].cells.len(), 13);
    }

    #[test]
    fn remote_file_host_blocks_detection() {
        let grid = grid(
            80,
            3,
            b"\x1b]8;;file://other.invalid/tmp/a\x1b\\src/main.rs:3\x1b]8;;\x1b\\",
        );
        assert!(grid.files.is_empty());
        assert!(grid.links.is_empty());
    }

    #[test]
    fn cargo_error_across_a_soft_wrap_is_one_candidate() {
        let grid = grid(12, 4, b"--> src/main.rs:3:5");
        assert_eq!(grid.files.len(), 1);
        let file = &grid.files[0];
        assert_eq!(file.target, FileTarget::Path("src/main.rs".into()));
        assert_eq!((file.line, file.column), (Some(3), Some(5)));
        assert!(file.cells.contains(&(4, 0)) && file.cells.contains(&(0, 1)));
        assert!(!file.cells.contains(&(0, 0)));
    }

    #[test]
    fn http_urls_are_not_file_candidates() {
        let grid = grid(60, 2, b"see https://example.test/a/b.rs:3 now");
        assert_eq!(grid.links.len(), 1);
        assert!(grid.files.is_empty());
    }

    #[test]
    fn detects_soft_wraps_but_keeps_hard_lines_separate() {
        let wrapped = grid(12, 4, b"https://example.test/path");
        assert_eq!(
            wrapped.at(0, 1).unwrap().url(),
            Some("https://example.test/path")
        );
        let hard = grid(40, 3, b"https://example.test/\r\nother");
        assert_eq!(hard.at(0, 0).unwrap().url(), Some("https://example.test/"));
        assert!(hard.at(0, 1).is_none());
    }

    #[test]
    fn maps_wide_and_combining_unicode_cells() {
        let grid = grid(16, 4, "界 https://test/界e\u{301}".as_bytes());
        let link = grid.at(3, 0).unwrap();
        assert_eq!(link.url(), Some("https://test/%E7%95%8Ce%CC%81"));
        assert!(link.contains(0, 1));
        assert!(link.contains(1, 1));
        assert!(grid.at(0, 0).is_none());
    }

    #[test]
    fn refuses_detected_destination_clipped_below_viewport() {
        let grid = grid(12, 2, b"https://example.test/long/path");
        // Scrolling removed the prefix; no partial destination is actionable.
        assert!(grid.links.is_empty());
    }

    #[test]
    fn scrolled_view_rejects_cut_off_detected_url_but_keeps_explicit_destination() {
        let detected = terminal(12, 2, b"https://example.test/long/path/continued");
        lock(&detected).scroll_viewport(Scroll::Top);
        assert!(capture(&detected).links.is_empty());
        let explicit = terminal(
            12,
            2,
            b"\x1b]8;;https://example.test/full\x1b\\long visible label continuing below viewport",
        );
        lock(&explicit).scroll_viewport(Scroll::Top);
        assert_eq!(
            capture(&explicit).at(0, 0).unwrap().url(),
            Some("https://example.test/full")
        );
    }

    #[test]
    fn displayed_scrollback_links_are_found() {
        let terminal = terminal(40, 2, b"https://history.test\r\nnext\r\nlast");
        assert!(capture(&terminal).links.is_empty());
        lock(&terminal).scroll_viewport(Scroll::Top);
        assert_eq!(
            capture(&terminal).at(0, 0).unwrap().url(),
            Some("https://history.test/")
        );
    }

    #[test]
    fn changed_destinations_change_the_grid() {
        assert_ne!(
            grid(40, 2, b"\x1b]8;;https://a.test\x1b\\label"),
            grid(40, 2, b"\x1b]8;;https://b.test\x1b\\label")
        );
    }
}
