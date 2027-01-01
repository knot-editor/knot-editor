//! Local providers for tests, whose deletes never reach the user's trash.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use url::Url;

use super::{LocalFileSystemProvider, Trash, normalize_file_uri};
use crate::{filesystem::ResourceError, resource::ResourceUri};

/// A scratch directory that stands in for the trash and is removed with the
/// provider that owns it.
struct ScratchTrash(tempfile::TempDir);

impl ScratchTrash {
    fn create() -> Result<Arc<dyn Trash>, ResourceError> {
        tempfile::tempdir()
            .map(|directory| Arc::new(Self(directory)) as Arc<dyn Trash>)
            .map_err(|error| ResourceError::io("trash", error))
    }
}

impl Trash for ScratchTrash {
    fn put(&self, path: &Path) -> Result<(), ResourceError> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // The scratch directory can sit on another filesystem than the entry,
        // where a rename fails; the entry is then removed, which is all a test
        // can observe of a trash.
        std::fs::rename(path, self.0.path().join(format!("{n}-{name}")))
            .or_else(|_| {
                if path.is_dir() {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_file(path)
                }
            })
            .map_err(|error| ResourceError::io("trash", error))
    }
}

impl LocalFileSystemProvider {
    /// Make watches listen to the operating system.
    pub fn with_os_events(self) -> Self {
        Self {
            os_events: true,
            ..self
        }
    }

    pub fn root(&self) -> &ResourceUri {
        self.root
            .as_ref()
            .expect("an unrestricted local provider has no root")
    }

    pub fn new(root_path: impl AsRef<Path>) -> Result<Self, ResourceError> {
        let root_path = root_path.as_ref().to_path_buf();
        if !root_path.is_absolute() {
            return Err(ResourceError::InvalidUri {
                uri: root_path.display().to_string(),
                reason: "local provider root must be an absolute path".into(),
            });
        }
        let root_url = Url::from_file_path(&root_path).map_err(|_| ResourceError::InvalidUri {
            uri: root_path.display().to_string(),
            reason: "local provider root cannot be represented as a file URI".into(),
        })?;
        let root = normalize_file_uri(ResourceUri::from_url(root_url))?;
        Ok(Self {
            root: Some(root),
            mutation_lock: Arc::default(),
            trash: ScratchTrash::create()?,
            os_events: true,
        })
    }

    /// Like [`unrestricted`](Self::unrestricted), but a delete that is not
    /// permanent moves the entry to a scratch directory that lives as long as
    /// the provider.
    ///
    /// Its watches report nothing until [`with_os_events`](Self::with_os_events).
    pub fn unrestricted_with_scratch_trash() -> Self {
        Self {
            trash: ScratchTrash::create().expect("a scratch trash directory"),
            os_events: false,
            ..Self::unrestricted()
        }
    }
}
