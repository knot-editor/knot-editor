#!/usr/bin/env node
// Deletes stale artifacts from Cargo's build directory, understanding the
// `build/<pkg>/<hash>/{out,fingerprint,run}/` layout. See --help.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const GB = 1e9;

const UNIT_DIR = /^[0-9a-f]{16}$/;
// Incremental objects are `<crate>.<cgu>.<session>.rcgu.o`. Objects of
// non-incremental builds have one more component and no session.
const SESSION_OBJECT = /^[^.]+\.[^.]+\.([^.]+)\.rcgu\.(?:o|dwo)$/;

// Another process may remove a file under us, and Windows locks running
// executables and open .pdb files: those entries are left for the next sweep.
const SKIPPED_ERRORS = new Set(["ENOENT", "EBUSY", "EPERM", "EACCES", "ENOTEMPTY"]);

function tolerate(operation, fallback) {
  try {
    return operation();
  } catch (error) {
    if (SKIPPED_ERRORS.has(error.code)) return fallback;
    throw error;
  }
}

const list = (dir) => tolerate(() => fs.readdirSync(dir, { withFileTypes: true }), []);
const subdirs = (dir) => list(dir).filter((entry) => entry.isDirectory());
const mtime = (file) => tolerate(() => fs.statSync(file).mtimeMs, 0);
const newest = (times) => times.reduce((a, b) => Math.max(a, b), 0);

/** Sizes of the files under a directory. Hard links share one inode record, so
 * bytes count once and are freed only when the last link goes. */
class Disk {
  total = 0;
  #inodes = new Map();

  scan(dir) {
    const files = [];
    for (const entry of list(dir)) {
      const file = path.join(dir, entry.name);
      if (entry.isDirectory()) {
        files.push(...this.scan(file));
        continue;
      }
      const added = this.add(file);
      if (added) files.push(added);
    }
    return files;
  }

  add(file) {
    const stat = tolerate(() => fs.lstatSync(file));
    if (!stat) return undefined;
    const key = stat.nlink > 1 ? `${stat.dev}:${stat.ino}` : file;
    let inode = this.#inodes.get(key);
    if (!inode) {
      inode = { bytes: stat.blocks === undefined ? stat.size : stat.blocks * 512, links: stat.nlink };
      this.#inodes.set(key, inode);
      this.total += inode.bytes;
    }
    return { path: file, mtimeMs: stat.mtimeMs, inode };
  }

  forget(files) {
    for (const { inode } of files) {
      inode.links -= 1;
      if (inode.links === 0) this.total -= inode.bytes;
    }
  }
}

/** The unit's fingerprint: its target name, its hash, and the fingerprint
 * hashes of its dependencies. */
function readFingerprint(dir) {
  const json = list(dir).find((entry) => entry.name.endsWith(".json"))?.name;
  if (!json) return { deps: [] };
  const target = json.slice(0, -".json".length);
  return tolerate(
    () => {
      const hex = fs.readFileSync(path.join(dir, target), "utf8");
      // The hashes are u64 values, which JSON.parse would round.
      const text = fs
        .readFileSync(path.join(dir, json), "utf8")
        .replace(/(?<=[:,[])\d+(?=[,\]}])/g, '"$&"');
      const deps = tolerateSyntax(() => JSON.parse(text).deps) ?? [];
      const hash = /^[0-9a-f]{16}$/.test(hex)
        ? Buffer.from(hex, "hex").readBigUInt64LE().toString()
        : undefined;
      return { target, hash, deps: deps.map((dep) => dep[3]) };
    },
    { target, deps: [] },
  );
}

// A build in another worktree may be halfway through writing the file.
function tolerateSyntax(operation) {
  try {
    return operation();
  } catch (error) {
    if (error instanceof SyntaxError) return undefined;
    throw error;
  }
}

function readUnits(buildDir, disk, workspacePackages) {
  const units = [];
  for (const { name: pkg } of subdirs(buildDir)) {
    for (const { name } of subdirs(path.join(buildDir, pkg))) {
      if (!UNIT_DIR.test(name)) continue;
      const dir = path.join(buildDir, pkg, name);
      const fingerprintDir = path.join(dir, "fingerprint");
      const files = disk.scan(dir);
      const fingerprintFiles = files.filter((file) => path.dirname(file.path) === fingerprintDir);
      const touched = newest([mtime(dir), mtime(path.join(dir, "out")), ...files.map((f) => f.mtimeMs)]);
      // Sweeping objects out of `out/` touches that directory, so a unit's age
      // comes from its fingerprint, which only Cargo writes.
      const built = newest(fingerprintFiles.map((file) => file.mtimeMs)) || touched;
      const { target, hash, deps } = readFingerprint(fingerprintDir);
      units.push({
        dir,
        files,
        touched,
        used: built,
        group: target && `${pkg}/${target}`,
        hash,
        deps,
        pkg,
        workspace: workspacePackages.has(pkg),
      });
    }
  }
  return units;
}

function readIncremental(incrementalDir, disk) {
  return subdirs(incrementalDir).map(({ name }) => {
    const dir = path.join(incrementalDir, name);
    const files = disk.scan(dir);
    const touched = newest([mtime(dir), ...subdirs(dir).map((entry) => mtime(path.join(dir, entry.name)))]);
    return { dir, files, touched, used: touched, group: name.replace(/-[^-]*$/, ""), workspace: true };
  });
}

/** Calls `visit(unit, root)` once for every unit reachable from `roots`. */
function walkDependencies(units, roots, visit) {
  const byHash = new Map();
  for (const unit of units) if (unit.hash) byHash.set(unit.hash, unit);
  const seen = new Set();
  for (const root of roots) {
    const pending = [root];
    while (pending.length > 0) {
      const unit = pending.pop();
      if (!unit || seen.has(unit)) continue;
      seen.add(unit);
      visit(unit, root);
      for (const dep of unit.deps) pending.push(byHash.get(dep));
    }
  }
}

function newestPerGroup(entries) {
  const groups = new Map();
  for (const entry of entries) {
    if (!entry.group) continue;
    const current = groups.get(entry.group);
    if (!current || entry.used > current.used) groups.set(entry.group, entry);
  }
  return new Set(groups.values());
}

/** Object files of every compilation session but the newest. Sessions hard-link
 * the objects they reuse, so a fully reused session ties with its predecessor;
 * both stay, sharing the same storage. */
function supersededObjects(unit, graceStart) {
  const sessions = new Map();
  for (const file of unit.files) {
    if (path.dirname(file.path) !== path.join(unit.dir, "out")) continue;
    const session = SESSION_OBJECT.exec(path.basename(file.path))?.[1];
    if (!session) continue;
    if (!sessions.has(session)) sessions.set(session, []);
    sessions.get(session).push(file);
  }
  const dated = [...sessions.values()].map((files) => ({
    files,
    time: newest(files.map((file) => file.mtimeMs)),
  }));
  const latest = newest(dated.map((session) => session.time));
  return dated
    .filter((session) => session.time < latest && session.time < graceStart)
    .flatMap((session) => session.files);
}

/**
 * Sweeps `<dir>/<profile>` and returns the removed paths and the sizes in bytes
 * before and after.
 */
export function sweep({
  dir,
  profile = "debug",
  workspacePackages = [],
  dryRun = false,
  maxGb = 20,
  workspaceHours = 24,
  depDays = 7,
  graceMinutes = 5,
  now = Date.now(),
}) {
  const profileDir = path.join(dir, profile);
  const buildDir = path.join(profileDir, "build");
  const removed = [];
  if (!fs.existsSync(profileDir)) return { removed, before: 0, after: 0 };

  const graceStart = now - graceMinutes * MINUTE;
  const disk = new Disk();
  const units = readUnits(buildDir, disk, new Set(workspacePackages));
  const incremental = readIncremental(path.join(profileDir, "incremental"), disk);
  const gnOut = path.join(buildDir, "gn_out");
  const gnOutFiles = disk.scan(gnOut);
  // Count everything else, which is never swept, towards the size.
  for (const entry of list(profileDir)) {
    const file = path.join(profileDir, entry.name);
    if (!entry.isDirectory()) disk.add(file);
    else if (entry.name !== "build" && entry.name !== "incremental") disk.scan(file);
  }
  const before = disk.total;

  const remove = (target, files) => {
    const gone =
      dryRun ||
      tolerate(() => {
        // Without its fingerprint Cargo rebuilds a unit, so an interrupted
        // removal never leaves one that looks fresh.
        fs.rmSync(path.join(target, "fingerprint"), { recursive: true, force: true });
        fs.rmSync(target, { recursive: true, force: true });
        return true;
      }, false);
    if (!gone) return false;
    disk.forget(files);
    removed.push(target);
    return true;
  };

  for (const unit of units) {
    const superseded = new Set(supersededObjects(unit, graceStart));
    for (const file of superseded) {
      if (!dryRun && !tolerate(() => (fs.unlinkSync(file.path), true), false)) {
        superseded.delete(file);
        continue;
      }
      disk.forget([file]);
      removed.push(file.path);
    }
    unit.files = unit.files.filter((file) => !superseded.has(file));
  }

  // Cargo does not record when it reuses a unit, so a unit counts as used when
  // something that depends on it was last built.
  walkDependencies(
    units,
    units.toSorted((a, b) => b.used - a.used),
    (unit, root) => {
      unit.used = Math.max(unit.used, root.used);
    },
  );

  const cutoff = (entry) => now - (entry.workspace ? workspaceHours * HOUR : depDays * DAY);
  const kept = new Set(newestPerGroup(incremental));
  const keptUnits = newestPerGroup(units);
  walkDependencies(units, keptUnits, (unit) => kept.add(unit));

  let entries = [...units, ...incremental].filter((entry) => {
    if (entry.touched >= graceStart) return true;
    const stale = entry.files.length === 0 || (!kept.has(entry) && entry.used < cutoff(entry));
    return !(stale && remove(entry.dir, entry.files));
  });

  entries.sort((a, b) => b.workspace - a.workspace || a.used - b.used);
  entries = entries.filter((entry) => {
    if (disk.total <= maxGb * GB || entry.touched >= graceStart) return true;
    return !remove(entry.dir, entry.files);
  });

  // v8's build script writes its static library to gn_out, outside its unit, and
  // Cargo does not notice when that is missing.
  const v8Remains = entries.some((entry) => entry.pkg === "v8");
  if (!v8Remains && gnOutFiles.length > 0 && newest(gnOutFiles.map((f) => f.mtimeMs)) < graceStart) {
    remove(gnOut, gnOutFiles);
  }

  return { removed, before, after: disk.total };
}

const HELP = `Usage: scripts/sweep-target.mjs [options]

Deletes stale artifacts from the debug builds in Cargo's build directory.

  --release                Sweep the release builds instead
  --dir <path>             Build directory (default: from cargo metadata)
  --workspace-pkg <name>   Workspace package, repeatable (default: from cargo metadata)
  --max-gb <n>             Evict the least recently used artifacts above this size (default 20)
  --workspace-hours <n>    Age limit of workspace packages (default 24)
  --dep-days <n>           Age limit of third-party packages (default 7)
  --grace-minutes <n>      Never touch anything this recent (default 5)
  --dry-run                Report without deleting
  --verbose                List every removed path
  --help                   Show this help`;

function main() {
  const { values } = parseArgs({
    options: {
      release: { type: "boolean", default: false },
      dir: { type: "string" },
      "workspace-pkg": { type: "string", multiple: true },
      "max-gb": { type: "string", default: "20" },
      "workspace-hours": { type: "string", default: "24" },
      "dep-days": { type: "string", default: "7" },
      "grace-minutes": { type: "string", default: "5" },
      "dry-run": { type: "boolean", default: false },
      verbose: { type: "boolean", default: false },
      help: { type: "boolean", default: false },
    },
  });
  if (values.help) {
    console.log(HELP);
    return;
  }
  const number = (flag) => {
    const value = Number(values[flag]);
    if (values[flag].trim() === "" || !(value >= 0)) {
      throw new Error(`--${flag} needs a non-negative number, got "${values[flag]}"`);
    }
    return value;
  };
  let dir = values.dir;
  let workspacePackages = values["workspace-pkg"];
  if (!dir || !workspacePackages) {
    const metadata = JSON.parse(
      execFileSync("cargo", ["metadata", "--no-deps", "--format-version", "1"], {
        encoding: "utf8",
        maxBuffer: 64 * 1024 * 1024,
      }),
    );
    dir ??= metadata.build_directory ?? metadata.target_directory;
    workspacePackages ??= metadata.packages.map((pkg) => pkg.name);
  }

  const dryRun = values["dry-run"];
  const profile = values.release ? "release" : "debug";
  const { removed, before, after } = sweep({
    dir,
    profile,
    workspacePackages,
    dryRun,
    maxGb: number("max-gb"),
    workspaceHours: number("workspace-hours"),
    depDays: number("dep-days"),
    graceMinutes: number("grace-minutes"),
  });
  if (values.verbose) for (const file of removed) console.log(path.relative(dir, file));
  if (removed.length > 0) {
    const gb = (bytes) => `${(bytes / GB).toFixed(1)} GB`;
    console.log(`${dryRun ? "Would sweep" : "Swept"} ${gb(before - after)} from ${path.join(dir, profile)}, leaving ${gb(after)}`);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(fs.realpathSync(process.argv[1])).href) main();
