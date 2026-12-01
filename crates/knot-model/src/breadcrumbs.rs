//! The path segments an editor's breadcrumb strip shows.

use crate::resource::ResourceUri;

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
}
