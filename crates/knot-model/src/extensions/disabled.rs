//! Packages the `extensions.disabled` setting keeps from loading.
//!
//! Any package, bundled or installed, can be named. A disabled package is
//! reported as not loaded, is never asked about entitlements, and fails its
//! dependents. Names matching no package have no effect.

use std::collections::BTreeMap;

use crate::extensions::package::InstalledPackage;

/// The report cause of `name` when `disabled` lists it.
pub fn cause(name: &str, disabled: &[String]) -> Option<String> {
    disabled
        .iter()
        .any(|entry| entry == name)
        .then(|| "not loaded: disabled by extensions.disabled".to_owned())
}

/// The discovered packages `disabled` names, with the report cause of each.
pub fn not_loaded(packages: &[InstalledPackage], disabled: &[String]) -> BTreeMap<String, String> {
    packages
        .iter()
        .filter_map(|package| {
            cause(&package.manifest.name, disabled)
                .map(|cause| (package.manifest.name.clone(), cause))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::extensions::package::{Manifest, PackageOrigin};

    fn package(name: &str, origin: PackageOrigin) -> InstalledPackage {
        InstalledPackage {
            directory: PathBuf::from(name),
            origin,
            manifest: Manifest {
                api_version: 1,
                name: name.into(),
                version: "1.0.0".into(),
                main: Some("main.js".into()),
                contract: None,
                requires: Vec::new(),
                optional: Vec::new(),
                entitlements: Vec::new(),
                contributes: Default::default(),
                display_name: None,
                description: None,
                author: None,
                website: None,
                license: None,
            },
            sources: BTreeMap::new(),
            contributions: Default::default(),
            assets: Default::default(),
        }
    }

    #[test]
    fn listed_bundled_and_installed_packages_do_not_load() {
        let packages = [
            package("@knot/vim", PackageOrigin::Bundled),
            package("@test/tool", PackageOrigin::Installed),
            package("@knot/git", PackageOrigin::Bundled),
        ];
        let disabled = vec!["@knot/vim".to_owned(), "@test/tool".to_owned()];
        let not_loaded = not_loaded(&packages, &disabled);
        assert_eq!(
            not_loaded.keys().collect::<Vec<_>>(),
            ["@knot/vim", "@test/tool"]
        );
        assert_eq!(
            not_loaded["@knot/vim"],
            "not loaded: disabled by extensions.disabled"
        );
    }

    #[test]
    fn unknown_names_have_no_effect() {
        let packages = [package("@knot/vim", PackageOrigin::Bundled)];
        assert!(not_loaded(&packages, &["@knot/missing".to_owned()]).is_empty());
        assert!(cause("@knot/vim", &[]).is_none());
    }
}
