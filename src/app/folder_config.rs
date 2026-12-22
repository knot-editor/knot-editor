//! Folder configuration source capture before JavaScript enters the host:
//! the modules under a workspace root's `.knot/` folder, started from
//! `.knot/init.js`, with personal configuration's containment rules; and
//! the owner scope that confines what each configuration registers to its
//! root.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use knot_host::engine::RuntimeError;
use knot_host::module_graph::ModuleGraph;
use knot_model::folder_config::{DIRECTORY, ENTRY};

use crate::app::personal_config::{ConfigDiagnostic, collect};

/// The root of each live folder configuration lifecycle.
#[derive(Default)]
pub(crate) struct ApplicationOwnerScope(pub(crate) knot_model::folder_config::OwnerScope);

impl gpui::Global for ApplicationOwnerScope {}

/// The application's owner scope.
pub(crate) fn update_owner_scope(
    cx: &mut gpui::App,
    update: impl FnOnce(&mut knot_model::folder_config::OwnerScope),
) {
    let owners = cx.default_global::<ApplicationOwnerScope>();
    update(&mut owners.0);
    let owners = owners.0.clone();
    cx.default_global::<super::settings::ApplicationSettings>()
        .0
        .set_owner_scope(owners);
}

pub(crate) fn owner_scope(cx: &gpui::App) -> knot_model::folder_config::OwnerScope {
    cx.try_global::<ApplicationOwnerScope>()
        .map(|scope| scope.0.clone())
        .unwrap_or_default()
}

/// A root's captured configuration.
pub(crate) struct FolderSources {
    /// The root's `.knot/` folder, as the user names it.
    pub(crate) directory: PathBuf,
    pub(crate) canonical_directory: PathBuf,
    pub(crate) graph: ModuleGraph,
    /// The modules that could not be read, by path relative to `directory`.
    failures: BTreeMap<String, ConfigDiagnostic>,
}

impl FolderSources {
    /// A diagnostic for `error` from running the configuration, naming why a
    /// module it could not import was unreadable.
    pub(crate) fn diagnostic(&self, error: &RuntimeError) -> ConfigDiagnostic {
        let mut diagnostic = ConfigDiagnostic::from_module_error(
            ENTRY,
            &self.directory,
            &self.canonical_directory,
            error,
        );
        let root = url::Url::parse(self.graph.root()).expect("a module graph root is a URL");
        for (relative, failure) in &self.failures {
            let url = root.join(relative).expect("captured module path is valid");
            if error.message().contains(url.as_str()) {
                diagnostic.cause.push_str(&format!(
                    "; {}: {}",
                    failure.path.display(),
                    failure.cause
                ));
                break;
            }
        }
        diagnostic
    }
}

/// Capture the configuration of the workspace root at `root`; none when it
/// has no `.knot/init.js`. Call on a background executor.
pub(crate) fn capture(root: &Path) -> Result<Option<FolderSources>, ConfigDiagnostic> {
    let directory = root.join(DIRECTORY);
    let entry = directory.join(ENTRY);
    match fs::symlink_metadata(&entry) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(ConfigDiagnostic::new(None, &entry, error.to_string())),
    }
    let canonical_directory = fs::canonicalize(&directory)
        .map_err(|error| ConfigDiagnostic::new(None, &directory, error.to_string()))?;
    let mut sources = BTreeMap::<String, Arc<str>>::new();
    let mut failures = BTreeMap::new();
    collect(
        &directory,
        &directory,
        &canonical_directory,
        &mut sources,
        &mut failures,
    )?;
    if let Some(error) = failures.remove(ENTRY) {
        return Err(error);
    }
    if !sources.contains_key(ENTRY) {
        return Err(ConfigDiagnostic::new(
            None,
            &entry,
            "the entry is not a readable JavaScript file",
        ));
    }
    let root_url = url::Url::from_directory_path(&canonical_directory)
        .map_err(|_| ConfigDiagnostic::new(None, &directory, "the folder has no file URL"))?;
    let graph = ModuleGraph::new(root_url.as_str(), ENTRY, sources)
        .map_err(|cause| ConfigDiagnostic::new(None, &directory, cause))?;
    Ok(Some(FolderSources {
        directory,
        canonical_directory,
        graph,
        failures,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_root_without_an_entry_has_no_configuration() {
        let root = tempfile::tempdir().unwrap();
        assert!(capture(root.path()).unwrap().is_none());
        fs::create_dir(root.path().join(".knot")).unwrap();
        fs::write(root.path().join(".knot/settings.json"), "{}").unwrap();
        assert!(capture(root.path()).unwrap().is_none());
    }

    #[test]
    fn the_entry_and_its_modules_are_captured() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join(".knot/lib")).unwrap();
        fs::write(root.path().join(".knot/init.js"), "import './lib/a.js';").unwrap();
        fs::write(root.path().join(".knot/lib/a.js"), "export {};").unwrap();
        fs::write(root.path().join(".knot/settings.json"), "{}").unwrap();
        let captured = capture(root.path()).unwrap().unwrap();
        assert_eq!(captured.directory, root.path().join(".knot"));
        assert!(captured.graph.root().ends_with("/.knot/"));
        assert_eq!(
            captured.graph.entry(),
            format!("{}init.js", captured.graph.root())
        );
    }

    #[test]
    fn an_entry_that_is_a_folder_is_an_error() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join(".knot/init.js")).unwrap();
        assert!(capture(root.path()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_module_outside_the_folder_is_not_captured() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join(".knot")).unwrap();
        fs::write(root.path().join("outside.js"), "export {};").unwrap();
        std::os::unix::fs::symlink(
            root.path().join("outside.js"),
            root.path().join(".knot/outside.js"),
        )
        .unwrap();
        fs::write(root.path().join(".knot/init.js"), "").unwrap();
        let captured = capture(root.path()).unwrap().unwrap();
        assert_eq!(captured.failures.len(), 1);
        assert!(
            captured.failures["outside.js"]
                .cause
                .contains("escapes the configuration directory")
        );
    }
}
