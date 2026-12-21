//! Which workspace roots run their folder configuration, `.knot/init.js`.
//!
//! A root runs it when the root is a local folder that some window holds and
//! the user trusts. Roots several windows hold run it once.

use std::collections::BTreeMap;

use crate::resource::ResourceUri;
use crate::workspace_trust::{WorkspaceTrust, folder_key};

/// The folder below a root that holds its configuration.
pub const DIRECTORY: &str = ".knot";
/// The module a folder configuration starts from, relative to [`DIRECTORY`].
pub const ENTRY: &str = "init.js";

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
