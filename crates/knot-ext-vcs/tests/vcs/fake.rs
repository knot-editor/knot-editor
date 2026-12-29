//! The fake backend of `fake.js`, which tests of `@knot/vcs` script instead of
//! running git: they declare repositories, baselines, and status, and read
//! back what the backend was asked to change.
use std::path::Path;

use gpui::TestAppContext;
use knot::test_support::{CommandOutcome, TestProduct, TestWindow, resolved_tempdir};
use serde_json::{Map, Value, json};

const MANIFEST: &str = r#"{ "name": "@knot/test-fake", "apiVersion": 1, "version": "0.1.0", "main": "dist/main.js", "requires": ["@knot/vcs"] }"#;

/// The bundled package `name` of this crate.
pub(crate) fn package(name: &str) -> knot_bundled::BundledSource {
    *knot_ext_vcs::PACKAGES
        .iter()
        .find(|package| package.manifest.contains(&format!("\"name\": \"{name}\"")))
        .unwrap()
}

/// `@knot/diff`, `@knot/vcs`, the fake backend, and `extra`.
pub(crate) fn packages(
    extra: &[knot_bundled::BundledSource],
) -> &'static [knot_bundled::BundledSource] {
    let mut packages = vec![
        package("@knot/diff"),
        package("@knot/vcs"),
        knot_bundled::BundledSource {
            manifest: MANIFEST,
            data: &[],
            assets: &[],
            sources: &[("dist/main.js", include_str!("fake.js"))],
        },
    ];
    packages.extend_from_slice(extra);
    Box::leak(packages.into_boxed_slice())
}

pub(crate) fn uri(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

/// A temporary directory holding `files`, a window rooted at it, and the
/// fake backend declaring it a repository with no baselines yet.
pub(crate) struct Repository {
    pub product: TestProduct,
    pub window: TestWindow,
    pub directory: tempfile::TempDir,
}

impl Repository {
    /// Launches the product with `extra` packages, in a native window when
    /// `windowed`, which clicks and prompts need.
    pub(crate) fn launch(
        files: &[(&str, &str)],
        windowed: bool,
        extra: &[knot_bundled::BundledSource],
        cx: &mut TestAppContext,
    ) -> Self {
        let directory = resolved_tempdir();
        for (name, text) in files {
            let path = directory.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let product = if windowed {
            TestProduct::launch_windowed(packages(extra), cx)
        } else {
            TestProduct::launch(packages(extra), cx)
        };
        let window = product.active_window(cx);
        let repository = Self {
            product,
            window,
            directory,
        };
        repository.set(json!({}), cx);
        repository.window.set_roots(&[&uri(repository.root())], cx);
        repository
    }

    pub(crate) fn root(&self) -> &Path {
        self.directory.path()
    }

    /// The URI of the file `name` of the repository.
    pub(crate) fn file(&self, name: &str) -> String {
        uri(&self.root().join(name))
    }

    /// Replaces the parts of the backend's state `state` gives, as
    /// `test.vcs.set` takes them, and waits until `@knot/vcs` has taken the
    /// change. The repository is the window's unless `state` names another.
    pub(crate) fn set(&self, mut state: Value, cx: &mut TestAppContext) {
        if state.get("repository").is_none() {
            state["repository"] = uri(self.root()).into();
        }
        assert_eq!(
            self.window.run_command_json("test.vcs.set", state, cx),
            CommandOutcome::Completed
        );
    }

    /// Sets the baselines of the files `(name, text, staged)`; the others have none.
    pub(crate) fn set_baselines(
        &self,
        files: &[(&str, &str, Option<&str>)],
        cx: &mut TestAppContext,
    ) {
        let files: Map<String, Value> = files
            .iter()
            .map(|(name, text, staged)| {
                let mut baseline = json!({ "text": text });
                if let Some(staged) = staged {
                    baseline["staged"] = (*staged).into();
                }
                (self.file(name), baseline)
            })
            .collect();
        self.set(json!({ "files": files }), cx);
    }

    /// Sets the blame of the file `name`, as `blame` answers it.
    pub(crate) fn set_blame(&self, name: &str, blame: Value, cx: &mut TestAppContext) {
        self.set(json!({ "blame": { self.file(name): blame } }), cx);
    }

    /// Sets the status to the groups `(label, files)`, each file with its
    /// status; a group's ID is its label in lower case, and each offers the
    /// action "Act" on every row.
    pub(crate) fn set_status(&self, groups: &[(&str, &[(&str, &str)])], cx: &mut TestAppContext) {
        let mut files: Vec<Value> = Vec::new();
        let groups: Vec<Value> = groups
            .iter()
            .map(|(label, entries)| {
                for (name, status) in *entries {
                    let file = self.file(name);
                    if !files.iter().any(|entry| entry["file"] == file) {
                        files.push(json!({ "file": file, "status": status }));
                    }
                }
                json!({
                    "id": label.to_lowercase(),
                    "label": label,
                    "files": entries.iter().map(|(name, _)| self.file(name)).collect::<Vec<_>>(),
                    "actions": [{ "label": "Act", "command": "test.vcs.act", "on": ["group", "folder", "file"] }],
                })
            })
            .collect();
        self.set(
            json!({ "status": { "files": files, "groups": groups } }),
            cx,
        );
    }

    /// Every call the backend received that changes something, oldest first.
    pub(crate) fn calls(&self, cx: &mut TestAppContext) -> Vec<Value> {
        self.recorded("test.vcs.calls", cx)
    }

    /// Every `refs` and `log` call the backend received, oldest first.
    pub(crate) fn asked(&self, cx: &mut TestAppContext) -> Vec<Value> {
        self.recorded("test.vcs.asked", cx)
    }

    /// The names of the files whose baseline the backend was asked for, oldest first.
    pub(crate) fn fetched(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.recorded("test.vcs.fetched", cx)
            .iter()
            .map(|file| {
                file.as_str()
                    .unwrap()
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    }

    /// Runs the backend's command `test.vcs.{name}`, which takes no arguments.
    pub(crate) fn run(&self, name: &str, cx: &mut TestAppContext) {
        assert_eq!(
            self.window.run_command(&format!("test.vcs.{name}"), cx),
            CommandOutcome::Completed
        );
    }

    fn recorded(&self, command: &str, cx: &mut TestAppContext) -> Vec<Value> {
        assert_eq!(
            self.window.run_command(command, cx),
            CommandOutcome::Completed
        );
        let text = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
        serde_json::from_str(&text).unwrap()
    }
}
