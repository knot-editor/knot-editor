use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
    },
};

use super::{
    FileSystemProvider, ProviderFuture, ResourceEntry, ResourceError, ResourceFile, ResourceKind,
    ResourceStat, ResourceVersion, WatchEvent, WatchGuard, WatchSink, child_uri,
    validate_and_normalize_uri,
};
use crate::resource::ResourceUri;

#[derive(Clone, Default)]
struct MemoryDirectory {
    children: BTreeMap<String, MemoryNode>,
}

#[derive(Clone)]
enum MemoryNode {
    File(ResourceFile),
    Directory(MemoryDirectory),
}

struct MemoryWatcher {
    id: u64,
    uri: ResourceUri,
    recursive: bool,
    sink: WatchSink,
}

type MemoryWatchers = Arc<Mutex<Vec<MemoryWatcher>>>;

struct MemoryWatchGuard {
    id: u64,
    watchers: MemoryWatchers,
}

impl Drop for MemoryWatchGuard {
    fn drop(&mut self) {
        self.watchers
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .retain(|watcher| watcher.id != self.id);
    }
}

/// An in-memory tree. Its own writes are reported to its watchers.
pub struct MemoryFileSystemProvider {
    root: ResourceUri,
    hierarchy: RwLock<MemoryDirectory>,
    next_version: AtomicU64,
    watchers: MemoryWatchers,
    next_watcher: AtomicU64,
    /// While deferred, the watches that have not reported
    /// [`WatchEvent::Started`] yet.
    unstarted: Mutex<Option<Vec<WatchSink>>>,
}

impl MemoryFileSystemProvider {
    pub fn new(root: ResourceUri) -> Result<Self, ResourceError> {
        let root = normalize_memory_uri(root)?;
        if root.as_url().host_str().is_none() {
            return Err(ResourceError::InvalidUri {
                uri: root.to_string(),
                reason: "memory resource URIs require an authority".into(),
            });
        }
        Ok(Self {
            root,
            hierarchy: RwLock::new(MemoryDirectory::default()),
            next_version: AtomicU64::new(1),
            watchers: MemoryWatchers::default(),
            next_watcher: AtomicU64::new(1),
            unstarted: Mutex::new(None),
        })
    }

    /// Hold new watches before they start, as a platform watch that takes
    /// time to run, until [`start_watches`](Self::start_watches).
    #[cfg(any(test, feature = "test-support"))]
    pub fn defer_watch_starts(&self) {
        *self
            .unstarted
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(Vec::new());
    }

    /// Start the held watches, and every later one at once.
    #[cfg(any(test, feature = "test-support"))]
    pub fn start_watches(&self) {
        let held = self
            .unstarted
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take();
        for sink in held.into_iter().flatten() {
            sink(WatchEvent::Started);
        }
    }

    /// Reports dropped events to every watcher, as a platform would.
    #[cfg(any(test, feature = "test-support"))]
    pub fn report_rescan(&self) {
        for sink in self.sinks(|_| true) {
            sink(WatchEvent::Rescan);
        }
    }

    /// How many watches are live.
    #[cfg(any(test, feature = "test-support"))]
    pub fn watch_count(&self) -> usize {
        self.watchers
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .len()
    }

    fn sinks(&self, wants: impl Fn(&MemoryWatcher) -> bool) -> Vec<WatchSink> {
        self.watchers
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .iter()
            .filter(|watcher| wants(watcher))
            .map(|watcher| watcher.sink.clone())
            .collect()
    }

    /// Tells the watchers that cover `uri` that it changed.
    fn report(&self, uri: &ResourceUri) {
        let parent = {
            let mut url = uri.as_url().clone();
            if let Ok(mut segments) = url.path_segments_mut() {
                segments.pop();
            }
            ResourceUri::from_url(url)
        };
        let sinks = self.sinks(|watcher| {
            watcher.uri == *uri
                || watcher.uri == parent
                || (watcher.recursive && uri.is_within(&watcher.uri))
        });
        for sink in sinks {
            sink(WatchEvent::Changed(vec![uri.clone()]));
        }
    }

    pub fn seed_directory(&self, uri: ResourceUri) -> Result<(), ResourceError> {
        let uri = self.normalize_scoped(uri)?;
        let path = relative_segments(&self.root, &uri);
        let mut hierarchy = self
            .hierarchy
            .write()
            .map_err(|error| ResourceError::io("lock memory provider", error))?;
        ensure_directory(&mut hierarchy, &path, &uri)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn remove(&self, uri: ResourceUri) -> Result<(), ResourceError> {
        let uri = self.normalize_scoped(uri)?;
        let mut path = relative_segments(&self.root, &uri);
        let name = path.pop().unwrap_or_default();
        let mut hierarchy = self
            .hierarchy
            .write()
            .map_err(|error| ResourceError::io("lock memory provider", error))?;
        directory_mut(&mut hierarchy, &path, &uri)?
            .children
            .remove(&name);
        drop(hierarchy);
        self.report(&uri);
        Ok(())
    }

    pub fn seed_file(
        &self,
        uri: ResourceUri,
        bytes: impl Into<Vec<u8>>,
    ) -> Result<(), ResourceError> {
        let uri = self.normalize_scoped(uri)?;
        let mut path = relative_segments(&self.root, &uri);
        let Some(name) = path.pop() else {
            return Err(ResourceError::WrongKind {
                uri,
                expected: ResourceKind::File,
                actual: ResourceKind::Directory,
            });
        };
        let mut hierarchy = self
            .hierarchy
            .write()
            .map_err(|error| ResourceError::io("lock memory provider", error))?;
        let directory = directory_mut(&mut hierarchy, &path, &uri)?;
        if matches!(
            directory.children.get(&name),
            Some(MemoryNode::Directory(_))
        ) {
            return Err(ResourceError::WrongKind {
                uri,
                expected: ResourceKind::File,
                actual: ResourceKind::Directory,
            });
        }
        directory
            .children
            .insert(name, MemoryNode::File(self.file(bytes.into())));
        drop(hierarchy);
        self.report(&uri);
        Ok(())
    }

    fn file(&self, bytes: Vec<u8>) -> ResourceFile {
        ResourceFile {
            bytes,
            version: ResourceVersion::new(
                self.next_version
                    .fetch_add(1, Ordering::Relaxed)
                    .to_le_bytes(),
            ),
        }
    }

    fn normalize_scoped(&self, uri: ResourceUri) -> Result<ResourceUri, ResourceError> {
        let uri = normalize_memory_uri(uri)?;
        if !uri.is_within(&self.root) {
            return Err(ResourceError::OutsideWorkspace {
                uri,
                root: Box::new(self.root.clone()),
            });
        }
        Ok(uri)
    }
}

impl FileSystemProvider for MemoryFileSystemProvider {
    fn normalize(&self, uri: ResourceUri) -> ProviderFuture<'_, ResourceUri> {
        Box::pin(async move { self.normalize_scoped(uri) })
    }

    fn enumerate(&self, uri: ResourceUri) -> ProviderFuture<'_, Vec<ResourceEntry>> {
        Box::pin(async move {
            let uri = self.normalize_scoped(uri)?;
            let path = relative_segments(&self.root, &uri);
            let hierarchy = self
                .hierarchy
                .read()
                .map_err(|error| ResourceError::io("lock memory provider", error))?;
            let node = find_node(&hierarchy, &path);
            let directory = match node {
                Some(MemoryNode::Directory(directory)) => directory,
                Some(MemoryNode::File(_)) => {
                    return Err(ResourceError::WrongKind {
                        uri,
                        expected: ResourceKind::Directory,
                        actual: ResourceKind::File,
                    });
                }
                None if path.is_empty() => &hierarchy,
                None => return Err(ResourceError::NotFound { uri }),
            };
            directory
                .children
                .iter()
                .map(|(name, node)| {
                    Ok(ResourceEntry {
                        uri: child_uri(&uri, name),
                        name: name.clone(),
                        kind: node.kind(),
                        symlink: false,
                    })
                })
                .collect()
        })
    }

    fn read(&self, uri: ResourceUri) -> ProviderFuture<'_, ResourceFile> {
        Box::pin(async move {
            let uri = self.normalize_scoped(uri)?;
            let path = relative_segments(&self.root, &uri);
            let hierarchy = self
                .hierarchy
                .read()
                .map_err(|error| ResourceError::io("lock memory provider", error))?;
            match find_node(&hierarchy, &path) {
                Some(MemoryNode::File(file)) => Ok(file.clone()),
                Some(MemoryNode::Directory(_)) => Err(ResourceError::WrongKind {
                    uri,
                    expected: ResourceKind::File,
                    actual: ResourceKind::Directory,
                }),
                None if path.is_empty() => Err(ResourceError::WrongKind {
                    uri,
                    expected: ResourceKind::File,
                    actual: ResourceKind::Directory,
                }),
                None => Err(ResourceError::NotFound { uri }),
            }
        })
    }

    fn create(&self, uri: ResourceUri, bytes: Vec<u8>) -> ProviderFuture<'_, ResourceVersion> {
        Box::pin(async move {
            let uri = self.normalize_scoped(uri)?;
            let mut path = relative_segments(&self.root, &uri);
            let Some(name) = path.pop() else {
                return Err(ResourceError::WrongKind {
                    uri,
                    expected: ResourceKind::File,
                    actual: ResourceKind::Directory,
                });
            };
            let mut hierarchy = self
                .hierarchy
                .write()
                .map_err(|error| ResourceError::io("lock memory provider", error))?;
            let directory = directory_mut(&mut hierarchy, &path, &uri)?;
            if directory.children.contains_key(&name) {
                return Err(ResourceError::AlreadyExists { uri });
            }
            let file = self.file(bytes);
            let version = file.version.clone();
            directory.children.insert(name, MemoryNode::File(file));
            drop(hierarchy);
            self.report(&uri);
            Ok(version)
        })
    }

    fn replace(
        &self,
        uri: ResourceUri,
        expected: ResourceVersion,
        bytes: Vec<u8>,
    ) -> ProviderFuture<'_, ResourceVersion> {
        Box::pin(async move {
            let uri = self.normalize_scoped(uri)?;
            let path = relative_segments(&self.root, &uri);
            let mut hierarchy = self
                .hierarchy
                .write()
                .map_err(|error| ResourceError::io("lock memory provider", error))?;
            match find_node_mut(&mut hierarchy, &path) {
                Some(MemoryNode::File(file)) if file.version == expected => {
                    *file = self.file(bytes);
                    let version = file.version.clone();
                    drop(hierarchy);
                    self.report(&uri);
                    Ok(version)
                }
                Some(MemoryNode::File(_)) => Err(ResourceError::Conflict { uri }),
                Some(MemoryNode::Directory(_)) => Err(ResourceError::WrongKind {
                    uri,
                    expected: ResourceKind::File,
                    actual: ResourceKind::Directory,
                }),
                None => Err(ResourceError::NotFound { uri }),
            }
        })
    }

    fn stat(&self, uri: ResourceUri) -> ProviderFuture<'_, ResourceStat> {
        Box::pin(async move {
            let uri = self.normalize_scoped(uri)?;
            let path = relative_segments(&self.root, &uri);
            if path.is_empty() {
                return Ok(ResourceStat::Directory);
            }
            let hierarchy = self
                .hierarchy
                .read()
                .map_err(|error| ResourceError::io("lock memory provider", error))?;
            Ok(match find_node(&hierarchy, &path) {
                Some(MemoryNode::File(file)) => ResourceStat::File(file.version.clone()),
                Some(MemoryNode::Directory(_)) => ResourceStat::Directory,
                None => ResourceStat::Missing,
            })
        })
    }

    fn create_directory(&self, uri: ResourceUri) -> ProviderFuture<'_, ()> {
        Box::pin(async move {
            let uri = self.normalize_scoped(uri)?;
            let path = relative_segments(&self.root, &uri);
            let mut hierarchy = self
                .hierarchy
                .write()
                .map_err(|error| ResourceError::io("lock memory provider", error))?;
            if path.is_empty() || find_node(&hierarchy, &path).is_some() {
                return Err(ResourceError::AlreadyExists { uri });
            }
            ensure_directory(&mut hierarchy, &path, &uri)?;
            drop(hierarchy);
            self.report(&uri);
            Ok(())
        })
    }

    fn rename(&self, from: ResourceUri, to: ResourceUri) -> ProviderFuture<'_, ()> {
        Box::pin(async move {
            let from = self.normalize_scoped(from)?;
            let to = self.normalize_scoped(to)?;
            let mut from_path = relative_segments(&self.root, &from);
            let mut to_path = relative_segments(&self.root, &to);
            let (Some(from_name), Some(to_name)) = (from_path.pop(), to_path.pop()) else {
                return Err(ResourceError::InvalidUri {
                    uri: from.to_string(),
                    reason: "the provider root cannot be renamed".into(),
                });
            };
            if to.is_within(&from) {
                return Err(ResourceError::InvalidUri {
                    uri: to.to_string(),
                    reason: "a resource cannot move into itself".into(),
                });
            }
            let mut hierarchy = self
                .hierarchy
                .write()
                .map_err(|error| ResourceError::io("lock memory provider", error))?;
            if !directory_mut(&mut hierarchy, &from_path, &from)?
                .children
                .contains_key(&from_name)
            {
                return Err(ResourceError::NotFound { uri: from });
            }
            if directory_mut(&mut hierarchy, &to_path, &to)?
                .children
                .contains_key(&to_name)
            {
                return Err(ResourceError::AlreadyExists { uri: to });
            }
            let node = directory_mut(&mut hierarchy, &from_path, &from)?
                .children
                .remove(&from_name)
                .expect("the source was found under the same lock");
            directory_mut(&mut hierarchy, &to_path, &to)?
                .children
                .insert(to_name, node);
            drop(hierarchy);
            self.report(&from);
            self.report(&to);
            Ok(())
        })
    }

    fn copy(&self, from: ResourceUri, to: ResourceUri) -> ProviderFuture<'_, ()> {
        Box::pin(async move {
            let from = self.normalize_scoped(from)?;
            let to = self.normalize_scoped(to)?;
            let from_path = relative_segments(&self.root, &from);
            let mut to_path = relative_segments(&self.root, &to);
            let Some(to_name) = to_path.pop() else {
                return Err(ResourceError::AlreadyExists { uri: to });
            };
            let mut hierarchy = self
                .hierarchy
                .write()
                .map_err(|error| ResourceError::io("lock memory provider", error))?;
            let node = find_node(&hierarchy, &from_path)
                .ok_or_else(|| ResourceError::NotFound { uri: from.clone() })?
                .clone();
            let parent = directory_mut(&mut hierarchy, &to_path, &to)?;
            if parent.children.contains_key(&to_name) {
                return Err(ResourceError::AlreadyExists { uri: to });
            }
            parent.children.insert(to_name, node);
            drop(hierarchy);
            self.report(&to);
            Ok(())
        })
    }

    fn delete(&self, uri: ResourceUri, _permanent: bool) -> ProviderFuture<'_, ()> {
        Box::pin(async move {
            let uri = self.normalize_scoped(uri)?;
            let mut path = relative_segments(&self.root, &uri);
            let Some(name) = path.pop() else {
                return Err(ResourceError::InvalidUri {
                    uri: uri.to_string(),
                    reason: "the provider root cannot be deleted".into(),
                });
            };
            let mut hierarchy = self
                .hierarchy
                .write()
                .map_err(|error| ResourceError::io("lock memory provider", error))?;
            if directory_mut(&mut hierarchy, &path, &uri)?
                .children
                .remove(&name)
                .is_none()
            {
                return Err(ResourceError::NotFound { uri });
            }
            drop(hierarchy);
            self.report(&uri);
            Ok(())
        })
    }

    fn watch(
        &self,
        uri: ResourceUri,
        recursive: bool,
        sink: WatchSink,
    ) -> Result<WatchGuard, ResourceError> {
        let uri = self.normalize_scoped(uri)?;
        let path = relative_segments(&self.root, &uri);
        let exists = {
            let hierarchy = self
                .hierarchy
                .read()
                .map_err(|error| ResourceError::io("lock memory provider", error))?;
            path.is_empty() || find_node(&hierarchy, &path).is_some()
        };
        if !exists {
            return Err(ResourceError::NotFound { uri });
        }
        let id = self.next_watcher.fetch_add(1, Ordering::Relaxed);
        self.watchers
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .push(MemoryWatcher {
                id,
                uri,
                recursive,
                sink: sink.clone(),
            });
        let held = match self
            .unstarted
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .as_mut()
        {
            Some(unstarted) => {
                unstarted.push(sink.clone());
                true
            }
            None => false,
        };
        if !held {
            sink(WatchEvent::Started);
        }
        Ok(Box::new(MemoryWatchGuard {
            id,
            watchers: self.watchers.clone(),
        }))
    }
}

impl MemoryNode {
    fn kind(&self) -> ResourceKind {
        match self {
            Self::File(_) => ResourceKind::File,
            Self::Directory(_) => ResourceKind::Directory,
        }
    }
}

fn normalize_memory_uri(uri: ResourceUri) -> Result<ResourceUri, ResourceError> {
    validate_and_normalize_uri(uri, "mem")
}

fn relative_segments(root: &ResourceUri, uri: &ResourceUri) -> Vec<String> {
    let root_len = decoded_segments(root).len();
    decoded_segments(uri).into_iter().skip(root_len).collect()
}

fn decoded_segments(uri: &ResourceUri) -> Vec<String> {
    uri.as_url()
        .path_segments()
        .unwrap()
        .filter(|segment| !segment.is_empty())
        .map(|segment| {
            percent_encoding::percent_decode_str(segment)
                .decode_utf8()
                .expect("provider normalization validated UTF-8 segments")
                .into_owned()
        })
        .collect()
}

fn find_node<'a>(directory: &'a MemoryDirectory, path: &[String]) -> Option<&'a MemoryNode> {
    let (first, rest) = path.split_first()?;
    let node = directory.children.get(first)?;
    if rest.is_empty() {
        Some(node)
    } else if let MemoryNode::Directory(directory) = node {
        find_node(directory, rest)
    } else {
        None
    }
}

fn find_node_mut<'a>(
    directory: &'a mut MemoryDirectory,
    path: &[String],
) -> Option<&'a mut MemoryNode> {
    let (first, rest) = path.split_first()?;
    let node = directory.children.get_mut(first)?;
    if rest.is_empty() {
        Some(node)
    } else if let MemoryNode::Directory(directory) = node {
        find_node_mut(directory, rest)
    } else {
        None
    }
}

fn directory_mut<'a>(
    directory: &'a mut MemoryDirectory,
    path: &[String],
    uri: &ResourceUri,
) -> Result<&'a mut MemoryDirectory, ResourceError> {
    let Some((first, rest)) = path.split_first() else {
        return Ok(directory);
    };
    match directory.children.get_mut(first) {
        Some(MemoryNode::Directory(child)) => directory_mut(child, rest, uri),
        Some(MemoryNode::File(_)) => Err(ResourceError::WrongKind {
            uri: uri.clone(),
            expected: ResourceKind::Directory,
            actual: ResourceKind::File,
        }),
        None => Err(ResourceError::NotFound { uri: uri.clone() }),
    }
}

fn ensure_directory(
    directory: &mut MemoryDirectory,
    path: &[String],
    uri: &ResourceUri,
) -> Result<(), ResourceError> {
    let Some((first, rest)) = path.split_first() else {
        return Ok(());
    };
    let node = directory
        .children
        .entry(first.clone())
        .or_insert_with(|| MemoryNode::Directory(MemoryDirectory::default()));
    match node {
        MemoryNode::Directory(child) => ensure_directory(child, rest, uri),
        MemoryNode::File(_) => Err(ResourceError::WrongKind {
            uri: uri.clone(),
            expected: ResourceKind::Directory,
            actual: ResourceKind::File,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        pollster::block_on(future)
    }

    #[test]
    fn hierarchy_supports_normalize_enumerate_read_write_and_stat() {
        let root = ResourceUri::parse("mem://workspace/").unwrap();
        let provider = MemoryFileSystemProvider::new(root.clone()).unwrap();
        let directory = ResourceUri::parse("mem://workspace/src/").unwrap();
        let file = ResourceUri::parse("mem://workspace/src/lib%2Ers").unwrap();
        provider.seed_directory(directory.clone()).unwrap();
        provider.seed_file(file.clone(), b"old".to_vec()).unwrap();

        assert_eq!(
            run(provider.normalize(ResourceUri::parse("mem://workspace/src/./lib%2ers").unwrap()))
                .unwrap()
                .to_string(),
            "mem://workspace/src/lib.rs"
        );
        let old = run(provider.read(file.clone())).unwrap();
        assert_eq!(old.bytes, b"old");
        assert_eq!(
            run(provider.stat(file.clone())).unwrap(),
            ResourceStat::File(old.version.clone())
        );
        run(provider.replace(file.clone(), old.version, b"new".to_vec())).unwrap();
        assert_eq!(run(provider.read(file.clone())).unwrap().bytes, b"new");
        assert_eq!(
            run(provider.enumerate(directory)).unwrap(),
            vec![ResourceEntry {
                uri: ResourceUri::parse("mem://workspace/src/lib.rs").unwrap(),
                name: "lib.rs".into(),
                kind: ResourceKind::File,
                symlink: false
            }]
        );
    }

    #[test]
    fn rejects_outside_and_wrong_kind_operations() {
        let provider =
            MemoryFileSystemProvider::new(ResourceUri::parse("mem://workspace/project").unwrap())
                .unwrap();
        assert!(matches!(
            run(provider.stat(ResourceUri::parse("mem://workspace/other").unwrap())),
            Err(ResourceError::OutsideWorkspace { .. })
        ));
        assert!(matches!(
            run(provider.read(ResourceUri::parse("mem://workspace/project").unwrap())),
            Err(ResourceError::WrongKind { .. })
        ));
    }
}
