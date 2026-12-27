//! Installed extension manifests and immutable source graphs.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

mod contributes;
pub use contributes::*;

pub const SUPPORTED_API_VERSION: u32 = 1;

/// A capability a package declares in its manifest and the user decides on
/// before the package loads.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Entitlement {
    /// Spawn processes on the user's machine.
    Process,
    /// Reach the network.
    Network,
}

impl Entitlement {
    /// The name used in manifests and reports.
    pub fn name(self) -> &'static str {
        match self {
            Self::Process => "process",
            Self::Network => "network",
        }
    }

    /// What holding the entitlement lets a package do, in words for a consent
    /// prompt.
    pub fn summary(self) -> &'static str {
        match self {
            Self::Process => "run programs on your computer",
            Self::Network => "reach the network",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    #[serde(deserialize_with = "deserialize_api_version")]
    pub api_version: u32,
    pub name: String,
    pub version: String,
    pub main: Option<String>,
    /// The module that defines the package's published contracts, a relative
    /// path like `main`.
    pub contract: Option<String>,
    #[serde(default)]
    pub requires: Vec<String>,
    /// Packages used only when present: they load first when discovered, and
    /// their outcome never blocks this package.
    #[serde(default)]
    pub optional: Vec<String>,
    #[serde(default)]
    pub entitlements: Vec<Entitlement>,
    #[serde(default)]
    pub contributes: Contributes,
    pub display_name: Option<String>,
    pub description: Option<String>,
    pub author: Option<String>,
    pub website: Option<String>,
    pub license: Option<String>,
}

/// Where a package's immutable sources came from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageOrigin {
    /// Discovered under the user extensions root.
    Installed,
    /// Compiled into the binary.
    Bundled,
}

/// The files of a package's `assets/` folder.
#[derive(Clone, Debug, Default)]
pub enum PackageAssets {
    /// The package has none.
    #[default]
    None,
    /// Read from this folder, which may not exist.
    Directory(PathBuf),
    /// Compiled into the binary, keyed by path inside the folder.
    Embedded(&'static [(&'static str, &'static [u8])]),
}

#[derive(Clone, Debug)]
pub struct InstalledPackage {
    /// Installed directory, or a display-only placeholder for bundled packages.
    pub directory: PathBuf,
    pub origin: PackageOrigin,
    pub manifest: Manifest,
    /// Slash-separated paths relative to the module root, captured during discovery.
    pub sources: BTreeMap<String, Arc<str>>,
    pub contributions: PackageContributions,
    pub assets: PackageAssets,
}

impl PackageAssets {
    /// The asset a request for the URL path `url_path` names: its bytes and
    /// content type. None when the path is not an asset path, leaves the
    /// folder, or names no file.
    pub fn serve(&self, url_path: &str) -> Option<(Vec<u8>, &'static str)> {
        let relative = crate::web::asset_path(url_path)?;
        Some((self.read(&relative)?, crate::web::content_type(&relative)))
    }

    /// The bytes of the file at `relative`, a path [`crate::web::asset_path`]
    /// accepted. A file that resolves outside the folder, as through a
    /// symlink, does not exist.
    pub fn read(&self, relative: &str) -> Option<Vec<u8>> {
        match self {
            Self::None => None,
            Self::Directory(directory) => {
                let root = fs::canonicalize(directory).ok()?;
                let file = fs::canonicalize(directory.join(relative)).ok()?;
                file.starts_with(root).then(|| fs::read(file).ok())?
            }
            Self::Embedded(files) => files
                .iter()
                .find(|(path, _)| *path == relative)
                .map(|(_, bytes)| bytes.to_vec()),
        }
    }
}

impl InstalledPackage {
    /// Directory file URL used as the immutable module graph root.
    pub fn module_root(&self) -> Result<String, String> {
        match self.origin {
            PackageOrigin::Installed => url::Url::from_directory_path(&self.directory)
                .map(String::from)
                .map_err(|_| format!("invalid package directory: {}", self.directory.display())),
            // Bundled identities are validated to `@knot/name`, so only `@` needs
            // escaping to stay inside the synthetic root's path.
            PackageOrigin::Bundled => Ok(format!(
                "file:///knot/bundled/{}/",
                self.manifest.name.replace('@', "%40")
            )),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageDiagnostic {
    pub directory: PathBuf,
    pub name: Option<String>,
    pub cause: String,
}

#[derive(Default)]
pub struct DiscoveryReport {
    pub packages: Vec<InstalledPackage>,
    pub diagnostics: Vec<PackageDiagnostic>,
}

/// Platform-local application data, with the root passed explicitly to discovery.
pub fn user_extensions_root() -> Result<PathBuf, String> {
    let dirs = ProjectDirs::from("", "", "Knot")
        .ok_or_else(|| "cannot determine the user application-data directory".to_owned())?;
    Ok(dirs.data_local_dir().join("extensions"))
}

pub fn discover(root: &Path) -> DiscoveryReport {
    let mut report = DiscoveryReport::default();
    if !root.exists() {
        return report;
    }
    let scopes = match sorted_entries(root) {
        Ok(entries) => entries,
        Err(cause) => {
            report.diagnostics.push(diagnostic(root, None, cause));
            return report;
        }
    };
    for scope in scopes {
        let scope_name = scope.file_name().unwrap().to_string_lossy();
        if !scope_name.starts_with('@') || !scope.is_dir() {
            continue;
        }
        if fs::symlink_metadata(&scope).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            report.diagnostics.push(diagnostic(
                &scope,
                None,
                "scope directory cannot be a symlink".into(),
            ));
            continue;
        }
        let packages = match sorted_entries(&scope) {
            Ok(entries) => entries,
            Err(cause) => {
                report.diagnostics.push(diagnostic(&scope, None, cause));
                continue;
            }
        };
        for directory in packages {
            if !directory.is_dir() {
                continue;
            }
            match read_package(&directory) {
                Ok(package) => report.packages.push(package),
                Err((name, cause)) => report.diagnostics.push(diagnostic(&directory, name, cause)),
            }
        }
    }
    let mut counts = BTreeMap::<String, usize>::new();
    for package in &report.packages {
        *counts.entry(package.manifest.name.clone()).or_default() += 1;
    }
    for diagnostic in &report.diagnostics {
        if let Some(name) = &diagnostic.name {
            *counts.entry(name.clone()).or_default() += 1;
        }
    }
    for diagnostic in &mut report.diagnostics {
        if let Some(name) = &diagnostic.name
            && counts[name] > 1
        {
            diagnostic.cause = format!("duplicate package ID {name}; {}", diagnostic.cause);
        }
    }
    report.packages.retain(|package| {
        if counts[&package.manifest.name] > 1 {
            report.diagnostics.push(diagnostic(
                &package.directory,
                Some(package.manifest.name.clone()),
                format!("duplicate package ID {}", package.manifest.name),
            ));
            false
        } else {
            let expected = package
                .directory
                .parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_string()
                + "/"
                + &package.directory.file_name().unwrap().to_string_lossy();
            if package.manifest.name != expected {
                report.diagnostics.push(diagnostic(
                    &package.directory,
                    Some(package.manifest.name.clone()),
                    format!("directory/name mismatch: expected {expected}"),
                ));
                false
            } else {
                true
            }
        }
    });
    report
}

/// Product discovery: installed packages plus the compiled-in packages'
/// discovery `bundled`. An installed directory that claims a bundled identity
/// becomes a directory conflict rather than rejecting that identity, so a named
/// diagnostic always means its identity is genuinely unavailable.
pub fn discover_all(root: &Path, bundled: DiscoveryReport) -> DiscoveryReport {
    let mut report = bundled;
    let bundled = report
        .packages
        .iter()
        .map(|package| package.manifest.name.clone())
        .collect::<BTreeSet<_>>();
    let mut installed = discover(root);
    for diagnostic in &mut installed.diagnostics {
        if diagnostic
            .name
            .as_ref()
            .is_some_and(|name| bundled.contains(name))
        {
            let name = diagnostic.name.take().expect("checked above");
            diagnostic.cause = format!(
                "{name}: {}; the bundled package supplies this identity",
                diagnostic.cause
            );
        }
    }
    report.packages.extend(installed.packages);
    report.diagnostics.extend(installed.diagnostics);
    report
}

fn diagnostic(directory: &Path, name: Option<String>, cause: String) -> PackageDiagnostic {
    PackageDiagnostic {
        directory: directory.to_path_buf(),
        name,
        cause,
    }
}

fn sorted_entries(directory: &Path) -> Result<Vec<PathBuf>, String> {
    let mut entries = fs::read_dir(directory)
        .map_err(|error| format!("cannot read directory: {error}"))?
        .map(|entry| {
            entry
                .map(|entry| entry.path())
                .map_err(|error| error.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort();
    Ok(entries)
}

fn read_package(directory: &Path) -> Result<InstalledPackage, (Option<String>, String)> {
    let fail = |cause: String| (None, cause);
    if fs::symlink_metadata(directory)
        .map_err(|error| fail(error.to_string()))?
        .file_type()
        .is_symlink()
    {
        return Err(fail("package directory cannot be a symlink".into()));
    }
    let canonical = fs::canonicalize(directory).map_err(|error| fail(error.to_string()))?;
    let manifest_path = directory.join("knot.jsonc");
    let manifest_text = read_contained_file(&canonical, &manifest_path).map_err(fail)?;
    let value: serde_json::Value =
        jsonc_parser::parse_to_serde_value(&manifest_text, &Default::default())
            .map_err(|error| fail(format!("invalid knot.jsonc: {error}")))?;
    let name = value
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    validate_api_version(value.get("apiVersion")).map_err(|cause| (name.clone(), cause))?;
    let manifest: Manifest = serde_json::from_value(value)
        .map_err(|error| (name.clone(), format!("invalid knot.jsonc: {error}")))?;
    validate_manifest(&manifest, false).map_err(|cause| (name.clone(), cause))?;
    if let Some(main) = &manifest.main {
        let main_path = directory.join(main);
        read_contained_file(&canonical, &main_path)
            .map_err(|cause| (name.clone(), format!("main {main}: {cause}")))?;
    }
    if let Some(contract) = &manifest.contract {
        read_contained_file(&canonical, &directory.join(contract))
            .map_err(|cause| (name.clone(), format!("contract {contract}: {cause}")))?;
    }
    let contributions = resolve_contributions(&manifest.contributes, |relative| {
        read_contained_file(&canonical, &directory.join(relative))
    })
    .map_err(|cause| (name.clone(), cause))?;
    let mut sources = BTreeMap::new();
    if manifest.main.is_some() {
        collect_sources(directory, directory, &canonical, &mut sources)
            .map_err(|cause| (name, cause))?;
    }
    Ok(InstalledPackage {
        directory: directory.to_path_buf(),
        origin: PackageOrigin::Installed,
        manifest,
        sources,
        contributions,
        assets: PackageAssets::Directory(directory.join("assets")),
    })
}

fn validate_api_version(value: Option<&serde_json::Value>) -> Result<u32, String> {
    let Some(value) = value else {
        return Err(format!(
            "missing apiVersion: expected {SUPPORTED_API_VERSION}, declared <missing>"
        ));
    };
    let valid = value
        .as_f64()
        .is_some_and(|number| number.is_finite() && number > 0.0 && number.fract() == 0.0);
    if !valid {
        return Err(format!(
            "malformed apiVersion: expected positive integer {SUPPORTED_API_VERSION}, declared {value}"
        ));
    }
    if value.as_f64() != Some(SUPPORTED_API_VERSION as f64) {
        return Err(format!(
            "unsupported apiVersion: expected {SUPPORTED_API_VERSION}, declared {value}"
        ));
    }
    Ok(SUPPORTED_API_VERSION)
}

fn deserialize_api_version<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<u32, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    validate_api_version(Some(&value)).map_err(serde::de::Error::custom)
}

pub fn validate_package_api(manifest: &Manifest) -> Result<(), String> {
    validate_api_version(Some(&serde_json::Value::from(manifest.api_version))).map(|_| ())
}

/// Admits a compiled-in package with the same manifest, contribution, and
/// source rules used for installed packages. `sources` and `data` are relative
/// to the package root.
pub fn bundled_package(
    manifest_text: &str,
    sources: BTreeMap<String, Arc<str>>,
    data: &BTreeMap<String, Arc<str>>,
) -> Result<InstalledPackage, String> {
    let value: serde_json::Value =
        jsonc_parser::parse_to_serde_value(manifest_text, &Default::default())
            .map_err(|error| format!("invalid knot.jsonc: {error}"))?;
    validate_api_version(value.get("apiVersion"))?;
    let manifest: Manifest =
        serde_json::from_value(value).map_err(|error| format!("invalid knot.jsonc: {error}"))?;
    validate_manifest(&manifest, true)?;
    validate_bundled_name(&manifest.name)?;
    for (field, path) in [
        ("main", manifest.main.as_ref()),
        ("contract", manifest.contract.as_ref()),
    ] {
        if let Some(path) = path.filter(|path| !sources.contains_key(*path)) {
            return Err(format!("{field} {path}: not captured"));
        }
    }
    let contributions = resolve_contributions(&manifest.contributes, |relative| {
        data.get(relative)
            .map(|text| text.to_string())
            .ok_or_else(|| "not captured".to_owned())
    })?;
    Ok(InstalledPackage {
        directory: PathBuf::from(format!("<bundled>/{}", manifest.name)),
        origin: PackageOrigin::Bundled,
        manifest,
        sources,
        contributions,
        assets: PackageAssets::None,
    })
}

fn validate_manifest(manifest: &Manifest, bundled: bool) -> Result<(), String> {
    validate_package_api(manifest)?;
    validate_name_inner(&manifest.name, bundled)?;
    semver::Version::parse(&manifest.version)
        .map_err(|error| format!("invalid version: {error}"))?;
    if manifest.main.is_none() && manifest.contributes.is_empty() {
        return Err("manifest must declare main or non-empty contributes".into());
    }
    if let Some(main) = &manifest.main {
        validate_relative_module_path("main", main)?;
        if let Some(contract) = &manifest.contract {
            validate_relative_module_path("contract", contract)?;
            if contract == main {
                return Err("contract cannot be the main module".into());
            }
        }
    } else {
        if manifest.contract.is_some() {
            return Err("contract requires main".into());
        }
        if !manifest.entitlements.is_empty() {
            return Err("entitlements require main".into());
        }
    }
    let mut dependencies = BTreeMap::new();
    for (field, list) in [
        ("requires", &manifest.requires),
        ("optional", &manifest.optional),
    ] {
        for dependency in list {
            // Any package may depend on a built-in package, which is the only
            // owner of the reserved scope.
            validate_name_inner(dependency, true)
                .map_err(|error| format!("invalid {field} entry: {error}"))?;
            match dependencies.insert(dependency, field) {
                Some(previous) if previous == field => {
                    return Err(format!("duplicate {field} entry {dependency}"));
                }
                Some(_) => {
                    return Err(format!(
                        "{dependency} is listed in both requires and optional"
                    ));
                }
                None => {}
            }
        }
    }
    let mut entitlements = BTreeSet::new();
    for entitlement in &manifest.entitlements {
        if !entitlements.insert(entitlement) {
            return Err(format!(
                "duplicate entitlements entry {}",
                entitlement.name()
            ));
        }
    }
    for (field, value) in [
        ("displayName", &manifest.display_name),
        ("description", &manifest.description),
        ("author", &manifest.author),
        ("license", &manifest.license),
    ] {
        if value.as_ref().is_some_and(|value| value.trim().is_empty()) {
            return Err(format!("{field} cannot be empty"));
        }
    }
    if let Some(website) = &manifest.website {
        let url = url::Url::parse(website).map_err(|error| format!("invalid website: {error}"))?;
        if !matches!(url.scheme(), "http" | "https") || url.host().is_none() {
            return Err("website must be an absolute HTTP(S) URL".into());
        }
    }
    Ok(())
}

pub fn validate_name(name: &str) -> Result<(), String> {
    validate_name_inner(name, false)
}

/// Built-in identities supplied by the application must use the reserved scope.
pub fn validate_bundled_name(name: &str) -> Result<(), String> {
    validate_name_inner(name, true)?;
    if !name.starts_with("@knot/") {
        return Err(format!(
            "built-in package ID {name} must use the @knot scope"
        ));
    }
    Ok(())
}

fn validate_name_inner(name: &str, allow_reserved_scope: bool) -> Result<(), String> {
    let Some((scope, package)) = name.strip_prefix('@').and_then(|name| name.split_once('/'))
    else {
        return Err(format!(
            "invalid package ID {name}: expected @scope/package"
        ));
    };
    if scope == "knot" && !allow_reserved_scope {
        return Err("@knot is reserved for built-in packages".into());
    }
    for part in [scope, package] {
        if part.is_empty()
            || !part.as_bytes()[0].is_ascii_lowercase()
            || !part.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'-' | b'_' | b'.')
            })
        {
            return Err(format!(
                "invalid package ID {name}: use lowercase ASCII names"
            ));
        }
    }
    Ok(())
}

fn validate_relative_module_path(field: &str, path: &str) -> Result<(), String> {
    validate_relative_file_path(field, path, &["js", "mjs"])
}

fn read_contained_file(canonical_directory: &Path, file: &Path) -> Result<String, String> {
    let target = fs::canonicalize(file)
        .map_err(|error| format!("cannot resolve {}: {error}", file.display()))?;
    if !target.starts_with(canonical_directory) {
        return Err(format!("path escapes package: {}", file.display()));
    }
    if !target.is_file() {
        return Err(format!("not a file: {}", file.display()));
    }
    fs::read_to_string(target).map_err(|error| format!("cannot read {}: {error}", file.display()))
}

fn collect_sources(
    root: &Path,
    directory: &Path,
    canonical_root: &Path,
    sources: &mut BTreeMap<String, Arc<str>>,
) -> Result<(), String> {
    for path in sorted_entries(directory)? {
        let metadata = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if metadata.is_dir() {
            collect_sources(root, &path, canonical_root, sources)?;
        } else if path
            .extension()
            .is_some_and(|extension| extension == "js" || extension == "mjs")
        {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .components()
                .map(|part| {
                    part.as_os_str()
                        .to_str()
                        .map(str::to_owned)
                        .ok_or_else(|| format!("non-UTF-8 module path: {}", path.display()))
                })
                .collect::<Result<Vec<_>, _>>()?
                .join("/");
            let source = read_contained_file(canonical_root, &path)?;
            sources.insert(relative, Arc::from(source));
        } else if metadata.file_type().is_symlink() && path.is_dir() {
            return Err(format!(
                "symlinked directory is unsupported: {}",
                path.display()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
