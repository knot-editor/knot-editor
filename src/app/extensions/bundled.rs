//! Built-in extension packages compiled into the binary.
//!
//! Bundled packages use the same manifest, identity, dependency, and startup
//! rules as installed packages. Their TypeScript sources are compiled and
//! captured at build time, so discovery never reads them from disk.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use knot_bundled::BundledSource;

use crate::app::extensions::package::{
    DiscoveryReport, PackageAssets, PackageDiagnostic, bundled_package,
};

/// Admits every compiled-in package as a discovery result. A malformed bundled
/// manifest is an authoring defect and is reported like an installed one.
pub(crate) fn report(packages: &[BundledSource]) -> DiscoveryReport {
    let mut report = DiscoveryReport::default();
    for source in packages {
        let sources = source
            .sources
            .iter()
            .map(|(path, text)| ((*path).to_owned(), Arc::from(*text)))
            .collect::<BTreeMap<_, _>>();
        let data = source
            .data
            .iter()
            .map(|(path, text)| ((*path).to_owned(), Arc::from(*text)))
            .collect::<BTreeMap<_, _>>();
        match bundled_package(source.manifest, sources, &data) {
            Ok(mut package) => {
                package.assets = PackageAssets::Embedded(source.assets);
                report.packages.push(package);
            }
            Err(cause) => report.diagnostics.push(PackageDiagnostic {
                directory: PathBuf::from("<bundled>"),
                name: None,
                cause,
            }),
        }
    }
    report
}
