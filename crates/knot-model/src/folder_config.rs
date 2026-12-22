//! Which workspace roots run their folder configuration, `.knot/init.js`.
//!
//! A root runs it when the root is a local folder that some window holds and
//! the user trusts. Roots several windows hold run it once. What a
//! configuration registers is scoped to its root by [`OwnerScope`].

use std::collections::{BTreeMap, HashMap};

use knot_protocol::ExtensionKey;

use crate::resource::ResourceUri;
use crate::workspace_trust::{WorkspaceTrust, folder_key};

/// The folder below a root that holds its configuration.
pub const DIRECTORY: &str = ".knot";
/// The module a folder configuration starts from, relative to [`DIRECTORY`].
pub const ENTRY: &str = "init.js";

/// The root of each folder configuration lifecycle. An owner it does not
/// name, as Knot, a package or personal configuration, has no root.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnerScope {
    roots: HashMap<ExtensionKey, String>,
}

impl OwnerScope {
    /// Record that `owner` is the configuration of `root`.
    pub fn admit(&mut self, owner: ExtensionKey, root: &ResourceUri) {
        self.roots.insert(owner, folder_key(root));
    }

    pub fn remove(&mut self, owner: ExtensionKey) {
        self.roots.remove(&owner);
    }

    /// Whether `owner` shows in a window holding `roots`: it has no root, or
    /// the window holds that exact root.
    pub fn visible_in(&self, owner: ExtensionKey, roots: &[ResourceUri]) -> bool {
        self.roots
            .get(&owner)
            .is_none_or(|root| roots.iter().any(|held| folder_key(held) == *root))
    }

    /// Whether `owner` applies to `resource`: it has no root, or the resource
    /// is that root or below it. Only an owner with no root applies where there
    /// is no resource, as in an untitled document.
    pub fn applies_to(&self, owner: ExtensionKey, resource: Option<&ResourceUri>) -> bool {
        self.roots.get(&owner).is_none_or(|root| {
            let Some(resource) = resource else {
                return false;
            };
            let resource = folder_key(resource);
            resource == *root
                || resource
                    .strip_prefix(root.trim_end_matches('/'))
                    .is_some_and(|below| below.starts_with('/'))
        })
    }
}

/// The window a surface is read for: its ID, its workspace roots, and the
/// owner scope that decides which folder configurations show in it.
pub struct WindowView<'a> {
    pub window: &'a str,
    pub roots: &'a [ResourceUri],
    pub owners: &'a OwnerScope,
}

impl WindowView<'_> {
    pub fn shows(&self, owner: ExtensionKey) -> bool {
        self.owners.visible_in(owner, self.roots)
    }
}

/// The roots that run their folder configuration, by folder identity.
pub fn configured_roots<'a>(
    roots: impl IntoIterator<Item = &'a ResourceUri>,
    trust: &WorkspaceTrust,
) -> BTreeMap<String, ResourceUri> {
    roots
        .into_iter()
        .filter(|root| root.scheme() == "file" && trust.is_trusted(root))
        .map(|root| (folder_key(root), root.clone()))
        .collect()
}

/// Whether a change to `uri` changes the configuration of `root`: it is a
/// module under the root's configuration folder, or that folder itself.
pub fn is_config_change(root: &ResourceUri, uri: &ResourceUri) -> bool {
    let directory = format!("{}/{DIRECTORY}", folder_key(root));
    let uri = folder_key(uri);
    uri == directory
        || uri
            .strip_prefix(&directory)
            .is_some_and(|below| below.starts_with('/') && is_module(below))
}

/// Whether `path` names a module or a folder that may hold modules.
fn is_module(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.ends_with(".js") || name.ends_with(".mjs") || !name.contains('.')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_trust::TrustDecision;

    fn uri(text: &str) -> ResourceUri {
        ResourceUri::parse(text).unwrap()
    }

    fn key(id: u64) -> ExtensionKey {
        ExtensionKey::new(
            knot_protocol::ExtensionId::new(id),
            knot_protocol::ExtensionLifecycleId::new(1),
        )
    }

    #[test]
    fn a_configuration_shows_only_in_windows_holding_its_exact_root() {
        let mut scope = OwnerScope::default();
        scope.admit(key(1), &uri("file:///work/a/"));
        for (roots, visible) in [
            (&["file:///work/a"][..], true),
            (&["file:///elsewhere", "file:///work/a/"][..], true),
            (&["file:///work"][..], false),
            (&["file:///work/a/src"][..], false),
            (&["file:///work/ab"][..], false),
            (&[][..], false),
        ] {
            let roots = roots.iter().map(|root| uri(root)).collect::<Vec<_>>();
            assert_eq!(scope.visible_in(key(1), &roots), visible, "{roots:?}");
        }
        assert!(scope.visible_in(key(2), &[]), "an owner with no root");
        scope.remove(key(1));
        assert!(scope.visible_in(key(1), &[]));
    }

    #[test]
    fn a_configuration_applies_to_its_root_and_below() {
        let mut scope = OwnerScope::default();
        scope.admit(key(1), &uri("file:///work/a"));
        for (resource, applies) in [
            ("file:///work/a", true),
            ("file:///work/a/", true),
            ("file:///work/a/src/main.rs", true),
            ("file:///work", false),
            ("file:///work/ab/main.rs", false),
            ("file:///elsewhere/main.rs", false),
        ] {
            assert_eq!(
                scope.applies_to(key(1), Some(&uri(resource))),
                applies,
                "{resource}"
            );
        }
        assert!(scope.applies_to(key(2), Some(&uri("file:///elsewhere"))));
        assert!(!scope.applies_to(key(1), None));
        assert!(scope.applies_to(key(2), None));
    }

    #[test]
    fn distinct_trusted_local_roots_are_configured() {
        let mut trust = WorkspaceTrust::default();
        trust.decide(&uri("file:///work"), TrustDecision::Trusted);
        trust.decide(&uri("file:///work/vendor"), TrustDecision::Denied);
        trust.decide(&uri("mem://scratch/"), TrustDecision::Trusted);
        let roots = [
            uri("file:///work/a"),
            uri("file:///work/a/"),
            uri("file:///work/vendor/b"),
            uri("file:///elsewhere"),
            uri("mem://scratch/c"),
            uri("file:///work/c"),
        ];
        let configured = configured_roots(&roots, &trust);
        assert_eq!(
            configured.keys().map(String::as_str).collect::<Vec<_>>(),
            ["file:///work/a", "file:///work/c"]
        );
    }

    #[test]
    fn module_changes_under_the_config_folder_count() {
        let root = uri("file:///work/a");
        for (changed, counts) in [
            ("file:///work/a/.knot", true),
            ("file:///work/a/.knot/init.js", true),
            ("file:///work/a/.knot/lib/tasks.mjs", true),
            ("file:///work/a/.knot/lib", true),
            ("file:///work/a/.knot/settings.json", false),
            ("file:///work/a/.knotted/init.js", false),
            ("file:///work/a/src/.knot/init.js", false),
            ("file:///work/a/init.js", false),
        ] {
            assert_eq!(is_config_change(&root, &uri(changed)), counts, "{changed}");
        }
    }
}
