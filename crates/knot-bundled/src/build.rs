//! The build-script helpers that compile TypeScript with the lockfile-pinned
//! compiler in `scripts/extensions`. A group crate's `build.rs` names its
//! bundled packages; each is recompiled only when its own inputs (its sources,
//! its tsconfig, and the shared source under `extensions/lib` that tsconfig
//! includes) or a shared input changed, and the compiled sources are emitted as a generated
//! `PACKAGES` table for the crate to include. The host crate compiles its own
//! modules the same way with [`compile_host_modules`].

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Compiles the packages `@knot/<name>` for each name in `packages` and writes
/// `bundled_packages.rs` to `OUT_DIR`. Call it from a build script in a crate
/// two levels below the workspace root.
pub fn compile_packages(packages: &[&str]) {
    let root = workspace_root();
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let tools = root.join("scripts/extensions");
    let bundled = root.join("extensions/@knot");

    let shared = [
        tools.join("package-lock.json"),
        tools.join("tsconfig.base.json"),
        root.join("crates/knot-host/src/js/knot.d.ts"),
    ];
    for input in &shared {
        println!("cargo::rerun-if-changed={}", input.display());
    }

    verify_tools(&tools);

    let mut shared_fingerprint = String::new();
    for input in &shared {
        fingerprint(input, &mut shared_fingerprint);
    }

    let mut table = String::from("pub const PACKAGES: &[knot_bundled::BundledSource] = &[\n");
    for name in packages {
        let package = bundled.join(name);
        println!("cargo::rerun-if-changed={}", package.display());
        let dist = out.join("extensions").join(name).join("dist");
        let stamp = out.join("extensions").join(format!("{name}.fingerprint"));
        let mut current = shared_fingerprint.clone();
        fingerprint(&package.join("src"), &mut current);
        fingerprint(&package.join("tsconfig.json"), &mut current);
        for library in library_sources(&root, &package) {
            println!("cargo::rerun-if-changed={}", library.display());
            fingerprint(&library, &mut current);
        }
        compile_when_stale(
            &tools,
            &package.join("tsconfig.json"),
            &dist,
            &stamp,
            &current,
        );

        let mut modules = Vec::new();
        collect_modules(&dist, &dist, &mut modules);
        writeln!(
            table,
            "    knot_bundled::BundledSource {{\n        manifest: include_str!({:?}),\n        sources: &[",
            package.join("knot.jsonc").to_str().unwrap()
        )
        .unwrap();
        for (relative, path) in modules {
            writeln!(
                table,
                "            ({:?}, include_str!({:?})),",
                format!("dist/{relative}"),
                path.to_str().unwrap()
            )
            .unwrap();
        }
        table.push_str("        ],\n        assets: &[\n");
        let mut assets = Vec::new();
        collect_assets(
            &package.join("assets"),
            &package.join("assets"),
            &mut assets,
        );
        for (relative, path) in assets {
            writeln!(
                table,
                "            ({relative:?}, include_bytes!({:?})),",
                path.to_str().unwrap()
            )
            .unwrap();
        }
        table.push_str("        ],\n    },\n");
    }
    table.push_str("];\n");
    fs::write(out.join("bundled_packages.rs"), table).unwrap();
}

/// Compiles the host's own TypeScript modules (the `.ts` files named by
/// `crates/knot-host/src/js/tsconfig.json`) into `OUT_DIR/host-js` and returns
/// that directory. The project is checked against the same pinned compiler, and
/// is recompiled only when something in its directory or the lockfile changed.
/// Call it from the build script of a crate two levels below the workspace root.
pub fn compile_host_modules() -> PathBuf {
    let root = workspace_root();
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let tools = root.join("scripts/extensions");
    let project = root.join("crates/knot-host/src/js");

    let lockfile = tools.join("package-lock.json");
    println!("cargo::rerun-if-changed={}", lockfile.display());
    println!("cargo::rerun-if-changed={}", project.display());
    verify_tools(&tools);

    let mut current = String::new();
    fingerprint(&lockfile, &mut current);
    fingerprint(&project, &mut current);
    let dist = out.join("host-js");
    let stamp = out.join("host-js.fingerprint");
    compile_when_stale(
        &tools,
        &project.join("tsconfig.json"),
        &dist,
        &stamp,
        &current,
    );
    dist
}

// Not canonicalized: on Windows that yields a verbatim `\\?\` path, which tsc
// cannot open.
fn workspace_root() -> PathBuf {
    PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .ancestors()
        .nth(2)
        .unwrap()
        .to_owned()
}

/// The shared source directories under `extensions/lib` that the package's
/// `tsconfig.json` names: every string in it that resolves below that directory.
fn library_sources(root: &Path, package: &Path) -> Vec<PathBuf> {
    let libraries = root.join("extensions/lib");
    let tsconfig = fs::read_to_string(package.join("tsconfig.json")).unwrap();
    tsconfig
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|text| text.starts_with('.'))
        .map(|text| normalize(&package.join(text)))
        .filter(|path| path.starts_with(&libraries))
        .collect()
}

/// `path` with its `.` and `..` components resolved lexically.
fn normalize(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normal.pop();
            }
            other => normal.push(other),
        }
    }
    normal
}

/// Recompiles `tsconfig` into `dist` unless `stamp` already records `current`.
fn compile_when_stale(tools: &Path, tsconfig: &Path, dist: &Path, stamp: &Path, current: &str) {
    if dist.exists() && fs::read_to_string(stamp).ok().as_deref() == Some(current) {
        return;
    }
    // A failed compile leaves no stamp, so the next build retries.
    let _ = fs::remove_file(stamp);
    compile(tools, tsconfig, dist);
    fs::write(stamp, current).unwrap();
}

/// Checks that the lockfile-pinned toolchain is installed and not older than
/// `package-lock.json`, without mutating the source checkout.
fn verify_tools(tools: &Path) {
    let lockfile = tools.join("package-lock.json");
    let installed = tools.join("node_modules/.package-lock.json");
    let modified = |path: &Path| {
        fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .ok()
    };
    let current = modified(&installed)
        .is_some_and(|time| modified(&lockfile).is_none_or(|lock| time >= lock));
    if !current {
        panic!(
            "extension toolchain in scripts/extensions is missing or stale; \
             run: npm --prefix scripts/extensions ci"
        );
    }
}

fn compile(tools: &Path, tsconfig: &Path, dist: &Path) {
    if dist.exists() {
        fs::remove_dir_all(dist).unwrap();
    }
    run(
        Command::new("node")
            .arg(tools.join("node_modules/typescript/bin/tsc"))
            .arg("-p")
            .arg(tsconfig)
            .arg("--outDir")
            .arg(dist),
        &format!("tsc for {}", tsconfig.display()),
    );
}

/// Appends the path, size, and modification time of `path` (recursively for a
/// directory) to `into`.
fn fingerprint(path: &Path, into: &mut String) {
    let Ok(metadata) = fs::metadata(path) else {
        return;
    };
    if metadata.is_dir() {
        for entry in sorted_entries(path) {
            fingerprint(&entry, into);
        }
    } else {
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |duration| duration.as_nanos());
        writeln!(into, "{} {} {modified}", path.display(), metadata.len()).unwrap();
    }
}

fn run(command: &mut Command, description: &str) {
    let output = command.output().unwrap_or_else(|error| {
        panic!("cannot run {description}: {error}; building Knot requires Node.js and npm")
    });
    if !output.status.success() {
        panic!(
            "{description} failed:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

fn collect_modules(root: &Path, directory: &Path, modules: &mut Vec<(String, PathBuf)>) {
    for path in sorted_entries(directory) {
        if path.is_dir() {
            collect_modules(root, &path, modules);
        } else if path.extension().is_some_and(|extension| extension == "js") {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .components()
                .map(|part| part.as_os_str().to_str().unwrap())
                .collect::<Vec<_>>()
                .join("/");
            modules.push((relative, path));
        }
    }
}

/// Every file below `directory`, with its path relative to `root`; nothing
/// when the package has no such folder.
fn collect_assets(root: &Path, directory: &Path, assets: &mut Vec<(String, PathBuf)>) {
    if !directory.is_dir() {
        return;
    }
    for path in sorted_entries(directory) {
        if path.is_dir() {
            collect_assets(root, &path, assets);
        } else {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .components()
                .map(|part| part.as_os_str().to_str().unwrap())
                .collect::<Vec<_>>()
                .join("/");
            assets.push((relative, path));
        }
    }
}

fn sorted_entries(directory: &Path) -> Vec<PathBuf> {
    let mut entries = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    entries.sort();
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_are_collected_with_slash_paths_and_a_missing_folder_has_none() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("assets");
        fs::create_dir_all(root.join("img")).unwrap();
        fs::write(root.join("app.js"), "1").unwrap();
        fs::write(root.join("img/a.png"), "2").unwrap();

        let mut found = Vec::new();
        collect_assets(&root, &root, &mut found);
        let names = found
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names, ["app.js", "img/a.png"]);

        let mut none = Vec::new();
        collect_assets(&root.join("nope"), &root.join("nope"), &mut none);
        assert!(none.is_empty());
    }

    #[test]
    fn verify_tools_accepts_current_install() {
        let temp = tempfile::tempdir().unwrap();
        let tools = temp.path();
        fs::create_dir_all(tools.join("node_modules")).unwrap();
        let older = std::time::UNIX_EPOCH + std::time::Duration::from_secs(100);
        let newer = std::time::UNIX_EPOCH + std::time::Duration::from_secs(200);

        fs::File::create(tools.join("package-lock.json"))
            .unwrap()
            .set_modified(older)
            .unwrap();
        fs::File::create(tools.join("node_modules/.package-lock.json"))
            .unwrap()
            .set_modified(newer)
            .unwrap();
        verify_tools(tools);

        // Equal timestamps also pass.
        fs::File::options()
            .write(true)
            .open(tools.join("node_modules/.package-lock.json"))
            .unwrap()
            .set_modified(older)
            .unwrap();
        verify_tools(tools);
    }

    #[test]
    #[should_panic(expected = "npm --prefix scripts/extensions ci")]
    fn verify_tools_rejects_missing_install() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("package-lock.json"), "{}").unwrap();
        verify_tools(temp.path());
    }

    #[test]
    #[should_panic(expected = "npm --prefix scripts/extensions ci")]
    fn verify_tools_rejects_stale_install() {
        let temp = tempfile::tempdir().unwrap();
        let tools = temp.path();
        fs::create_dir_all(tools.join("node_modules")).unwrap();
        let older = std::time::UNIX_EPOCH + std::time::Duration::from_secs(100);
        let newer = std::time::UNIX_EPOCH + std::time::Duration::from_secs(200);

        fs::File::create(tools.join("package-lock.json"))
            .unwrap()
            .set_modified(newer)
            .unwrap();
        fs::File::create(tools.join("node_modules/.package-lock.json"))
            .unwrap()
            .set_modified(older)
            .unwrap();
        verify_tools(tools);
    }
}
