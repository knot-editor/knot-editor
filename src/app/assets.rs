//! The icon glyphs Knot ships: the Lucide SVGs it references (ISC license,
//! see `assets/icons/LICENSE`), served to gpui as `icons/<name>.svg`.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

macro_rules! glyphs {
    ($($name:literal),* $(,)?) => {
        const GLYPHS: &[(&str, &[u8])] = &[
            $(($name, include_bytes!(concat!("../../assets/icons/", $name, ".svg")))),*
        ];
    };
}

glyphs!(
    "arrow-down",
    "arrow-down-from-line",
    "arrow-right-to-line",
    "arrow-up",
    "arrow-up-from-line",
    "bell",
    "bell-off",
    "bell-ring",
    "blocks",
    "bookmark",
    "box",
    "boxes",
    "braces",
    "brackets",
    "calculator",
    "case-sensitive",
    "check",
    "check-check",
    "chevron-down",
    "chevron-left",
    "chevron-right",
    "chevrons-up-down",
    "circle",
    "circle-alert",
    "circle-question-mark",
    "circle-slash",
    "circle-x",
    "clipboard-paste",
    "columns-2",
    "command",
    "container",
    "copy",
    "copy-x",
    "database",
    "ellipsis-vertical",
    "file",
    "file-braces",
    "file-code",
    "file-cog",
    "file-plus",
    "file-terminal",
    "file-text",
    "fold-vertical",
    "folder",
    "folder-open",
    "folder-plus",
    "folder-search",
    "folder-tree",
    "funnel",
    "funnel-x",
    "git-branch",
    "git-compare",
    "git-graph",
    "git-pull-request-arrow",
    "hammer",
    "hash",
    "heading",
    "info",
    "key-round",
    "layers",
    "link",
    "list",
    "list-tree",
    "loader-circle",
    "locate-fixed",
    "lock",
    "minus",
    "package",
    "palette",
    "panel-top-close",
    "pause",
    "pencil",
    "pin",
    "play",
    "plug",
    "plus",
    "quote",
    "refresh-cw",
    "regex",
    "replace",
    "replace-all",
    "rotate-ccw",
    "rotate-ccw-clock",
    "rows-2",
    "ruler",
    "scan-text",
    "scissors",
    "scroll-text",
    "search",
    "space",
    "square-function",
    "square-pen",
    "square-terminal",
    "star",
    "store",
    "table",
    "tag",
    "text-search",
    "toggle-left",
    "trash",
    "type",
    "undo-2",
    "unfold-vertical",
    "variable",
    "wand",
    "whole-word",
    "wrench",
    "x",
    "zap",
);

/// The SVG document of the glyph `name`.
pub(crate) fn glyph(name: &str) -> Option<&'static [u8]> {
    GLYPHS
        .binary_search_by_key(&name, |(glyph, _)| glyph)
        .ok()
        .map(|index| GLYPHS[index].1)
}

/// Serves the glyphs to gpui's svg painting.
pub(crate) struct KnotAssets;

impl AssetSource for KnotAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let glyph = path
            .strip_prefix("icons/")
            .and_then(|file| file.strip_suffix(".svg"))
            .and_then(glyph);
        Ok(glyph.map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(GLYPHS
            .iter()
            .map(|(name, _)| format!("icons/{name}.svg"))
            .filter(|file| file.starts_with(path))
            .map(Into::into)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_are_sorted_for_lookup() {
        assert!(GLYPHS.windows(2).all(|pair| pair[0].0 < pair[1].0));
    }

    #[test]
    fn serves_a_glyph_by_path() {
        assert!(KnotAssets.load("icons/check.svg").unwrap().is_some());
        assert!(KnotAssets.load("icons/nope.svg").unwrap().is_none());
    }
}
