//! The build-script helpers that compile TypeScript with the lockfile-pinned
//! compiler in `scripts/extensions`. A group crate's `build.rs` names its
//! bundled packages; they are compiled together in one `tsc -b` pass through
//! generated wrapper configs in `OUT_DIR`, skipped when the crate's combined
//! input fingerprint is unchanged, and emitted as a generated `PACKAGES` table
//! for the crate to include. The host crate compiles its own modules with
//! [`compile_host_modules`].

use std::ffi::OsString;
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

    let shared = [
        tools.join("package-lock.json"),
        tools.join("tsconfig.base.json"),
        root.join("crates/knot-host/src/js/knot.d.ts"),
        root.join("crates/knot-host/src/js/knot"),
    ];
    for input in &shared {
        println!("cargo::rerun-if-changed={}", input.display());
    }

    if packages.iter().any(|name| {
        root.join("extensions/@knot")
            .join(name)
            .join("tsconfig.json")
            .is_file()
    }) {
        verify_tools(&tools);
    }
    compile_packages_at(&root, &out, &tools, &shared, packages);
}

struct PackageBuild<'a> {
    name: &'a str,
    package: PathBuf,
    dist: PathBuf,
    has_tsconfig: bool,
    data: Vec<(String, PathBuf)>,
}

fn compile_packages_at(
    root: &Path,
    out: &Path,
    tools: &Path,
    shared: &[PathBuf],
    packages: &[&str],
) {
    let bundled = root.join("extensions/@knot");
    let extensions_out = out.join("extensions");
    let stamp = out.join("extensions.fingerprint");

    let mut combined = String::new();
    for input in shared {
        fingerprint(input, &mut combined);
    }

    let mut package_dirs = Vec::with_capacity(packages.len());
    for name in packages {
        let package = bundled.join(name);
        println!("cargo::rerun-if-changed={}", package.display());
        writeln!(combined, "package {name}").unwrap();
        fingerprint(&package.join("knot.jsonc"), &mut combined);
        let mut data = Vec::new();
        collect_data(&package, &package, &mut data);
        for (_, path) in &data {
            fingerprint(path, &mut combined);
        }
        let has_tsconfig = package.join("tsconfig.json").is_file();
        if has_tsconfig {
            fingerprint(&package.join("src"), &mut combined);
            fingerprint(&package.join("tsconfig.json"), &mut combined);
            for library in library_sources(root, &package) {
                println!("cargo::rerun-if-changed={}", library.display());
                fingerprint(&library, &mut combined);
            }
        }
        package_dirs.push(PackageBuild {
            name,
            package,
            dist: extensions_out.join(name).join("dist"),
            has_tsconfig,
            data,
        });
    }

    let up_to_date = !packages.is_empty()
        && fs::read_to_string(&stamp).ok().as_deref() == Some(&combined)
        && package_dirs
            .iter()
            .all(|pkg| !pkg.has_tsconfig || pkg.dist.exists());

    if !packages.is_empty() && !up_to_date {
        // A failed compile leaves no stamp, so the next build retries.
        let _ = fs::remove_file(&stamp);
        if extensions_out.exists() {
            fs::remove_dir_all(&extensions_out).unwrap();
        }
        let ts_packages = package_dirs
            .iter()
            .filter(|pkg| pkg.has_tsconfig)
            .collect::<Vec<_>>();
        if !ts_packages.is_empty() {
            let mut references = String::new();
            for (index, pkg) in ts_packages.iter().enumerate() {
                let pkg_out = extensions_out.join(pkg.name);
                fs::create_dir_all(&pkg_out).unwrap();
                let wrapper = format!(
                    "{{\n  \"extends\": {},\n  \"compilerOptions\": {{\n    \"outDir\": {}\n  }}\n}}\n",
                    json_string(pkg.package.join("tsconfig.json").to_str().unwrap()),
                    json_string(pkg.dist.to_str().unwrap()),
                );
                fs::write(pkg_out.join("tsconfig.json"), wrapper).unwrap();
                if index > 0 {
                    references.push_str(",\n");
                }
                write!(
                    references,
                    "    {{ \"path\": {} }}",
                    json_string(&format!("./{}", pkg.name))
                )
                .unwrap();
            }
            let solution_path = extensions_out.join("tsconfig.json");
            let solution =
                format!("{{\n  \"files\": [],\n  \"references\": [\n{references}\n  ]\n}}\n");
            fs::write(&solution_path, solution).unwrap();
            run(
                tsc_command(tools).arg("-b").arg(&solution_path),
                &format!("tsc -b for {}", solution_path.display()),
            );
        }
        fs::write(&stamp, &combined).unwrap();
    }

    let mut table = String::from("pub const PACKAGES: &[knot_bundled::BundledSource] = &[\n");
    for pkg in package_dirs {
        let mut modules = Vec::new();
        if pkg.has_tsconfig && pkg.dist.is_dir() {
            collect_modules(&pkg.dist, &pkg.dist, &mut modules);
        }
        writeln!(
            table,
            "    knot_bundled::BundledSource {{\n        manifest: include_str!({:?}),\n        sources: &[",
            pkg.package.join("knot.jsonc").to_str().unwrap()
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
        table.push_str("        ],\n        data: &[\n");
        for (relative, path) in pkg.data {
            writeln!(
                table,
                "            ({relative:?}, include_str!({:?})),",
                path.to_str().unwrap()
            )
            .unwrap();
        }
        table.push_str("        ],\n        assets: &[\n");
        let mut assets = Vec::new();
        collect_assets(
            &pkg.package.join("assets"),
            &pkg.package.join("assets"),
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
/// `crates/knot-host/src/js/tsconfig.json`, and what they import) into
/// `OUT_DIR/host-js`, and joins `bootstrap.js` with the modules it imports into
/// `OUT_DIR/bootstrap.js`: every isolate loads them, and compiling them apart
/// costs each one time and heap. The project is checked against the same pinned
/// compiler, and
/// is recompiled only when something in its directory or the lockfile changed.
/// Call it from the build script of a crate two levels below the workspace root.
pub fn compile_host_modules() {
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

    fs::write(
        out.join("bootstrap.js"),
        join_modules(&dist, "bootstrap.js"),
    )
    .unwrap();
}

/// The compiled module `entry` of `dist` and the modules it reaches by relative
/// imports as one module with the exports of `entry`. They run in the order
/// separate modules would, but share one scope, so two modules declaring the
/// same top-level name make a syntax error. `tsc` puts each import and
/// re-export on one line; other forms than those the host uses panic.
fn join_modules(dist: &Path, entry: &str) -> String {
    let mut joined = Joined::default();
    joined.add(dist, Path::new(entry), true);
    joined.imports + &joined.body
}

#[derive(Default)]
struct Joined {
    seen: Vec<PathBuf>,
    /// Imports from outside `dist`.
    imports: String,
    body: String,
}

impl Joined {
    fn add(&mut self, dist: &Path, module: &Path, entry: bool) {
        if self.seen.iter().any(|seen| seen == module) {
            return;
        }
        self.seen.push(module.to_owned());
        let path = dist.join(module);
        let source = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        let mut body = String::new();
        for line in source.lines() {
            let import = line.starts_with("import ");
            let list = line.starts_with("export {");
            if !import && !list {
                let declaration = line.strip_prefix("export ").filter(|_| !entry);
                assert!(
                    !line.starts_with("export *") && !line.starts_with("export default"),
                    "cannot join {}: {line}",
                    path.display()
                );
                body.push_str(declaration.unwrap_or(line));
                body.push('\n');
                continue;
            }
            let (names, from) = line
                .strip_suffix("\";")
                .and_then(|statement| statement.rsplit_once('"'))
                .unwrap_or_else(|| panic!("cannot join {}: {line}", path.display()));
            if !from.starts_with("./") {
                assert!(import, "cannot join {}: {line}", path.display());
                self.imports.push_str(line);
                self.imports.push('\n');
                continue;
            }
            assert!(
                !names.contains(" as ") && (import || entry),
                "cannot join {}: {line}",
                path.display()
            );
            self.add(dist, &normalize(&module.with_file_name(from)), false);
            if list {
                body.push_str(names.trim_end().strip_suffix(" from").unwrap());
                body.push_str(";\n");
            }
        }
        self.body.push_str(&body);
    }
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

/// Resolves the lockfile-pinned native TypeScript 7 binary, falling back to
/// the Node wrapper on unmapped platforms or when the native binary is absent.
fn resolve_tsc(tools: &Path) -> (PathBuf, Vec<OsString>) {
    let os = match std::env::consts::OS {
        "macos" => Some("darwin"),
        "linux" => Some("linux"),
        "windows" => Some("win32"),
        _ => None,
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => Some("arm64"),
        "x86_64" => Some("x64"),
        _ => None,
    };
    if let (Some(os), Some(arch)) = (os, arch) {
        let bin = if os == "win32" { "tsc.exe" } else { "tsc" };
        let native = tools.join(format!(
            "node_modules/@typescript/typescript-{os}-{arch}/lib/{bin}"
        ));
        if native.is_file() {
            return (native, Vec::new());
        }
    }
    (
        PathBuf::from("node"),
        vec![
            tools
                .join("node_modules/typescript/bin/tsc")
                .into_os_string(),
        ],
    )
}

fn tsc_command(tools: &Path) -> Command {
    let (program, args) = resolve_tsc(tools);
    let mut command = Command::new(program);
    command.args(args);
    command
}

fn compile(tools: &Path, tsconfig: &Path, dist: &Path) {
    if dist.exists() {
        fs::remove_dir_all(dist).unwrap();
    }
    run(
        tsc_command(tools)
            .arg("-p")
            .arg(tsconfig)
            .arg("--outDir")
            .arg(dist),
        &format!("tsc for {}", tsconfig.display()),
    );
}

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32).unwrap(),
            c => out.push(c),
        }
    }
    out.push('"');
    out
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

/// Every `.scm` and `.jsonc` data file inside `root` outside `knot.jsonc`,
/// `tsconfig.json`, `assets/`, `src/`, `dist/`, and `test/`.
fn collect_data(root: &Path, directory: &Path, data: &mut Vec<(String, PathBuf)>) {
    if !directory.is_dir() {
        return;
    }
    for path in sorted_entries(directory) {
        let file_name = path.file_name().and_then(|name| name.to_str());
        if directory == root
            && matches!(
                file_name,
                Some("knot.jsonc" | "tsconfig.json" | "assets" | "src" | "dist" | "test")
            )
        {
            continue;
        }
        if path.is_dir() {
            collect_data(root, &path, data);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "scm" || extension == "jsonc")
        {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .components()
                .map(|part| part.as_os_str().to_str().unwrap())
                .collect::<Vec<_>>()
                .join("/");
            data.push((relative, path));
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

    #[test]
    fn joined_modules_run_in_import_order_and_keep_only_the_entry_exports() {
        let temp = tempfile::tempdir().unwrap();
        let dist = temp.path();
        fs::create_dir_all(dist.join("parts")).unwrap();
        for (name, source) in [
            (
                "main.js",
                "import \"./parts/setup.js\";\nexport { b, } from \"./parts/b.js\";\n",
            ),
            ("parts/setup.js", "setup();\n"),
            (
                "parts/a.js",
                "import { b } from \"./b.js\";\nexport const a = () => b;\n",
            ),
            (
                "parts/b.js",
                "import { s } from \"outside\";\nimport { a } from \"./a.js\";\nexport function b() { return a(s); }\n",
            ),
        ] {
            fs::write(dist.join(name), source).unwrap();
        }
        assert_eq!(
            join_modules(dist, "main.js"),
            "import { s } from \"outside\";\nsetup();\nconst a = () => b;\nfunction b() { return a(s); }\nexport { b, };\n"
        );
    }

    #[test]
    #[should_panic(expected = "cannot join")]
    fn joining_rejects_a_renamed_import() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(
            temp.path().join("main.js"),
            "import { a as b } from \"./a.js\";\n",
        )
        .unwrap();
        join_modules(temp.path(), "main.js");
    }

    fn write_test_package(root: &Path, name: &str, files: &[(&str, &str)]) {
        let pkg = root.join("extensions/@knot").join(name);
        fs::create_dir_all(pkg.join("src")).unwrap();
        fs::write(pkg.join("knot.jsonc"), "{}").unwrap();
        fs::write(
            pkg.join("tsconfig.json"),
            "{\n  \"compilerOptions\": { \"target\": \"ESNext\", \"module\": \"ESNext\", \"strict\": true, \"rootDir\": \"src\", \"outDir\": \"dist\", \"types\": [] },\n  \"include\": [\"src\"]\n}\n",
        )
        .unwrap();
        for (relative, contents) in files {
            let path = pkg.join("src").join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, contents).unwrap();
        }
    }

    #[test]
    fn compile_packages_writes_wrappers_skips_clean_runs_and_prunes_deleted_sources() {
        let workspace = workspace_root();
        let tools = workspace.join("scripts/extensions");
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("repo");
        let out = temp.path().join("out");
        fs::create_dir_all(&out).unwrap();

        write_test_package(
            &root,
            "alpha",
            &[
                ("main.ts", "export const value = 1;\n"),
                ("extra.ts", "export const extra = 2;\n"),
            ],
        );
        write_test_package(&root, "beta", &[("main.ts", "export const beta = true;\n")]);

        // Initial build writes wrapper configs, solution config, and outputs.
        compile_packages_at(&root, &out, &tools, &[], &["alpha", "beta"]);
        let alpha_out = out.join("extensions/alpha");
        let beta_out = out.join("extensions/beta");
        assert!(out.join("extensions/tsconfig.json").is_file());
        assert!(alpha_out.join("tsconfig.json").is_file());
        assert!(alpha_out.join("dist/main.js").is_file());
        assert!(alpha_out.join("dist/extra.js").is_file());
        assert!(beta_out.join("dist/main.js").is_file());

        // Unchanged inputs skip tsc -b completely.
        let alpha_js_mtime = fs::metadata(alpha_out.join("dist/main.js"))
            .unwrap()
            .modified()
            .unwrap();
        compile_packages_at(&root, &out, &tools, &[], &["alpha", "beta"]);
        assert_eq!(
            fs::metadata(alpha_out.join("dist/main.js"))
                .unwrap()
                .modified()
                .unwrap(),
            alpha_js_mtime
        );

        // Editing and deleting sources rebuilds cleanly without stale outputs.
        fs::write(
            root.join("extensions/@knot/alpha/src/main.ts"),
            "export const value = 42;\n",
        )
        .unwrap();
        fs::remove_file(root.join("extensions/@knot/alpha/src/extra.ts")).unwrap();
        compile_packages_at(&root, &out, &tools, &[], &["alpha", "beta"]);
        assert!(
            fs::read_to_string(alpha_out.join("dist/main.js"))
                .unwrap()
                .contains("42")
        );
        assert!(!alpha_out.join("dist/extra.js").exists());
    }

    #[test]
    fn code_free_packages_embed_data_files_and_skip_tsc() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("repo");
        let out = temp.path().join("out");
        fs::create_dir_all(&out).unwrap();

        let rust_pkg = root.join("extensions/@knot/language-rust");
        fs::create_dir_all(rust_pkg.join("queries")).unwrap();
        fs::create_dir_all(rust_pkg.join("themes")).unwrap();
        fs::create_dir_all(rust_pkg.join("test")).unwrap();
        fs::create_dir_all(rust_pkg.join("assets")).unwrap();
        fs::create_dir_all(rust_pkg.join("src")).unwrap();
        fs::create_dir_all(rust_pkg.join("dist")).unwrap();
        fs::write(rust_pkg.join("knot.jsonc"), "{}").unwrap();
        fs::write(
            rust_pkg.join("queries/highlights.scm"),
            "(identifier) @variable\n",
        )
        .unwrap();
        fs::write(rust_pkg.join("themes/dark.jsonc"), "{\"name\":\"Dark\"}\n").unwrap();
        fs::write(rust_pkg.join("README.md"), "ignored").unwrap();
        fs::write(rust_pkg.join("test/fixture.jsonc"), "{}").unwrap();
        fs::write(rust_pkg.join("assets/asset.jsonc"), "{}").unwrap();
        fs::write(rust_pkg.join("src/ignored.scm"), "").unwrap();
        fs::write(rust_pkg.join("dist/dist.jsonc"), "{}").unwrap();

        // Tools directory does not exist, proving tsc is never invoked.
        let missing_tools = temp.path().join("no-tools");
        compile_packages_at(&root, &out, &missing_tools, &[], &["language-rust"]);

        assert!(!out.join("extensions/tsconfig.json").exists());
        let generated = fs::read_to_string(out.join("bundled_packages.rs")).unwrap();
        assert!(generated.contains("sources: &[\n        ],"), "{generated}");
        assert!(
            generated.contains("\"queries/highlights.scm\""),
            "{generated}"
        );
        assert!(generated.contains("\"themes/dark.jsonc\""), "{generated}");
        assert!(
            generated.contains("(\"asset.jsonc\", include_bytes!("),
            "{generated}"
        );
        assert!(
            !generated.contains("(\"assets/asset.jsonc\""),
            "{generated}"
        );
        assert!(!generated.contains("fixture.jsonc"), "{generated}");
        assert!(!generated.contains("dist.jsonc"), "{generated}");
        assert!(!generated.contains("ignored.scm"), "{generated}");
    }

    #[test]
    fn mixed_crates_compile_only_ts_packages_and_stay_up_to_date() {
        let workspace = workspace_root();
        let tools = workspace.join("scripts/extensions");
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("repo");
        let out = temp.path().join("out");
        fs::create_dir_all(&out).unwrap();

        let codefree = root.join("extensions/@knot/language-c");
        fs::create_dir_all(codefree.join("queries")).unwrap();
        fs::write(codefree.join("knot.jsonc"), "{}").unwrap();
        fs::write(
            codefree.join("queries/highlights.scm"),
            "(comment) @comment\n",
        )
        .unwrap();

        write_test_package(&root, "markdown", &[("main.ts", "export const ok = 1;\n")]);
        fs::create_dir_all(root.join("extensions/@knot/markdown/queries")).unwrap();
        fs::write(
            root.join("extensions/@knot/markdown/queries/highlights.scm"),
            "(heading) @markup.heading\n",
        )
        .unwrap();

        compile_packages_at(&root, &out, &tools, &[], &["language-c", "markdown"]);
        let md_js = out.join("extensions/markdown/dist/main.js");
        assert!(md_js.is_file());
        assert!(!out.join("extensions/language-c").exists());

        // Second run must skip tsc even though code-free packages have no dist/.
        let mtime = fs::metadata(&md_js).unwrap().modified().unwrap();
        compile_packages_at(&root, &out, &tools, &[], &["language-c", "markdown"]);
        assert_eq!(fs::metadata(&md_js).unwrap().modified().unwrap(), mtime);

        let generated = fs::read_to_string(out.join("bundled_packages.rs")).unwrap();
        assert!(generated.contains("\"dist/main.js\""), "{generated}");
        assert!(
            generated.contains("\"queries/highlights.scm\""),
            "{generated}"
        );
    }

    #[test]
    fn resolve_tsc_falls_back_to_node_when_native_binary_is_absent() {
        let temp = tempfile::tempdir().unwrap();
        let (program, args) = resolve_tsc(temp.path());
        assert_eq!(program, PathBuf::from("node"));
        assert_eq!(
            args,
            vec![
                temp.path()
                    .join("node_modules/typescript/bin/tsc")
                    .into_os_string()
            ]
        );
    }
}
