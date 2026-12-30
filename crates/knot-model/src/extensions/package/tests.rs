use super::*;

fn package(root: &Path, directory: &str, manifest: &str) -> PathBuf {
    let path = root.join(directory);
    fs::create_dir_all(path.join("dist")).unwrap();
    fs::write(path.join("knot.jsonc"), manifest).unwrap();
    fs::write(path.join("dist/main.js"), "import './helper.js';").unwrap();
    fs::write(path.join("dist/helper.js"), "export const value = 1;").unwrap();
    path
}

const VALID: &str = r#"{
    // Human-facing metadata is optional.
    "name": "@example/tools",
    "apiVersion": 1, "version": "1.2.3",
    "main": "dist/main.js",
    "requires": ["@example/base"],
    "displayName": "Tools",
    "description": "Editing tools",
    "author": "Example",
    "website": "https://example.com/tools",
    "license": "MIT",
}"#;

#[test]
fn api_version_diagnostics_preserve_identity_before_entry_capture() {
    let root = tempfile::tempdir().unwrap();
    let path = package(root.path(), "@example/tools", VALID);
    // Unsupported admission must win over an unreadable entry.
    fs::write(path.join("dist/main.js"), [0xff]).unwrap();
    for (value, kind) in [
        (None, "missing"),
        (Some(serde_json::Value::Null), "malformed"),
        (Some(serde_json::json!("1")), "malformed"),
        (Some(serde_json::json!(true)), "malformed"),
        (Some(serde_json::json!([])), "malformed"),
        (Some(serde_json::json!({})), "malformed"),
        (Some(serde_json::json!(0)), "malformed"),
        (Some(serde_json::json!(-1)), "malformed"),
        (Some(serde_json::json!(1.5)), "malformed"),
        (Some(serde_json::json!(2)), "unsupported"),
        (Some(serde_json::json!(2.0)), "unsupported"),
        (Some(serde_json::json!(u64::MAX)), "unsupported"),
    ] {
        let mut manifest =
            serde_json::json!({"name":"@example/tools","version":"1.0.0","main":"dist/main.js"});
        if let Some(value) = &value {
            manifest["apiVersion"] = value.clone();
        }
        fs::write(path.join("knot.jsonc"), manifest.to_string()).unwrap();
        let report = discover(root.path());
        assert!(report.packages.is_empty());
        let diagnostic = &report.diagnostics[0];
        assert_eq!(diagnostic.name.as_deref(), Some("@example/tools"));
        assert!(
            diagnostic.cause.contains(&format!("{kind} apiVersion")),
            "{diagnostic:?}"
        );
        assert!(diagnostic.cause.contains("expected"));
        assert!(diagnostic.cause.contains("1"));
        let declared = value
            .as_ref()
            .map(serde_json::Value::to_string)
            .unwrap_or_else(|| "<missing>".into());
        assert!(
            diagnostic.cause.contains(&format!("declared {declared}")),
            "{diagnostic:?}"
        );
        assert!(!diagnostic.cause.contains("main dist/main.js"));
    }
}

#[test]
fn supported_version_accepts_json_integer_spellings_and_retains_other_validation() {
    let root = tempfile::tempdir().unwrap();
    let path = package(root.path(), "@example/tools", VALID);
    for version in ["1", "1.0", "1e0"] {
        let manifest = format!(
            r#"{{"name":"@example/tools","version":"1.0.0","apiVersion":{version},"main":"dist/main.js"}}"#
        );
        fs::write(path.join("knot.jsonc"), manifest).unwrap();
        let report = discover(root.path());
        assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
        assert_eq!(
            report.packages[0].manifest.api_version,
            SUPPORTED_API_VERSION
        );
    }
    fs::write(path.join("knot.jsonc"), r#"{"name":"@example/tools","version":"1.0.0","apiVersion":1,"main":"dist/main.js","unknown":true}"#).unwrap();
    let report = discover(root.path());
    assert_eq!(
        report.diagnostics[0].name.as_deref(),
        Some("@example/tools")
    );
    assert!(report.diagnostics[0].cause.contains("unknown field"));
}

#[test]
fn duplicate_id_with_rejected_version_invalidates_all_peers() {
    for version in [
        None,
        Some(serde_json::json!("1")),
        Some(serde_json::json!(2)),
    ] {
        let root = tempfile::tempdir().unwrap();
        package(root.path(), "@example/tools", VALID);
        let mut manifest =
            serde_json::json!({"name":"@example/tools","version":"1.0.0","main":"dist/main.js"});
        if let Some(version) = version {
            manifest["apiVersion"] = version;
        }
        package(root.path(), "@example/other", &manifest.to_string());
        let report = discover(root.path());
        assert!(report.packages.is_empty());
        assert_eq!(report.diagnostics.len(), 2);
        assert!(
            report
                .diagnostics
                .iter()
                .all(
                    |diagnostic| diagnostic.name.as_deref() == Some("@example/tools")
                        && diagnostic.cause.contains("duplicate package ID")
                )
        );
        assert!(
            report
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.cause.contains("apiVersion"))
        );
    }
}

#[test]
fn discovers_jsonc_and_captures_local_modules() {
    let temp = tempfile::tempdir().unwrap();
    package(temp.path(), "@example/tools", VALID);
    fs::create_dir_all(temp.path().join("ignored/subdirectory")).unwrap();
    let report = discover(temp.path());
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    assert_eq!(report.packages.len(), 1);
    let installed = &report.packages[0];
    assert_eq!(installed.manifest.requires, ["@example/base"]);
    assert_eq!(installed.manifest.display_name.as_deref(), Some("Tools"));
    assert_eq!(installed.sources.len(), 2);
    assert_eq!(
        installed.sources["dist/helper.js"].as_ref(),
        "export const value = 1;"
    );
    fs::write(installed.directory.join("dist/helper.js"), "changed").unwrap();
    assert_eq!(
        installed.sources["dist/helper.js"].as_ref(),
        "export const value = 1;"
    );
}

#[test]
fn validates_required_fields_and_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let path = package(temp.path(), "@example/tools", VALID);
    for (manifest, expected) in [
        (
            r#"{"name":"@example/tools","apiVersion":1,"main":"dist/main.js"}"#,
            "version",
        ),
        (
            r#"{"name":"@example/tools","apiVersion": 1, "version":"nope","main":"dist/main.js"}"#,
            "version",
        ),
        (
            r#"{"name":"@example/tools","apiVersion": 1, "version":"1.0.0","main":"../main.js"}"#,
            "main path",
        ),
        (
            r#"{"name":"@example/tools","apiVersion": 1, "version":"1.0.0","main":"dist/main.js","website":"file:///tmp/x"}"#,
            "website",
        ),
        (
            r#"{"name":"@example/tools","apiVersion": 1, "version":"1.0.0","main":"dist/main.js","author":" "}"#,
            "author",
        ),
        (
            r#"{"name":"@knot/tools","apiVersion": 1, "version":"1.0.0","main":"dist/main.js"}"#,
            "reserved",
        ),
        (
            r#"{"name":"@Example/tools","apiVersion": 1, "version":"1.0.0","main":"dist/main.js"}"#,
            "lowercase",
        ),
        ("{ invalid", "invalid knot.jsonc"),
    ] {
        fs::write(path.join("knot.jsonc"), manifest).unwrap();
        let report = discover(temp.path());
        assert!(report.packages.is_empty());
        assert!(
            report.diagnostics[0].cause.contains(expected),
            "{:?}",
            report.diagnostics
        );
    }
}

#[test]
fn reports_name_mismatch_and_duplicate_ids() {
    let temp = tempfile::tempdir().unwrap();
    package(temp.path(), "@example/other", VALID);
    let report = discover(temp.path());
    assert!(report.packages.is_empty());
    assert!(
        report.diagnostics[0]
            .cause
            .contains("directory/name mismatch")
    );

    package(temp.path(), "@example/tools", VALID);
    let report = discover(temp.path());
    assert!(report.packages.is_empty());
    assert_eq!(report.diagnostics.len(), 2);
    assert!(
        report
            .diagnostics
            .iter()
            .all(|item| item.cause.contains("duplicate package ID"))
    );
}

#[test]
fn duplicate_id_invalidates_a_valid_package_even_when_peer_has_an_invalid_main() {
    let temp = tempfile::tempdir().unwrap();
    package(temp.path(), "@example/tools", VALID);
    let invalid = package(temp.path(), "@example/other", VALID);
    fs::remove_file(invalid.join("dist/main.js")).unwrap();
    let report = discover(temp.path());
    assert!(report.packages.is_empty());
    assert_eq!(report.diagnostics.len(), 2);
    assert!(
        report
            .diagnostics
            .iter()
            .all(|item| item.cause.contains("duplicate package ID"))
    );
    assert!(
        report
            .diagnostics
            .iter()
            .any(|item| item.cause.contains("main dist/main.js"))
    );
}

#[test]
fn accepts_missing_root_and_rejects_missing_main() {
    let temp = tempfile::tempdir().unwrap();
    assert!(discover(&temp.path().join("missing")).packages.is_empty());
    let path = package(temp.path(), "@example/tools", VALID);
    fs::remove_file(path.join("dist/main.js")).unwrap();
    let report = discover(temp.path());
    assert!(report.diagnostics[0].cause.contains("main dist/main.js"));
}

#[test]
fn defaults_optional_fields_and_rejects_duplicate_dependencies() {
    let temp = tempfile::tempdir().unwrap();
    let path = package(
        temp.path(),
        "@example/tools",
        r#"{
        "name": "@example/tools", "apiVersion": 1, "version": "1.0.0", "main": "dist/main.js"
    }"#,
    );
    let report = discover(temp.path());
    assert!(report.diagnostics.is_empty());
    assert!(report.packages[0].manifest.requires.is_empty());
    assert_eq!(report.packages[0].manifest.author, None);
    fs::write(
        path.join("knot.jsonc"),
        r#"{
        "name": "@example/tools", "apiVersion": 1, "version": "1.0.0", "main": "dist/main.js",
        "requires": ["@example/base", "@example/base"]
    }"#,
    )
    .unwrap();
    let report = discover(temp.path());
    assert!(report.diagnostics[0].cause.contains("duplicate requires"));
}

#[test]
fn accepts_mjs_entry_and_local_module() {
    let temp = tempfile::tempdir().unwrap();
    let path = package(
        temp.path(),
        "@example/tools",
        r#"{
        "name": "@example/tools", "apiVersion": 1, "version": "1.0.0", "main": "dist/main.mjs"
    }"#,
    );
    fs::write(path.join("dist/main.mjs"), "import './helper.mjs';").unwrap();
    fs::write(path.join("dist/helper.mjs"), "export {};").unwrap();
    let report = discover(temp.path());
    assert!(report.diagnostics.is_empty());
    assert!(report.packages[0].sources.contains_key("dist/main.mjs"));
    assert!(report.packages[0].sources.contains_key("dist/helper.mjs"));
}

#[cfg(unix)]
#[test]
fn rejects_file_and_directory_symlink_escapes() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("external.js"), "export {};").unwrap();
    let path = package(temp.path(), "@example/tools", VALID);
    fs::remove_file(path.join("dist/main.js")).unwrap();
    symlink(
        outside.path().join("external.js"),
        path.join("dist/main.js"),
    )
    .unwrap();
    let report = discover(temp.path());
    assert!(report.diagnostics[0].cause.contains("path escapes package"));

    fs::remove_file(path.join("dist/main.js")).unwrap();
    fs::write(path.join("dist/main.js"), "export {};").unwrap();
    symlink(outside.path(), path.join("linked")).unwrap();
    let report = discover(temp.path());
    assert!(report.diagnostics[0].cause.contains("symlinked directory"));
}

#[cfg(unix)]
#[test]
fn permits_file_symlinks_within_package_and_rejects_scope_symlinks() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let path = package(temp.path(), "@example/tools", VALID);
    symlink(path.join("dist/helper.js"), path.join("dist/alias.js")).unwrap();
    let report = discover(temp.path());
    assert!(report.diagnostics.is_empty());
    assert_eq!(
        report.packages[0].sources["dist/alias.js"].as_ref(),
        "export const value = 1;"
    );

    symlink(temp.path().join("@example"), temp.path().join("@linked")).unwrap();
    let report = discover(temp.path());
    assert_eq!(report.packages.len(), 1);
    assert!(
        report.diagnostics[0]
            .cause
            .contains("scope directory cannot be a symlink")
    );
}

/// The discovery of one compiled-in package.
fn bundled() -> DiscoveryReport {
    let package = bundled_package(
        r#"{"name":"@knot/fixture","apiVersion":1,"version":"0.1.0","main":"dist/main.js"}"#,
        BTreeMap::from([
            ("dist/main.js".to_owned(), Arc::from("import './other.js';")),
            ("dist/other.js".to_owned(), Arc::from("export {};")),
        ]),
        &BTreeMap::new(),
    )
    .unwrap();
    DiscoveryReport {
        packages: vec![package],
        diagnostics: Vec::new(),
    }
}

#[test]
fn bundled_packages_merge_with_installed_discovery() {
    let temp = tempfile::tempdir().unwrap();
    package(temp.path(), "@example/tools", VALID);
    let report = discover_all(temp.path(), bundled());
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let bundled = report
        .packages
        .iter()
        .find(|package| {
            package.origin == PackageOrigin::Bundled && package.manifest.name == "@knot/fixture"
        })
        .expect("bundled package is discovered");
    assert!(bundled.sources.contains_key("dist/main.js"));
    assert!(bundled.sources.contains_key("dist/other.js"));
    assert!(
        bundled
            .sources
            .keys()
            .all(|path| path.starts_with("dist/") && path.ends_with(".js"))
    );
    assert_eq!(
        bundled.module_root().unwrap(),
        "file:///knot/bundled/%40knot/fixture/"
    );
    assert!(report.packages.iter().any(|package| {
        package.origin == PackageOrigin::Installed && package.manifest.name == "@example/tools"
    }));
}

#[test]
fn installed_packages_cannot_claim_the_bundled_identity() {
    let temp = tempfile::tempdir().unwrap();
    package(
        temp.path(),
        "@knot/fixture",
        r#"{"name":"@knot/fixture","apiVersion":1,"version":"1.0.0","main":"dist/main.js"}"#,
    );
    let report = discover_all(temp.path(), bundled());
    let claimed = report
        .packages
        .iter()
        .filter(|package| package.manifest.name == "@knot/fixture")
        .collect::<Vec<_>>();
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed[0].origin, PackageOrigin::Bundled);
    let conflict = report
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.cause.contains("@knot/fixture"))
        .expect("the rejected directory is reported");
    assert_eq!(conflict.name, None);
    assert!(conflict.cause.contains("reserved"));
    assert!(conflict.cause.contains("bundled package supplies"));
}

#[test]
fn reserved_scope_is_owned_by_bundled_packages_only() {
    assert!(validate_name("@knot/projects").is_err());
    assert!(validate_bundled_name("@knot/projects").is_ok());
    let dependent: Manifest = serde_json::from_str(
        r#"{"name":"@example/tools","apiVersion":1,"version":"1.0.0","main":"main.js","requires":["@knot/projects"]}"#,
    )
    .unwrap();
    assert!(validate_manifest(&dependent, false).is_ok());
    let owned: Manifest = serde_json::from_str(
        r#"{"name":"@knot/tools","apiVersion":1,"version":"1.0.0","main":"main.js"}"#,
    )
    .unwrap();
    assert!(validate_manifest(&owned, false).is_err());
    assert!(validate_manifest(&owned, true).is_ok());
}

#[test]
fn bundled_admission_rejects_missing_sources_and_installed_scope() {
    let sources = BTreeMap::from([("dist/main.js".to_owned(), Arc::from("export {};"))]);
    let data = BTreeMap::new();
    assert!(
        bundled_package(
            r#"{"name":"@knot/projects","apiVersion":1,"version":"1.0.0","main":"dist/main.js"}"#,
            sources.clone(),
            &data,
        )
        .is_ok()
    );
    assert!(
        bundled_package(
            r#"{"name":"@knot/projects","apiVersion":1,"version":"1.0.0","main":"missing.js"}"#,
            sources.clone(),
            &data,
        )
        .unwrap_err()
        .contains("not captured")
    );
    assert!(
        bundled_package(
            r#"{"name":"@example/projects","apiVersion":1,"version":"1.0.0","main":"dist/main.js"}"#,
            sources,
            &data,
        )
        .unwrap_err()
        .contains("@knot scope")
    );
}

#[test]
fn entitlements_default_to_empty_and_unknown_or_duplicate_names_are_manifest_errors() {
    let root = tempfile::tempdir().unwrap();
    package(root.path(), "@example/tools", VALID);
    let report = discover(root.path());
    assert!(report.packages[0].manifest.entitlements.is_empty());

    let declared = |entitlements: &str| {
        let root = tempfile::tempdir().unwrap();
        package(
            root.path(),
            "@example/tools",
            &format!(
                r#"{{"name":"@example/tools","apiVersion":1,"version":"1.0.0","main":"dist/main.js","entitlements":{entitlements}}}"#
            ),
        );
        discover(root.path())
    };
    let report = declared(r#"["process"]"#);
    assert_eq!(
        report.packages[0].manifest.entitlements,
        [Entitlement::Process]
    );
    let report = declared(r#"["process", "network"]"#);
    assert_eq!(
        report.packages[0].manifest.entitlements,
        [Entitlement::Process, Entitlement::Network]
    );
    assert_eq!(Entitlement::Network.summary(), "reach the network");
    let report = declared(r#"["teleport"]"#);
    assert!(report.packages.is_empty());
    assert!(report.diagnostics[0].cause.contains("teleport"));
    let report = declared(r#"["process", "process"]"#);
    assert!(
        report.diagnostics[0]
            .cause
            .contains("duplicate entitlements")
    );
}

#[test]
fn a_contract_module_is_a_captured_relative_path_other_than_main() {
    let temp = tempfile::tempdir().unwrap();
    let manifest = |contract: &str| {
        format!(
            r#"{{"name":"@example/tools","apiVersion":1,"version":"1.0.0","main":"dist/main.js","contract":{contract:?}}}"#
        )
    };
    let path = package(temp.path(), "@example/tools", &manifest("dist/helper.js"));
    let report = discover(temp.path());
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    assert_eq!(
        report.packages[0].manifest.contract.as_deref(),
        Some("dist/helper.js")
    );
    for (contract, expected) in [
        ("../contract.js", "invalid contract path"),
        ("dist/contract.ts", "invalid contract path"),
        ("dist/main.js", "contract cannot be the main module"),
        ("dist/missing.js", "contract dist/missing.js"),
    ] {
        fs::write(path.join("knot.jsonc"), manifest(contract)).unwrap();
        let report = discover(temp.path());
        assert!(report.packages.is_empty());
        assert!(
            report.diagnostics[0].cause.contains(expected),
            "{contract}: {:?}",
            report.diagnostics
        );
    }
    let sources = BTreeMap::from([("dist/main.js".to_owned(), Arc::from("export {};"))]);
    assert!(
        bundled_package(
            r#"{"name":"@knot/projects","apiVersion":1,"version":"1.0.0","main":"dist/main.js","contract":"dist/contract.js"}"#,
            sources,
            &BTreeMap::new(),
        )
        .unwrap_err()
        .contains("contract dist/contract.js: not captured")
    );
}

#[test]
fn an_installed_package_serves_its_assets_folder_only() {
    let root = tempfile::tempdir().unwrap();
    let path = package(root.path(), "@example/tools", VALID);
    fs::create_dir_all(path.join("assets/img")).unwrap();
    fs::write(path.join("assets/app.js"), "1").unwrap();
    fs::write(path.join("assets/img/a b.png"), "png").unwrap();
    let report = discover(root.path());
    let assets = &report.packages[0].assets;

    let (bytes, content_type) = assets.serve("/assets/app.js").unwrap();
    assert_eq!(
        (bytes.as_slice(), content_type),
        (&b"1"[..], "text/javascript; charset=utf-8")
    );
    assert_eq!(
        assets.serve("/assets/img/a%20b.png").unwrap().1,
        "image/png"
    );
    for refused in [
        "/assets/missing.js",
        "/assets/../knot.jsonc",
        "/assets/%2e%2e/knot.jsonc",
        "/knot.jsonc",
        "/assets/img",
    ] {
        assert!(assets.serve(refused).is_none(), "{refused}");
    }
}

#[cfg(unix)]
#[test]
fn a_symlink_out_of_the_assets_folder_is_not_served() {
    let root = tempfile::tempdir().unwrap();
    let path = package(root.path(), "@example/tools", VALID);
    fs::create_dir_all(path.join("assets")).unwrap();
    std::os::unix::fs::symlink(path.join("knot.jsonc"), path.join("assets/leak")).unwrap();
    let report = discover(root.path());
    assert!(report.packages[0].assets.serve("/assets/leak").is_none());
}

#[test]
fn a_bundled_package_serves_its_embedded_assets() {
    let assets = PackageAssets::Embedded(&[("img/a.svg", b"<svg/>"), ("b.css", b"x")]);
    assert_eq!(
        assets.serve("/assets/img/a.svg"),
        Some((b"<svg/>".to_vec(), "image/svg+xml"))
    );
    assert!(assets.serve("/assets/img").is_none());
    assert!(PackageAssets::None.serve("/assets/b.css").is_none());
}

#[test]
fn code_free_manifest_requires_contributes_and_forbids_contract_or_entitlements() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("@example/declarative");
    fs::create_dir_all(&dir).unwrap();
    for (manifest, expected) in [
        (
            r#"{"name":"@example/declarative","apiVersion":1,"version":"1.0.0"}"#,
            "main or non-empty contributes",
        ),
        (
            r#"{"name":"@example/declarative","apiVersion":1,"version":"1.0.0","contributes":{}}"#,
            "main or non-empty contributes",
        ),
        (
            r#"{"name":"@example/declarative","apiVersion":1,"version":"1.0.0","contract":"dist/c.js","contributes":{"icons":{"file.x":{"lucide":"file"}}}}"#,
            "contract requires main",
        ),
        (
            r#"{"name":"@example/declarative","apiVersion":1,"version":"1.0.0","entitlements":["process"],"contributes":{"icons":{"file.x":{"lucide":"file"}}}}"#,
            "entitlements require main",
        ),
    ] {
        fs::write(dir.join("knot.jsonc"), manifest).unwrap();
        let report = discover(temp.path());
        assert!(report.packages.is_empty(), "{manifest}");
        assert!(
            report.diagnostics[0].cause.contains(expected),
            "{manifest}: {:?}",
            report.diagnostics
        );
    }
}

#[test]
fn discovers_code_free_and_bundled_contributions_with_multi_file_queries() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("@example/pack");
    fs::create_dir_all(dir.join("queries")).unwrap();
    fs::create_dir_all(dir.join("themes")).unwrap();
    fs::create_dir_all(dir.join("presets")).unwrap();

    fs::write(
        dir.join("queries/ecma.scm"),
        "; ecma\n(identifier) @variable",
    )
    .unwrap();
    fs::write(dir.join("queries/jsx.scm"), "(jsx_element) @tag").unwrap();
    fs::write(dir.join("queries/folds.scm"), "(block) @fold\n").unwrap();
    fs::write(
        dir.join("themes/night.jsonc"),
        r##"{
            // JSONC comments are accepted in theme data files.
            "name": "Night",
            "appearance": "dark",
            "colors": { "background": "#101216" },
            "syntax": { "keyword": { "color": "#ff7b72", "fontWeight": 600 } },
            "chrome": { "cardRadius": 6 }
        }"##,
    )
    .unwrap();
    fs::write(
        dir.join("presets/vscode.jsonc"),
        r#"{
            "name": "vscode",
            "title": "VS Code",
            "base": "knot",
            "bindings": [{ "key": "secondary-d", "command": null, "view": "editor" }]
        }"#,
    )
    .unwrap();

    let manifest = r##"{
        "name": "@example/pack",
        "apiVersion": 1,
        "version": "1.0.0",
        "contributes": {
            "colors": [
                {
                    "key": "icon.tsx",
                    "description": "The tsx file icon",
                    "defaults": { "dark": "#3178c6", "light": "info" }
                }
            ],
            "icons": {
                "file.typescriptreact": { "lucide": "file-code", "color": "icon.tsx" }
            },
            "languages": [
                {
                    "id": "typescriptreact",
                    "name": "TSX",
                    "grammar": "tsx",
                    "fileExtensions": ["tsx"],
                    "queries": {
                        "highlights": ["queries/ecma.scm", "queries/jsx.scm"],
                        "folds": "queries/folds.scm"
                    },
                    "comments": { "line": ["//"], "block": ["/*", "*/"] },
                    "brackets": [{ "open": "{", "close": "}" }],
                    "autoCloseBefore": ";,)",
                    "settings": { "editor.tabSize": 2 }
                }
            ],
            "themes": ["themes/night.jsonc"],
            "keymapPresets": ["presets/vscode.jsonc"]
        }
    }"##;
    fs::write(dir.join("knot.jsonc"), manifest).unwrap();

    let report = discover(temp.path());
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let pkg = &report.packages[0];
    assert_eq!(pkg.manifest.main, None);
    assert!(pkg.sources.is_empty());
    assert_eq!(pkg.contributions.colors.len(), 1);
    assert_eq!(pkg.contributions.colors[0].key, "icon.tsx");
    assert_eq!(pkg.contributions.icons.len(), 1);
    assert_eq!(pkg.contributions.icons[0].0, "file.typescriptreact");
    let lang = &pkg.contributions.languages[0];
    assert_eq!(lang.info.id, "typescriptreact");
    assert_eq!(
        lang.queries.highlights,
        "; ecma\n(identifier) @variable\n(jsx_element) @tag"
    );
    assert_eq!(lang.queries.folds, "(block) @fold\n");
    assert!(lang.queries.indents.is_empty());
    assert_eq!(lang.settings["editor.tabSize"], serde_json::json!(2));
    assert_eq!(pkg.contributions.themes[0].name, "Night");
    assert_eq!(pkg.contributions.keymap_presets[0].name, "vscode");

    // Bundled code-free packages resolve the same data from embedded maps.
    let bundled_manifest = manifest.replace("@example/pack", "@knot/pack");
    let data = BTreeMap::from([
        (
            "queries/ecma.scm".to_owned(),
            Arc::from("; ecma\n(identifier) @variable"),
        ),
        (
            "queries/jsx.scm".to_owned(),
            Arc::from("(jsx_element) @tag"),
        ),
        ("queries/folds.scm".to_owned(), Arc::from("(block) @fold\n")),
        (
            "themes/night.jsonc".to_owned(),
            Arc::from(fs::read_to_string(dir.join("themes/night.jsonc")).unwrap()),
        ),
        (
            "presets/vscode.jsonc".to_owned(),
            Arc::from(fs::read_to_string(dir.join("presets/vscode.jsonc")).unwrap()),
        ),
    ]);
    let bundled = bundled_package(&bundled_manifest, BTreeMap::new(), &data).unwrap();
    assert_eq!(bundled.contributions, pkg.contributions);

    let mut missing = data;
    missing.remove("queries/jsx.scm");
    let err = bundled_package(&bundled_manifest, BTreeMap::new(), &missing).unwrap_err();
    assert!(
        err.contains("queries/jsx.scm") && err.contains("not captured"),
        "{err}"
    );
}

#[test]
fn rejects_invalid_contribution_paths_and_malformed_data_files() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("@example/bad");
    fs::create_dir_all(dir.join("queries")).unwrap();
    fs::create_dir_all(dir.join("themes")).unwrap();
    fs::create_dir_all(dir.join("presets")).unwrap();
    fs::write(dir.join("queries/ok.scm"), "(identifier) @variable").unwrap();

    let check = |contributes: &str, expected: &str| {
        let manifest = format!(
            r#"{{"name":"@example/bad","apiVersion":1,"version":"1.0.0","contributes":{contributes}}}"#
        );
        fs::write(dir.join("knot.jsonc"), manifest).unwrap();
        let report = discover(temp.path());
        assert!(report.packages.is_empty(), "{contributes}");
        assert!(
            report.diagnostics[0].cause.contains(expected),
            "{contributes}: {:?}",
            report.diagnostics
        );
    };

    // Path traversal, wrong extension, backslashes, and empty query arrays.
    check(
        r#"{"themes":["../outside.jsonc"]}"#,
        "invalid themes path ../outside.jsonc",
    );
    check(
        r#"{"themes":["themes\\night.jsonc"]}"#,
        "invalid themes path",
    );
    check(r#"{"themes":["themes/night.json"]}"#, "invalid themes path");
    check(
        r#"{"keymapPresets":["/abs/preset.jsonc"]}"#,
        "invalid keymapPresets path",
    );
    check(
        r#"{"languages":[{"id":"rust","name":"Rust","grammar":"rust","queries":{"highlights":[]}}]}"#,
        "query path list must be nonempty",
    );
    check(
        r#"{"languages":[{"id":"rust","name":"Rust","grammar":"rust","queries":{"highlights":"queries/ok.txt"}}]}"#,
        "expected a relative .scm path",
    );

    // Color, icon, language token, theme, and preset validation diagnostics.
    check(
        r##"{"colors":[{"key":"","description":"x","defaults":{"dark":"#000000","light":"#ffffff"}}]}"##,
        "color key must be nonempty",
    );
    check(
        r##"{"colors":[{"key":"icon.x","description":"x","defaults":{"dark":"#12","light":"#ffffff"}}]}"##,
        "color icon.x: dark default",
    );
    check(
        r#"{"icons":{"bad name":{"lucide":"file"}}}"#,
        "icon name must use letters",
    );
    check(
        r#"{"icons":{"file.x":{}}}"#,
        "icons.file.x must have exactly one of svg and lucide",
    );
    check(
        r#"{"languages":[{"id":"bad id","name":"X","grammar":"x","queries":{"highlights":"queries/ok.scm"}}]}"#,
        "language id must be nonempty and contain no whitespace",
    );
    check(
        r#"{"languages":[{"id":"x","name":"X","grammar":"x","fileExtensions":[".rs"],"queries":{"highlights":"queries/ok.scm"}}]}"#,
        "omit the leading dot",
    );
    check(
        r#"{"languages":[{"id":"x","name":"X","grammar":"x","comments":{"line":[" // "]},"queries":{"highlights":"queries/ok.scm"}}]}"#,
        "without surrounding whitespace",
    );

    fs::write(
        dir.join("themes/bad-color.jsonc"),
        r#"{"name":"Bad","appearance":"dark","colors":{"background":"nope"}}"#,
    )
    .unwrap();
    check(
        r#"{"themes":["themes/bad-color.jsonc"]}"#,
        "theme themes/bad-color.jsonc: colors.background must be #rrggbb or #rrggbbaa",
    );

    fs::write(
        dir.join("themes/bad-capture.jsonc"),
        r##"{"name":"Bad","appearance":"dark","syntax":{"not_a_capture":{"color":"#ffffff"}}}"##,
    )
    .unwrap();
    check(
        r#"{"themes":["themes/bad-capture.jsonc"]}"#,
        "theme themes/bad-capture.jsonc: not_a_capture is not a highlight capture name or prefix",
    );

    fs::write(
        dir.join("presets/bad.jsonc"),
        r#"{"name":"bad","title":"Bad","base":"other","bindings":[]}"#,
    )
    .unwrap();
    check(
        r#"{"keymapPresets":["presets/bad.jsonc"]}"#,
        "keymapPreset presets/bad.jsonc: keymap preset base must be \"knot\"",
    );
}

#[cfg(unix)]
#[test]
fn rejects_data_file_symlinks_escaping_package_root() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("leak.scm"), "(identifier) @variable\n").unwrap();
    fs::write(
        outside.path().join("leak.jsonc"),
        r#"{"name":"Leak","appearance":"dark"}"#,
    )
    .unwrap();

    let dir = temp.path().join("@example/escape");
    fs::create_dir_all(dir.join("queries")).unwrap();
    fs::create_dir_all(dir.join("themes")).unwrap();
    symlink(
        outside.path().join("leak.scm"),
        dir.join("queries/highlights.scm"),
    )
    .unwrap();
    symlink(
        outside.path().join("leak.jsonc"),
        dir.join("themes/leak.jsonc"),
    )
    .unwrap();

    fs::write(
        dir.join("knot.jsonc"),
        r#"{
            "name": "@example/escape",
            "apiVersion": 1,
            "version": "1.0.0",
            "contributes": {
                "languages": [{
                    "id": "x",
                    "name": "X",
                    "grammar": "x",
                    "queries": { "highlights": "queries/highlights.scm" }
                }]
            }
        }"#,
    )
    .unwrap();
    let report = discover(temp.path());
    assert!(report.packages.is_empty());
    assert!(
        report.diagnostics[0].cause.contains("path escapes package"),
        "{:?}",
        report.diagnostics
    );

    fs::write(
        dir.join("knot.jsonc"),
        r#"{
            "name": "@example/escape",
            "apiVersion": 1,
            "version": "1.0.0",
            "contributes": { "themes": ["themes/leak.jsonc"] }
        }"#,
    )
    .unwrap();
    let report = discover(temp.path());
    assert!(report.packages.is_empty());
    assert!(
        report.diagnostics[0].cause.contains("path escapes package"),
        "{:?}",
        report.diagnostics
    );
}
