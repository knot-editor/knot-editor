//! File locations printed in a line of text (compiler errors, stack traces),
//! found by shape alone: whether a file exists is decided later.

use std::{
    ops::Range,
    path::{Component, Path, PathBuf},
};

use url::Url;

use crate::{
    files::{FileIndex, IgnorePolicy},
    filesystem::{FileSystemProvider, ResourceStat},
    resource::ResourceUri,
};

/// What a printed location names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileTarget {
    /// An absolute path, a relative path, or a `file:` URI, as written.
    Path(String),
    /// A package-qualified file whose root is unknown, such as
    /// `com/acme/Foo.java`.
    ClassSuffix(String),
}

/// A file location found in text: the bytes that spell it and what it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileLink {
    pub range: Range<usize>,
    pub target: FileTarget,
    /// 1-based.
    pub line: Option<u32>,
    /// 1-based.
    pub column: Option<u32>,
}

/// The file locations written in `text`, in order. With `clipped`, a location
/// that runs to the end of `text` is skipped, since the rest of it is not
/// shown.
///
/// A path is recognized when it has a slash or a file extension, and a
/// relative one only with a line number, so times and ratios stay text. With
/// `bare_paths`, a relative path needs no line number but must contain a
/// letter.
pub fn find_file_links(text: &str, clipped: bool, bare_paths: bool) -> Vec<FileLink> {
    let mut links = python_links(text);
    links.extend(java_links(text));
    links.extend(parenthesized_links(text));
    let special: Vec<Range<usize>> = links.iter().map(|link| link.range.clone()).collect();
    links.extend(
        generic_links(text, clipped, bare_paths)
            .into_iter()
            .filter(|link| !special.iter().any(|r| overlaps(r, &link.range))),
    );
    links.retain(|link| !(clipped && link.range.end == text.len()));
    links.sort_by_key(|link| link.range.start);
    links
}

/// Where a printed location may be found.
pub struct FileLinkSearch<'a> {
    /// The folder a relative path is tried in first: the terminal's current
    /// directory, or the folder of the document the text belongs to.
    pub base: Option<&'a Path>,
    /// The workspace folders, tried in order after the base folder, and
    /// the indexes that answer class-suffix lookups.
    pub folders: &'a [(ResourceUri, &'a FileIndex)],
    pub policy: &'a IgnorePolicy,
}

/// The existing files `target` names: none when it is missing or a directory,
/// several when a class suffix matches more than one file. A relative path
/// found in the base folder wins alone; otherwise every workspace
/// folder holding it counts.
pub async fn resolve_file_link(
    target: &FileTarget,
    search: &FileLinkSearch<'_>,
    provider: &dyn FileSystemProvider,
) -> Vec<ResourceUri> {
    match target {
        FileTarget::Path(text) => {
            let Some(path) = path_of(text) else {
                return Vec::new();
            };
            if path.is_absolute() {
                return existing(&[path], provider).await;
            }
            if let Some(base) = search.base {
                let found = existing(&[base.join(&path)], provider).await;
                if !found.is_empty() {
                    return found;
                }
            }
            let candidates: Vec<PathBuf> = search
                .folders
                .iter()
                .filter_map(|(root, _)| Some(root.as_url().to_file_path().ok()?.join(&path)))
                .collect();
            existing(&candidates, provider).await
        }
        FileTarget::ClassSuffix(suffix) => {
            let mut found = Vec::new();
            for (root, index) in search.folders {
                found.extend(
                    index
                        .find_suffix(root, suffix, search.policy)
                        .await
                        .unwrap_or_default(),
                );
            }
            found
        }
    }
}

/// The path a printed target spells: a `file:` URI's path or the text itself.
fn path_of(text: &str) -> Option<PathBuf> {
    if text.starts_with("file:") {
        return Url::parse(text).ok()?.to_file_path().ok();
    }
    Some(PathBuf::from(text))
}

/// The files among `paths`, in order, as normalized URIs.
async fn existing(paths: &[PathBuf], provider: &dyn FileSystemProvider) -> Vec<ResourceUri> {
    let mut found = Vec::new();
    for path in paths {
        let Ok(url) = Url::from_file_path(clean(path)) else {
            continue;
        };
        let uri = ResourceUri::from_url(url);
        if matches!(provider.stat(uri.clone()).await, Ok(ResourceStat::File(_)))
            && !found.contains(&uri)
        {
            found.push(uri);
        }
    }
    found
}

/// `path` without `.` and resolved `..` components.
fn clean(path: &Path) -> PathBuf {
    let mut cleaned = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                cleaned.pop();
            }
            other => cleaned.push(other),
        }
    }
    cleaned
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

fn digits_at(text: &str) -> Option<(u32, usize)> {
    let length = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    if length == 0 {
        return None;
    }
    Some((text[..length].parse().ok()?, length))
}

/// `File "/abs/x.py", line 12, in f`
fn python_links(text: &str) -> Vec<FileLink> {
    const OPEN: &str = "File \"";
    let mut links = Vec::new();
    for (at, _) in text.match_indices(OPEN) {
        let start = at + OPEN.len();
        let Some(length) = text[start..].find('"') else {
            continue;
        };
        let end = start + length;
        let Some(line) = text[end..]
            .strip_prefix("\", line ")
            .and_then(digits_at)
            .map(|(line, _)| line)
        else {
            continue;
        };
        if start < end {
            links.push(FileLink {
                range: start..end,
                target: FileTarget::Path(text[start..end].to_string()),
                line: Some(line),
                column: None,
            });
        }
    }
    links
}

/// `at com.acme.Foo.bar(Foo.java:42)`
fn java_links(text: &str) -> Vec<FileLink> {
    let mut links = Vec::new();
    for (open, _) in text.match_indices('(') {
        let name_start = text[..open]
            .char_indices()
            .rev()
            .find(|&(_, c)| {
                !(c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | '<' | '>' | '/'))
            })
            .map_or(0, |(i, c)| i + c.len_utf8());
        let name = &text[name_start..open];
        let name = name.rsplit('/').next().unwrap_or(name);
        let location = open + 1;
        let Some(colon) = text[location..].find(':') else {
            continue;
        };
        let file = &text[location..location + colon];
        let Some(stem) = file
            .strip_suffix(".java")
            .or_else(|| file.strip_suffix(".kt"))
            .filter(|stem| {
                !stem.is_empty() && !stem.contains(|c: char| !c.is_alphanumeric() && c != '_')
            })
        else {
            continue;
        };
        let digits = location + colon + 1;
        let Some((line, length)) = digits_at(&text[digits..]) else {
            continue;
        };
        if !text[digits + length..].starts_with(')') {
            continue;
        }
        let segments: Vec<&str> = name.split('.').collect();
        let [package @ .., class, _method] = segments.as_slice() else {
            continue;
        };
        if class.split('$').next() != Some(stem) || package.iter().any(|s| s.is_empty()) {
            continue;
        }
        let mut suffix = package.join("/");
        if !suffix.is_empty() {
            suffix.push('/');
        }
        suffix.push_str(file);
        links.push(FileLink {
            range: location..digits + length,
            target: FileTarget::ClassSuffix(suffix),
            line: Some(line),
            column: None,
        });
    }
    links
}

/// `src/a.ts(10,5)`, as printed by tsc and MSBuild.
fn parenthesized_links(text: &str) -> Vec<FileLink> {
    let mut links = Vec::new();
    for (open, _) in text.match_indices('(') {
        let start = text[..open]
            .char_indices()
            .rev()
            .find(|&(_, c)| c.is_whitespace() || c.is_control() || "\"'`<>()[]{}".contains(c))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let path = &text[start..open];
        if path.is_empty()
            || path.contains("://") && !path.starts_with("file://")
            || !has_extension(path)
        {
            continue;
        }
        let numbers = &text[open + 1..];
        let Some((line, line_length)) = digits_at(numbers) else {
            continue;
        };
        let mut length = line_length;
        let mut column = None;
        if let Some((value, column_length)) =
            numbers[length..].strip_prefix(',').and_then(digits_at)
        {
            column = Some(value);
            length += 1 + column_length;
        }
        if !numbers[length..].starts_with(')') {
            continue;
        }
        links.push(FileLink {
            range: start..open + 1 + length + 1,
            target: FileTarget::Path(path.to_string()),
            line: Some(line),
            column,
        });
    }
    links
}

/// `path:line[:column]` and `file:` URIs, as printed by cargo and Node.
fn generic_links(text: &str, clipped: bool, bare_paths: bool) -> Vec<FileLink> {
    let is_delimiter = |c: char| c.is_whitespace() || c.is_control() || "\"'`<>()[]{}".contains(c);
    let mut links = Vec::new();
    let mut offset = 0;
    for token in text.split(is_delimiter) {
        let start = offset;
        offset += token.len();
        // Skip the delimiter that ended this token.
        offset += text[offset..].chars().next().map_or(0, char::len_utf8);
        let token = token.trim_end_matches(|c| ".,;:!?".contains(c));
        if token.is_empty() || (clipped && start + token.len() == text.len()) {
            continue;
        }
        if token.contains("://") && !token.starts_with("file://") {
            continue;
        }
        let mut path = token;
        let mut numbers = Vec::new();
        while numbers.len() < 2 {
            let Some((rest, tail)) = path.rsplit_once(':') else {
                break;
            };
            let Some((number, _)) = digits_at(tail).filter(|&(_, l)| l == tail.len()) else {
                break;
            };
            if rest.is_empty() {
                break;
            }
            numbers.push(number);
            path = rest;
        }
        numbers.reverse();
        let (line, column) = (numbers.first().copied(), numbers.get(1).copied());
        let absolute = path.starts_with('/') || path.starts_with("file://");
        if !path.contains(|c: char| c.is_alphanumeric())
            || (line.is_none() && !absolute) && !bare_paths
        {
            continue;
        }
        if line.is_none() && !absolute && !path.contains(char::is_alphabetic) {
            continue;
        }
        if !path.contains('/') && !has_extension(path) {
            continue;
        }
        links.push(FileLink {
            range: start..start + token.len(),
            target: FileTarget::Path(path.to_string()),
            line,
            column,
        });
    }
    links
}

/// Whether the last path segment ends in `.ext` with a letter in the extension,
/// which leaves out version numbers.
fn has_extension(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').is_some_and(|(stem, ext)| {
        !stem.is_empty()
            && ext.chars().all(|c| c.is_ascii_alphanumeric())
            && ext.chars().any(|c| c.is_ascii_alphabetic())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(String, Option<u32>, Option<u32>)> {
        find_file_links(text, false, false)
            .into_iter()
            .map(|link| {
                let target = match link.target {
                    FileTarget::Path(p) | FileTarget::ClassSuffix(p) => p,
                };
                (target, link.line, link.column)
            })
            .collect()
    }

    fn at(path: &str, line: u32, column: Option<u32>) -> (String, Option<u32>, Option<u32>) {
        (path.to_string(), Some(line), column)
    }

    #[test]
    fn cargo_error_location() {
        let text = "  --> src/main.rs:3:5";
        assert_eq!(found(text), [at("src/main.rs", 3, Some(5))]);
        let link = &find_file_links(text, false, false)[0];
        assert_eq!(&text[link.range.clone()], "src/main.rs:3:5");
    }

    #[test]
    fn node_frames_with_paths_and_file_urls() {
        assert_eq!(
            found("    at Object.<anonymous> (/abs/x.js:10:5)"),
            [at("/abs/x.js", 10, Some(5))]
        );
        assert_eq!(
            found("    at file:///abs/x.mjs:10:5"),
            [at("file:///abs/x.mjs", 10, Some(5))]
        );
        assert_eq!(
            found("    at async fn (file:///abs/x.mjs:7:11)"),
            [at("file:///abs/x.mjs", 7, Some(11))]
        );
    }

    #[test]
    fn parenthesized_line_and_column() {
        let text = "src/a.ts(10,5): error TS2322";
        assert_eq!(found(text), [at("src/a.ts", 10, Some(5))]);
        assert_eq!(
            &text[find_file_links(text, false, false)[0].range.clone()],
            "src/a.ts(10,5)"
        );
        assert_eq!(found("Program.cs(7)"), [at("Program.cs", 7, None)]);
        assert!(found("call foo(10, 5)").is_empty());
    }

    #[test]
    fn python_traceback_frame() {
        let text = "  File \"/abs/x.py\", line 12, in f";
        assert_eq!(found(text), [at("/abs/x.py", 12, None)]);
        let link = &find_file_links(text, false, false)[0];
        assert_eq!(&text[link.range.clone()], "/abs/x.py");
    }

    #[test]
    fn java_stack_frames_become_class_suffixes() {
        let text = "\tat com.acme.Foo.bar(Foo.java:42)";
        let links = find_file_links(text, false, false);
        assert_eq!(links.len(), 1);
        assert_eq!(
            links[0].target,
            FileTarget::ClassSuffix("com/acme/Foo.java".into())
        );
        assert_eq!(links[0].line, Some(42));
        assert_eq!(&text[links[0].range.clone()], "Foo.java:42");
        assert_eq!(
            find_file_links(
                "at java.base/java.util.Map$Entry.get(Map.java:9)",
                false,
                false
            )[0]
            .target,
            FileTarget::ClassSuffix("java/util/Map.java".into())
        );
        assert_eq!(
            find_file_links("at Main.main(Main.java:3)", false, false)[0].target,
            FileTarget::ClassSuffix("Main.java".into())
        );
    }

    #[test]
    fn trailing_punctuation_is_left_out() {
        assert_eq!(found("see src/lib.rs:10."), [at("src/lib.rs", 10, None)]);
        assert_eq!(
            found("src/lib.rs:10:2: error"),
            [at("src/lib.rs", 10, Some(2))]
        );
        assert_eq!(
            found("opened /tmp/a.txt, then"),
            [("/tmp/a.txt".into(), None, None)]
        );
    }

    #[test]
    fn bare_relative_paths_need_the_option() {
        let bare = |text: &str| -> Vec<String> {
            find_file_links(text, false, true)
                .into_iter()
                .map(|link| text[link.range].to_string())
                .collect()
        };
        assert_eq!(bare("see docs/roadmap.md now"), ["docs/roadmap.md"]);
        assert_eq!(bare("open Cargo.toml."), ["Cargo.toml"]);
        assert!(find_file_links("see docs/roadmap.md now", false, false).is_empty());
        for text in ["at 10:30", "ratio 3/4", "version 1.2.3", "7:45:10"] {
            assert!(bare(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn plain_text_is_not_a_location() {
        for text in [
            "12:30:15 started",
            "ratio 1:2",
            "version 1.2.3:4",
            "listening on localhost:8080",
            "see https://example.test/a/b.html:80",
            "README.md",
            "and/or",
            "e.g. this",
            "// comment",
        ] {
            assert!(found(text).is_empty(), "{text:?}: {:?}", found(text));
        }
    }

    #[test]
    fn clipped_text_skips_a_location_running_to_its_end() {
        assert!(find_file_links("at src/main.rs:3", true, false).is_empty());
        assert_eq!(find_file_links("src/main.rs:3 x", true, false).len(), 1);
    }

    #[test]
    fn ranges_are_byte_offsets_into_the_text() {
        let text = "界 src/界.rs:4 x";
        let links = find_file_links(text, false, false);
        assert_eq!(links.len(), 1);
        assert_eq!(&text[links[0].range.clone()], "src/界.rs:4");
    }

    mod resolve {
        use super::super::*;
        use crate::filesystem::LocalFileSystemProvider;

        struct Fixture {
            dir: tempfile::TempDir,
            provider: LocalFileSystemProvider,
        }

        impl Fixture {
            fn new(files: &[&str]) -> Self {
                let dir = tempfile::tempdir().unwrap();
                for file in files {
                    let path = dir.path().join(file);
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    std::fs::write(path, "x").unwrap();
                }
                Self {
                    dir,
                    provider: LocalFileSystemProvider::unrestricted(),
                }
            }

            fn path(&self, relative: &str) -> PathBuf {
                self.dir.path().canonicalize().unwrap().join(relative)
            }

            fn uri(&self, relative: &str) -> ResourceUri {
                ResourceUri::from_url(Url::from_file_path(self.path(relative)).unwrap())
            }

            fn resolve(
                &self,
                target: FileTarget,
                base: Option<&str>,
                folders: &[&str],
            ) -> Vec<ResourceUri> {
                pollster::block_on(async {
                    let policy = IgnorePolicy::default();
                    let mut indexes = Vec::new();
                    for folder in folders {
                        let root = self.uri(folder);
                        let index = FileIndex::new(
                            Arc::new(LocalFileSystemProvider::unrestricted()),
                            root.clone(),
                        );
                        index.scan(policy.clone()).await;
                        indexes.push((root, index));
                    }
                    let folders: Vec<_> = indexes
                        .iter()
                        .map(|(root, index)| (root.clone(), index))
                        .collect();
                    let base = base.map(|base| self.path(base));
                    let search = FileLinkSearch {
                        base: base.as_deref(),
                        folders: &folders,
                        policy: &policy,
                    };
                    resolve_file_link(&target, &search, &self.provider).await
                })
            }
        }

        use std::sync::Arc;

        fn path(text: &str) -> FileTarget {
            FileTarget::Path(text.to_owned())
        }

        #[test]
        fn base_folder_wins_over_workspace_folders() {
            let f = Fixture::new(&["a/src/main.rs", "b/src/main.rs"]);
            assert_eq!(
                f.resolve(path("src/main.rs"), Some("a"), &["a", "b"]),
                [f.uri("a/src/main.rs")]
            );
        }

        #[test]
        fn workspace_folders_are_the_fallback() {
            let f = Fixture::new(&["a/x.rs", "b/src/main.rs"]);
            assert_eq!(
                f.resolve(path("src/main.rs"), Some("a"), &["a", "b"]),
                [f.uri("b/src/main.rs")]
            );
            assert_eq!(
                f.resolve(path("./src/../src/main.rs"), None, &["b"]),
                [f.uri("b/src/main.rs")]
            );
        }

        #[test]
        fn a_path_in_several_folders_is_ambiguous() {
            let f = Fixture::new(&["a/src/main.rs", "b/src/main.rs"]);
            assert_eq!(f.resolve(path("src/main.rs"), None, &["a", "b"]).len(), 2);
        }

        #[test]
        fn absolute_paths_and_file_uris_resolve_as_written() {
            let f = Fixture::new(&["a/x.py"]);
            let absolute = f.path("a/x.py");
            assert_eq!(
                f.resolve(path(absolute.to_str().unwrap()), None, &[]),
                [f.uri("a/x.py")]
            );
            let uri = f.uri("a/x.py").as_url().to_string();
            assert_eq!(f.resolve(path(&uri), None, &[]), [f.uri("a/x.py")]);
        }

        #[test]
        fn missing_files_and_directories_resolve_to_nothing() {
            let f = Fixture::new(&["a/src/main.rs"]);
            assert!(
                f.resolve(path("src/other.rs"), Some("a"), &["a"])
                    .is_empty()
            );
            assert!(f.resolve(path("src"), Some("a"), &["a"]).is_empty());
            assert!(
                f.resolve(path("file:///nowhere/x.rs"), None, &[])
                    .is_empty()
            );
        }

        #[test]
        fn class_suffixes_resolve_through_the_index() {
            let f = Fixture::new(&[
                "m1/src/com/acme/Foo.java",
                "m2/src/com/acme/Foo.java",
                "m1/src/com/acme/Bar.java",
                "m1/src/com/acme/NotFoo.java",
            ]);
            let suffix = |text: &str| FileTarget::ClassSuffix(text.to_owned());
            assert_eq!(
                f.resolve(suffix("com/acme/Bar.java"), None, &["m1", "m2"]),
                [f.uri("m1/src/com/acme/Bar.java")]
            );
            assert_eq!(
                f.resolve(suffix("com/acme/Foo.java"), None, &["m1", "m2"])
                    .len(),
                2
            );
            assert!(f.resolve(suffix("com/acme/Foo.java"), None, &[]).is_empty());
        }
    }
}
