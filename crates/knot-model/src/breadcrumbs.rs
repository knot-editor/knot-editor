//! The segments an editor's breadcrumb strip shows: the file's path, then the
//! symbols around the caret.

use crate::{
    resource::ResourceUri,
    syntax::symbols::{DocumentSymbol, SymbolKind},
};

/// One breadcrumb: its label and the directory a click on it lists.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Segment {
    pub label: String,
    /// The folder itself, or for the file segment the folder holding it.
    pub directory: ResourceUri,
    /// Whether this is the file's own segment, the last one.
    pub file: bool,
}

/// The segments of the resource `uri`, outermost first. They start at the
/// innermost workspace root containing it, else at `~` when it is under
/// `home`, else at the `/` of its own authority.
pub fn segments(
    uri: &ResourceUri,
    roots: &[ResourceUri],
    home: Option<&ResourceUri>,
) -> Vec<Segment> {
    let innermost = roots
        .iter()
        .filter(|root| uri.is_within(root))
        .max_by_key(|root| root.as_url().path().trim_end_matches('/').len());
    let (base, base_label) = match (innermost, home) {
        (Some(root), _) => (root.clone(), root_label(root)),
        (None, Some(home)) if uri.is_within(home) => (home.clone(), "~".to_owned()),
        (None, _) => (top(uri), "/".to_owned()),
    };
    let mut chain = Vec::new();
    let mut current = uri.clone();
    while !same_directory(&current, &base) {
        let Some(parent) = current.parent() else {
            break;
        };
        chain.push(Segment {
            label: current.file_name(),
            directory: current.clone(),
            file: false,
        });
        current = parent;
    }
    chain.push(Segment {
        label: base_label,
        directory: base,
        file: false,
    });
    chain.reverse();
    // The file's segment lists its siblings.
    if chain.len() > 1
        && let Some(last) = chain.last_mut()
    {
        last.file = true;
        last.directory = uri.parent().unwrap_or_else(|| last.directory.clone());
    }
    chain
}

/// One symbol around the caret.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SymbolSegment {
    pub label: String,
    pub kind: SymbolKind,
    /// The symbol's index among its siblings at each depth, outermost first.
    pub path: Vec<usize>,
}

/// The symbols of `symbols` that contain `offset`, outermost first.
pub fn symbol_chain(symbols: &[DocumentSymbol], offset: usize) -> Vec<SymbolSegment> {
    let mut chain: Vec<SymbolSegment> = Vec::new();
    let mut level = symbols;
    while let Some((index, symbol)) = level
        .iter()
        .enumerate()
        .find(|(_, symbol)| symbol.range.start <= offset && offset < symbol.range.end)
    {
        let mut path = chain
            .last()
            .map_or_else(Vec::new, |parent| parent.path.clone());
        path.push(index);
        chain.push(SymbolSegment {
            label: symbol.name.clone(),
            kind: symbol.kind,
            path,
        });
        level = &symbol.children;
    }
    chain
}

/// The symbols sharing a parent with the one at `path`, and its index among
/// them. Empty when `symbols` no longer has the path, as after an edit.
pub fn siblings<'a>(
    symbols: &'a [DocumentSymbol],
    path: &[usize],
) -> (&'a [DocumentSymbol], usize) {
    let Some((last, parents)) = path.split_last() else {
        return (&[], 0);
    };
    let mut level = symbols;
    for index in parents {
        let Some(symbol) = level.get(*index) else {
            return (&[], 0);
        };
        level = &symbol.children;
    }
    (level, (*last).min(level.len().saturating_sub(1)))
}

fn top(uri: &ResourceUri) -> ResourceUri {
    let mut top = uri.clone();
    while let Some(parent) = top.parent() {
        top = parent;
    }
    top
}

fn root_label(root: &ResourceUri) -> String {
    let name = root.file_name();
    if name.is_empty() {
        "/".to_owned()
    } else {
        name
    }
}

fn same_directory(a: &ResourceUri, b: &ResourceUri) -> bool {
    a.is_within(b) && b.is_within(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uri(text: &str) -> ResourceUri {
        ResourceUri::parse(text).unwrap()
    }

    fn labels(segments: &[Segment]) -> Vec<&str> {
        segments
            .iter()
            .map(|segment| segment.label.as_str())
            .collect()
    }

    #[test]
    fn inside_a_root_the_first_segment_is_the_root_and_the_file_lists_its_folder() {
        let roots = [uri("file:///work/app")];
        let found = segments(&uri("file:///work/app/src/main.rs"), &roots, None);
        assert_eq!(labels(&found), ["app", "src", "main.rs"]);
        assert_eq!(found[0].directory, uri("file:///work/app"));
        assert_eq!(found[1].directory, uri("file:///work/app/src"));
        assert_eq!(found[2].directory, uri("file:///work/app/src"));
        assert!(!found[1].file && found[2].file);
    }

    #[test]
    fn the_innermost_of_nested_roots_wins() {
        let roots = [uri("file:///work"), uri("file:///work/app/")];
        let found = segments(&uri("file:///work/app/src/a.rs"), &roots, None);
        assert_eq!(labels(&found), ["app", "src", "a.rs"]);
    }

    #[test]
    fn a_file_at_a_roots_top_level_has_two_segments() {
        let roots = [uri("file:///work/app")];
        let found = segments(&uri("file:///work/app/Cargo%20.toml"), &roots, None);
        assert_eq!(labels(&found), ["app", "Cargo .toml"]);
        assert_eq!(found[1].directory, uri("file:///work/app"));
    }

    #[test]
    fn outside_roots_segments_run_from_home_or_the_filesystem_root() {
        let home = uri("file:///Users/me");
        let roots = [uri("file:///work/app")];
        let under_home = segments(&uri("file:///Users/me/notes/a.md"), &roots, Some(&home));
        assert_eq!(labels(&under_home), ["~", "notes", "a.md"]);
        assert_eq!(under_home[0].directory, home);
        let elsewhere = segments(&uri("file:///etc/hosts"), &roots, Some(&home));
        assert_eq!(labels(&elsewhere), ["/", "etc", "hosts"]);
        assert_eq!(elsewhere[0].directory, uri("file:///"));
        let top = segments(&uri("file:///hosts"), &[], None);
        assert_eq!(labels(&top), ["/", "hosts"]);
        assert_eq!(top[1].directory, uri("file:///"));
    }

    #[test]
    fn any_scheme_has_segments_and_home_applies_only_to_its_own_authority() {
        let home = uri("file:///Users/me");
        let found = segments(&uri("mem://w/a/b.txt"), &[uri("mem://w/a")], Some(&home));
        assert_eq!(labels(&found), ["a", "b.txt"]);
        let outside = segments(&uri("mem://w/a/b.txt"), &[], Some(&home));
        assert_eq!(labels(&outside), ["/", "a", "b.txt"]);
        assert_eq!(outside[0].directory, uri("mem://w/"));
    }

    fn symbol(
        name: &str,
        range: std::ops::Range<usize>,
        children: Vec<DocumentSymbol>,
    ) -> DocumentSymbol {
        DocumentSymbol {
            name: name.to_owned(),
            kind: SymbolKind::Function,
            name_range: range.start..range.start + 1,
            range,
            children,
        }
    }

    fn tree() -> Vec<DocumentSymbol> {
        vec![
            symbol(
                "a",
                0..10,
                vec![symbol("a1", 2..5, vec![]), symbol("a2", 5..9, vec![])],
            ),
            symbol("b", 10..20, vec![]),
        ]
    }

    #[test]
    fn the_symbol_chain_runs_from_the_outermost_symbol_to_the_innermost() {
        let symbols = tree();
        let chain = symbol_chain(&symbols, 6);
        let labels: Vec<_> = chain.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["a", "a2"]);
        assert_eq!(chain[1].path, [0, 1]);
        // A boundary belongs to the symbol that starts there.
        assert_eq!(symbol_chain(&symbols, 10)[0].label, "b");
        assert_eq!(symbol_chain(&symbols, 0).len(), 1);
        assert!(symbol_chain(&symbols, 20).is_empty());
        assert!(symbol_chain(&[], 3).is_empty());
    }

    #[test]
    fn siblings_are_the_symbols_of_the_same_parent() {
        let symbols = tree();
        let (found, index) = siblings(&symbols, &[0, 1]);
        assert_eq!((found.len(), index), (2, 1));
        assert_eq!(found[0].name, "a1");
        let (top, index) = siblings(&symbols, &[1]);
        assert_eq!((top.len(), index), (2, 1));
        // A path an edit removed has no siblings.
        assert!(siblings(&symbols, &[4, 0]).0.is_empty());
        assert!(siblings(&symbols, &[]).0.is_empty());
    }
}
