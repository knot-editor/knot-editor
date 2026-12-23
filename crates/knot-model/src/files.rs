//! The extension file API: read, list, and stat through the registered
//! resource providers.
//!
//! Every operation reads the stored resource. Open documents and their unsaved
//! edits are never consulted.

#[cfg(test)]
mod equivalence;
mod ignore;
mod index;
mod search;
mod text_search;

use ignore::{Classifier, Scope, Visibility, segments};
pub use ignore::{DEFAULT_HIDDEN, IgnorePolicy};
pub use index::{FileIndex, IndexSubscription};
pub use search::{Search, SearchHit, SearchResults};
pub use text_search::{
    FileFilter, TextQuery, TextSearch, TextSearchError, TextSearchFile, TextSearchLine,
    search_text, search_text_in, search_texts,
};

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use futures::{StreamExt, stream::FuturesUnordered};

use crate::{
    filesystem::{
        FileBatch, FileSystemProvider, FileSystemProviderRegistry, ResourceEntry, ResourceError,
        ResourceKind, ResourceStat,
    },
    matching::Query,
    open::{OpenResourceError, enumerate_directory},
    resource::ResourceUri,
};

/// How many directories a walk reads at once.
const WALK_CONCURRENCY: usize = 16;

fn parse(uri: &str) -> Result<ResourceUri, ResourceError> {
    ResourceUri::parse(uri).map_err(|error| ResourceError::InvalidUri {
        uri: uri.to_owned(),
        reason: error.to_string(),
    })
}

/// The normalized form of `uri` according to its provider.
pub async fn normalize(
    providers: &FileSystemProviderRegistry,
    uri: &str,
) -> Result<ResourceUri, ResourceError> {
    providers.normalize(parse(uri)?).await
}

/// The file's text, decoded as UTF-8 without a leading byte-order mark.
pub async fn read_text(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
) -> Result<String, OpenResourceError> {
    let uri = providers.normalize(parse(uri)?).await?;
    let provider = providers.provider(&uri)?;
    match provider.stat(uri.clone()).await? {
        ResourceStat::Missing => Err(ResourceError::NotFound { uri }.into()),
        ResourceStat::Directory => Err(ResourceError::WrongKind {
            uri,
            expected: ResourceKind::File,
            actual: ResourceKind::Directory,
        }
        .into()),
        ResourceStat::File(_) => {
            let file = provider.read(uri.clone()).await?;
            let mut text = String::from_utf8(file.bytes)
                .map_err(|_| OpenResourceError::InvalidUtf8 { uri })?;
            if text.starts_with('\u{feff}') {
                text.remove(0);
            }
            Ok(text)
        }
    }
}

/// One entry of a listing, with whether the ignore policy ignores it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ListedEntry {
    pub entry: ResourceEntry,
    pub ignored: bool,
}

/// The entries of exactly one directory, in provider order, without those the
/// policy hides. Entries of an ignored directory are ignored.
pub async fn list(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
    policy: &IgnorePolicy,
) -> Result<Vec<ListedEntry>, ResourceError> {
    let uri = providers.normalize(parse(uri)?).await?;
    let entries = enumerate_directory(providers.clone(), uri.clone()).await?;
    let classifier = Classifier::new(providers.provider(&uri)?, &uri, policy);
    let (scope, inherited) = classifier.resolve(&uri).await;
    let mut listed = Vec::with_capacity(entries.len());
    for entry in entries {
        let is_dir = entry.kind == ResourceKind::Directory;
        match classifier.entry(&scope, &entry.name, is_dir) {
            Visibility::Hidden => {}
            own => listed.push(ListedEntry {
                ignored: own == Visibility::Ignored || inherited != Visibility::Visible,
                entry,
            }),
        }
    }
    Ok(listed)
}

/// What one directory of a walk contributes.
struct Visited {
    directory: ResourceUri,
    files: Vec<ResourceEntry>,
    /// The directories to enter: location, the scope of their parent, name.
    directories: Vec<(ResourceUri, Arc<Scope>, String)>,
}

/// Reads one directory of a walk and classifies its entries. `entered` is the
/// parent's scope and the directory's name, or `None` when the scope is
/// already the directory's own.
async fn visit(
    provider: Arc<dyn FileSystemProvider>,
    classifier: Arc<Classifier>,
    uri: ResourceUri,
    scope: Arc<Scope>,
    name: Option<String>,
) -> Result<Visited, ResourceError> {
    let entries = provider.enumerate(uri.clone()).await?;
    let scope = match name {
        Some(name) => Arc::new(classifier.descend(&scope, &name, &uri, &entries).await),
        None => scope,
    };
    let mut visited = Visited {
        directory: uri,
        files: Vec::new(),
        directories: Vec::new(),
    };
    for entry in entries {
        let is_dir = entry.kind == ResourceKind::Directory;
        if classifier.entry(&scope, &entry.name, is_dir) != Visibility::Visible {
            continue;
        }
        if !is_dir {
            visited.files.push(entry);
        } else if !entry.symlink {
            visited
                .directories
                .push((entry.uri, scope.clone(), entry.name));
        }
    }
    Ok(visited)
}

/// Every file below the directory, at any depth, that the policy neither hides
/// nor ignores. Ignored and hidden directories are not entered, symlinked
/// directories are not followed, and directories that cannot be read are
/// skipped. The order is unspecified.
pub async fn walk(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
    policy: &IgnorePolicy,
) -> Result<Vec<ResourceEntry>, ResourceError> {
    let mut files = Vec::new();
    walk_each(providers, uri, policy, |_, found| {
        files.extend(found);
        true
    })
    .await?;
    Ok(files)
}

/// Walks the files [`walk`] finds, handing each directory that has any to
/// `each`, with its files, as soon as it is read. The walk stops once `each`
/// returns `false`.
async fn walk_each(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
    policy: &IgnorePolicy,
    mut each: impl FnMut(ResourceUri, Vec<ResourceEntry>) -> bool,
) -> Result<(), ResourceError> {
    let uri = providers.normalize(parse(uri)?).await?;
    let provider = providers.provider(&uri)?;
    let classifier = Arc::new(Classifier::new(provider.clone(), &uri, policy));
    let (scope, visibility) = classifier.resolve(&uri).await;
    if visibility != Visibility::Visible {
        return Ok(());
    }
    // Directories are read and classified concurrently, because each read is a
    // provider round trip.
    let visit = |directory: ResourceUri, scope: Arc<Scope>, name: Option<String>| {
        visit(provider.clone(), classifier.clone(), directory, scope, name)
    };
    let mut pending = FuturesUnordered::new();
    pending.push(visit(uri, Arc::new(scope), None));
    let mut first = true;
    let mut waiting = Vec::new();
    while let Some(visited) = pending.next().await {
        match visited {
            Ok(visited) => {
                waiting.extend(visited.directories);
                if !visited.files.is_empty() && !each(visited.directory, visited.files) {
                    return Ok(());
                }
            }
            Err(error) if first => return Err(error),
            Err(_) => {}
        }
        first = false;
        while pending.len() < WALK_CONCURRENCY {
            let Some((directory, scope, name)) = waiting.pop() else {
                break;
            };
            pending.push(visit(directory, scope, Some(name)));
        }
    }
    Ok(())
}

/// The files [`walk`] finds, in path order: paths compare segment by segment,
/// so what a directory holds comes before the file `a.txt` beside `a/`.
/// Consecutive files of one directory share a batch. Setting `cancel` stops
/// the walk, which then returns only part of the files.
pub async fn walk_batches(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
    policy: &IgnorePolicy,
    cancel: &AtomicBool,
) -> Result<Vec<FileBatch>, ResourceError> {
    let mut directories = Vec::new();
    let mut files = Vec::new();
    walk_each(providers, uri, policy, |directory, found| {
        files.extend(found.into_iter().map(|file| (directories.len(), file.name)));
        directories.push((segments(&directory), directory));
        !cancel.load(Ordering::Relaxed)
    })
    .await?;
    files.sort_unstable_by(|(a, a_name), (b, b_name)| {
        if a == b {
            return a_name.cmp(b_name);
        }
        let path = |directory: usize, name| directories[directory].0.iter().chain([name]);
        path(*a, a_name).cmp(path(*b, b_name))
    });
    Ok(files
        .chunk_by_mut(|(a, _), (b, _)| a == b)
        .map(|files| FileBatch {
            directory: directories[files[0].0].1.clone(),
            names: files
                .iter_mut()
                .map(|(_, name)| std::mem::take(name))
                .collect(),
        })
        .collect())
}

/// The best `limit` visible files below the directory that match `query`, by
/// walking the disk. The index answers the same without reading it.
pub async fn search(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
    query: &Query,
    limit: usize,
    policy: &IgnorePolicy,
) -> Result<SearchResults, ResourceError> {
    let mut search = Search::new(query, limit);
    offer(providers, uri, policy, &mut search).await?;
    Ok(search.finish())
}

/// Begins the directory in `search` and offers the visible files below it, by
/// walking the disk.
pub async fn offer(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
    policy: &IgnorePolicy,
    search: &mut Search<'_>,
) -> Result<(), ResourceError> {
    let directory = providers.normalize(parse(uri)?).await?;
    let depth = segments(&directory).len();
    let files = walk(providers, uri, policy).await?;
    search.begin(directory);
    for file in files {
        let path = segments(&file.uri)[depth..].join("/");
        search.offer(&path, path.len() - file.name.len());
    }
    Ok(())
}

/// Whether the policy hides or ignores the resource, or any directory above it
/// inside its repository. A missing resource is judged as a file.
pub async fn is_ignored(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
    policy: &IgnorePolicy,
) -> Result<bool, ResourceError> {
    let uri = providers.normalize(parse(uri)?).await?;
    let provider = providers.provider(&uri)?;
    let Some(name) = segments(&uri).pop() else {
        return Ok(false);
    };
    let is_dir = provider.stat(uri.clone()).await? == ResourceStat::Directory;
    let mut parent = uri.as_url().clone();
    parent
        .path_segments_mut()
        .map_err(|_| ResourceError::InvalidUri {
            uri: uri.to_string(),
            reason: "URI cannot contain hierarchical path segments".into(),
        })?
        .pop();
    let parent = ResourceUri::from_url(parent);
    let classifier = Classifier::new(provider, &parent, policy);
    let (scope, inherited) = classifier.resolve(&parent).await;
    let own = classifier.entry(&scope, &name, is_dir);
    Ok(own.max(inherited) != Visibility::Visible)
}

/// What the resource is, with the version of a file.
pub async fn stat(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
) -> Result<ResourceStat, ResourceError> {
    let uri = providers.normalize(parse(uri)?).await?;
    providers.provider(&uri)?.stat(uri).await
}

/// Creates an empty file, and any missing parent directories. Returns the
/// normalized URI.
pub async fn create_file(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
) -> Result<ResourceUri, ResourceError> {
    let uri = providers.normalize(parse(uri)?).await?;
    let provider = providers.provider(&uri)?;
    ensure_parent(provider.as_ref(), &uri).await?;
    provider.create(uri.clone(), Vec::new()).await?;
    Ok(uri)
}

/// Writes `text` to a file, replacing it or creating it and any missing parent
/// directories. Returns the normalized URI.
pub async fn write_text(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
    text: &str,
) -> Result<ResourceUri, ResourceError> {
    let uri = providers.normalize(parse(uri)?).await?;
    let provider = providers.provider(&uri)?;
    match provider.stat(uri.clone()).await? {
        ResourceStat::Missing => {
            ensure_parent(provider.as_ref(), &uri).await?;
            provider
                .create(uri.clone(), text.as_bytes().to_vec())
                .await?;
        }
        ResourceStat::File(_) => {
            let existing = provider.read(uri.clone()).await?;
            provider
                .replace(uri.clone(), existing.version, text.as_bytes().to_vec())
                .await?;
        }
        ResourceStat::Directory => {
            return Err(ResourceError::WrongKind {
                uri,
                expected: ResourceKind::File,
                actual: ResourceKind::Directory,
            });
        }
    }
    Ok(uri)
}

/// Creates a directory, and any missing parents. Returns the normalized URI.
pub async fn create_directory(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
) -> Result<ResourceUri, ResourceError> {
    let uri = providers.normalize(parse(uri)?).await?;
    providers
        .provider(&uri)?
        .create_directory(uri.clone())
        .await?;
    Ok(uri)
}

/// Moves a file or directory tree to a destination that does not exist,
/// creating its missing parents. Returns the normalized URIs.
pub async fn rename(
    providers: Arc<FileSystemProviderRegistry>,
    from: &str,
    to: &str,
) -> Result<(ResourceUri, ResourceUri), ResourceError> {
    let from = providers.normalize(parse(from)?).await?;
    let to = providers.normalize(parse(to)?).await?;
    if from.scheme() != to.scheme() {
        return Err(ResourceError::InvalidUri {
            uri: to.to_string(),
            reason: "a resource cannot move to another scheme".into(),
        });
    }
    if to.is_within(&from) && to != from {
        return Err(ResourceError::InvalidUri {
            uri: to.to_string(),
            reason: "a resource cannot move into itself".into(),
        });
    }
    let provider = providers.provider(&from)?;
    if provider.stat(to.clone()).await? != ResourceStat::Missing {
        return Err(ResourceError::AlreadyExists { uri: to });
    }
    ensure_parent(provider.as_ref(), &to).await?;
    provider.rename(from.clone(), to.clone()).await?;
    Ok((from, to))
}

/// Copies a file or directory tree to a destination that does not exist,
/// creating its missing parents. Returns the normalized destination.
pub async fn copy(
    providers: Arc<FileSystemProviderRegistry>,
    from: &str,
    to: &str,
) -> Result<ResourceUri, ResourceError> {
    let from = providers.normalize(parse(from)?).await?;
    let to = providers.normalize(parse(to)?).await?;
    if from.scheme() != to.scheme() {
        return Err(ResourceError::InvalidUri {
            uri: to.to_string(),
            reason: "a resource cannot be copied to another scheme".into(),
        });
    }
    if to.is_within(&from) {
        return Err(ResourceError::InvalidUri {
            uri: to.to_string(),
            reason: "a resource cannot be copied into itself".into(),
        });
    }
    let provider = providers.provider(&from)?;
    if provider.stat(from.clone()).await? == ResourceStat::Missing {
        return Err(ResourceError::NotFound { uri: from });
    }
    if provider.stat(to.clone()).await? != ResourceStat::Missing {
        return Err(ResourceError::AlreadyExists { uri: to });
    }
    ensure_parent(provider.as_ref(), &to).await?;
    provider.copy(from, to.clone()).await?;
    Ok(to)
}

/// Deletes a file or directory tree, to the trash unless `permanent`. Returns
/// the normalized URI.
pub async fn delete(
    providers: Arc<FileSystemProviderRegistry>,
    uri: &str,
    permanent: bool,
) -> Result<ResourceUri, ResourceError> {
    let uri = providers.normalize(parse(uri)?).await?;
    providers
        .provider(&uri)?
        .delete(uri.clone(), permanent)
        .await?;
    Ok(uri)
}

async fn ensure_parent(
    provider: &dyn FileSystemProvider,
    uri: &ResourceUri,
) -> Result<(), ResourceError> {
    let Some(parent) = uri.parent() else {
        return Ok(());
    };
    match provider.stat(parent.clone()).await? {
        ResourceStat::Directory => Ok(()),
        ResourceStat::File(_) => Err(ResourceError::WrongKind {
            uri: parent,
            expected: ResourceKind::Directory,
            actual: ResourceKind::File,
        }),
        ResourceStat::Missing => match provider.create_directory(parent).await {
            Err(ResourceError::AlreadyExists { .. }) => Ok(()),
            result => result,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filesystem::MemoryFileSystemProvider;

    fn fixture() -> Arc<FileSystemProviderRegistry> {
        let provider = Arc::new(
            MemoryFileSystemProvider::new(ResourceUri::parse("mem://f/").unwrap()).unwrap(),
        );
        let seed = |path: &str, bytes: &[u8]| {
            provider
                .seed_file(ResourceUri::parse(path).unwrap(), bytes)
                .unwrap()
        };
        seed("mem://f/notes.txt", b"hello");
        seed("mem://f/bom.txt", b"\xef\xbb\xbfhello");
        seed("mem://f/invalid.txt", &[0xff]);
        provider
            .seed_directory(ResourceUri::parse("mem://f/src").unwrap())
            .unwrap();
        seed("mem://f/src/lib.rs", b"fn main() {}");
        let mut providers = FileSystemProviderRegistry::default();
        providers.register("mem", provider).unwrap();
        Arc::new(providers)
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        pollster::block_on(future)
    }

    #[test]
    fn read_text_decodes_and_drops_one_leading_bom() {
        let providers = fixture();
        assert_eq!(
            run(read_text(providers.clone(), "mem://f/notes.txt")).unwrap(),
            "hello"
        );
        assert_eq!(
            run(read_text(providers, "mem://f/bom.txt")).unwrap(),
            "hello"
        );
    }

    #[test]
    fn read_text_reports_each_failure() {
        let providers = fixture();
        assert!(matches!(
            run(read_text(providers.clone(), "not a uri")),
            Err(OpenResourceError::Provider(
                ResourceError::InvalidUri { .. }
            ))
        ));
        assert!(matches!(
            run(read_text(providers.clone(), "other://f/x")),
            Err(OpenResourceError::Provider(
                ResourceError::ProviderNotFound { .. }
            ))
        ));
        assert!(matches!(
            run(read_text(providers.clone(), "mem://f/missing")),
            Err(OpenResourceError::Provider(ResourceError::NotFound { .. }))
        ));
        assert!(matches!(
            run(read_text(providers.clone(), "mem://f/src")),
            Err(OpenResourceError::Provider(ResourceError::WrongKind { .. }))
        ));
        assert!(matches!(
            run(read_text(providers, "mem://f/invalid.txt")),
            Err(OpenResourceError::InvalidUtf8 { .. })
        ));
    }

    #[test]
    fn list_returns_one_directory_and_rejects_files_and_missing() {
        let providers = fixture();
        let mut names = run(list(
            providers.clone(),
            "mem://f/",
            &IgnorePolicy::default(),
        ))
        .unwrap()
        .into_iter()
        .map(|listed| (listed.entry.name, listed.entry.kind))
        .collect::<Vec<_>>();
        names.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            names,
            [
                ("bom.txt".to_owned(), ResourceKind::File),
                ("invalid.txt".to_owned(), ResourceKind::File),
                ("notes.txt".to_owned(), ResourceKind::File),
                ("src".to_owned(), ResourceKind::Directory),
            ]
        );
        assert!(matches!(
            run(list(
                providers.clone(),
                "mem://f/notes.txt",
                &IgnorePolicy::default()
            )),
            Err(ResourceError::WrongKind { .. })
        ));
        assert!(matches!(
            run(list(
                providers.clone(),
                "mem://f/missing",
                &IgnorePolicy::default()
            )),
            Err(ResourceError::NotFound { .. })
        ));
        assert!(matches!(
            run(list(providers, "nonsense", &IgnorePolicy::default())),
            Err(ResourceError::InvalidUri { .. })
        ));
    }

    #[test]
    fn walk_reports_a_root_that_is_not_a_directory() {
        let providers = fixture();
        let policy = IgnorePolicy::default();
        assert!(matches!(
            run(walk(providers.clone(), "mem://f/notes.txt", &policy)),
            Err(ResourceError::WrongKind { .. })
        ));
        assert!(matches!(
            run(walk(providers, "mem://f/missing", &policy)),
            Err(ResourceError::NotFound { .. })
        ));
    }

    #[test]
    fn stat_reports_kinds_missing_resources_and_file_versions() {
        let providers = fixture();
        let version = || match run(stat(providers.clone(), "mem://f/notes.txt")).unwrap() {
            ResourceStat::File(version) => version.to_string(),
            other => panic!("not a file: {other:?}"),
        };
        let before = version();
        assert_eq!(version(), before);
        run(write_text(providers.clone(), "mem://f/notes.txt", "new")).unwrap();
        assert_ne!(version(), before);
        assert_eq!(
            run(stat(providers.clone(), "mem://f/src")).unwrap(),
            ResourceStat::Directory
        );
        assert_eq!(
            run(stat(providers.clone(), "mem://f/missing")).unwrap(),
            ResourceStat::Missing
        );
        assert!(matches!(
            run(stat(providers, "nonsense")),
            Err(ResourceError::InvalidUri { .. })
        ));
    }

    #[test]
    fn create_file_and_directory_make_missing_parents() {
        let providers = fixture();
        let created = run(create_file(providers.clone(), "mem://f/a/b/new.txt")).unwrap();
        assert_eq!(created.to_string(), "mem://f/a/b/new.txt");
        assert_eq!(
            run(read_text(providers.clone(), "mem://f/a/b/new.txt")).unwrap(),
            ""
        );
        assert!(matches!(
            run(create_file(providers.clone(), "mem://f/a/b/new.txt")),
            Err(ResourceError::AlreadyExists { .. })
        ));
        assert!(matches!(
            run(create_file(providers.clone(), "mem://f/notes.txt/inside")),
            Err(ResourceError::WrongKind { .. })
        ));
        run(create_directory(providers.clone(), "mem://f/c/d")).unwrap();
        assert_eq!(
            run(stat(providers.clone(), "mem://f/c/d")).unwrap(),
            ResourceStat::Directory
        );
        assert!(matches!(
            run(create_directory(providers, "mem://f/c/d")),
            Err(ResourceError::AlreadyExists { .. })
        ));
    }

    #[test]
    fn rename_creates_parents_and_refuses_clobbering_and_cycles() {
        let providers = fixture();
        let (from, to) = run(rename(
            providers.clone(),
            "mem://f/notes.txt",
            "mem://f/x/y/moved.txt",
        ))
        .unwrap();
        assert_eq!(from.to_string(), "mem://f/notes.txt");
        assert_eq!(to.to_string(), "mem://f/x/y/moved.txt");
        assert_eq!(
            run(stat(providers.clone(), "mem://f/notes.txt")).unwrap(),
            ResourceStat::Missing
        );
        assert!(matches!(
            run(rename(
                providers.clone(),
                "mem://f/bom.txt",
                "mem://f/x/y/moved.txt"
            )),
            Err(ResourceError::AlreadyExists { .. })
        ));
        assert!(matches!(
            run(rename(providers.clone(), "mem://f/x", "mem://f/x/y/inside")),
            Err(ResourceError::InvalidUri { .. })
        ));
        assert!(matches!(
            run(rename(providers, "mem://f/missing", "mem://f/elsewhere")),
            Err(ResourceError::NotFound { .. })
        ));
    }

    #[test]
    fn copy_duplicates_trees_and_refuses_clobbering_and_cycles() {
        let providers = fixture();
        let to = run(copy(providers.clone(), "mem://f/src", "mem://f/x/y/dup")).unwrap();
        assert_eq!(to.to_string(), "mem://f/x/y/dup");
        assert_eq!(
            run(read_text(providers.clone(), "mem://f/x/y/dup/lib.rs")).unwrap(),
            "fn main() {}"
        );
        assert_eq!(
            run(read_text(providers.clone(), "mem://f/src/lib.rs")).unwrap(),
            "fn main() {}"
        );
        run(copy(
            providers.clone(),
            "mem://f/notes.txt",
            "mem://f/n2.txt",
        ))
        .unwrap();
        assert!(matches!(
            run(copy(providers.clone(), "mem://f/bom.txt", "mem://f/n2.txt")),
            Err(ResourceError::AlreadyExists { .. })
        ));
        assert!(matches!(
            run(copy(providers.clone(), "mem://f/src", "mem://f/src/inside")),
            Err(ResourceError::InvalidUri { .. })
        ));
        assert!(matches!(
            run(copy(providers, "mem://f/missing", "mem://f/elsewhere")),
            Err(ResourceError::NotFound { .. })
        ));
    }

    #[test]
    fn delete_removes_a_file_or_a_tree() {
        let providers = fixture();
        run(delete(providers.clone(), "mem://f/notes.txt", false)).unwrap();
        run(delete(providers.clone(), "mem://f/src", true)).unwrap();
        assert_eq!(
            run(stat(providers.clone(), "mem://f/src")).unwrap(),
            ResourceStat::Missing
        );
        assert!(matches!(
            run(delete(providers, "mem://f/src", true)),
            Err(ResourceError::NotFound { .. })
        ));
    }
}
