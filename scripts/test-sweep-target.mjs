// Checks which artifacts sweep-target.mjs deletes from a Cargo build directory.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { sweep } from "./sweep-target.mjs";

const NOW = Date.now();
const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const MB = 1_000_000;

function fixture(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "sweep-target-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const debug = path.join(dir, "debug");
  fs.mkdirSync(debug);

  const age = (file, ageMs) => {
    const time = new Date(NOW - ageMs);
    fs.utimesSync(file, time, time);
  };
  const ageTree = (root, ageMs) => {
    for (const name of fs.readdirSync(root, { recursive: true })) age(path.join(root, name), ageMs);
    age(root, ageMs);
  };
  const write = (file, content = "x") => {
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, content);
  };

  let count = 0;
  return {
    dir,
    debug,
    age,
    ageTree,
    write,
    /** Creates a unit, whose `hash` is also its fingerprint hash, and returns its path. */
    unit(pkg, target, ageMs, { deps = [], bytes = 1 } = {}) {
      count += 1;
      const hash = count.toString(16).padStart(16, "f");
      const unit = path.join(debug, "build", pkg, hash);
      const dependencies = deps.map((dep) => {
        const value = Buffer.from(path.basename(dep), "hex").readBigUInt64LE();
        return `[1,"dep",false,${value}]`;
      });
      write(path.join(unit, "fingerprint", target), hash);
      write(path.join(unit, "fingerprint", `${target}.json`), `{"rustc":1,"deps":[${dependencies}]}`);
      write(path.join(unit, "out", `lib${pkg}.rlib`), Buffer.alloc(bytes, 1));
      ageTree(unit, ageMs);
      return unit;
    },
    incremental(name, ageMs) {
      const cache = path.join(debug, "incremental", name);
      write(path.join(cache, "s-session", "dep-graph.bin"));
      ageTree(cache, ageMs);
      return cache;
    },
    sweep: (options) => sweep({ dir, workspacePackages: ["app", "core"], now: NOW, ...options }),
  };
}

function assertSwept(result, gone, kept) {
  assert.deepEqual(result.removed.toSorted(), gone.toSorted());
  for (const file of gone) assert.ok(!fs.existsSync(file), `${file} should be gone`);
  for (const file of kept) assert.ok(fs.existsSync(file), `${file} should remain`);
}

test("a missing debug directory is not an error", () => {
  const dir = path.join(os.tmpdir(), "sweep-target-does-not-exist");
  assert.deepEqual(sweep({ dir }), { removed: [], before: 0, after: 0 });
});

test("only the newest session of object files stays, with the objects it reused", (t) => {
  const f = fixture(t);
  const out = path.join(f.unit("core", "lib-core", HOUR), "out");
  const object = (name, ageMs) => {
    const file = path.join(out, name);
    f.write(file);
    f.age(file, ageMs);
    return file;
  };
  const gone = [
    object("core-aa.cgu1.old.rcgu.o", 5 * HOUR),
    object("core-aa.cgu2.old.rcgu.o", 4 * HOUR),
    object("core-aa.cgu1.older.rcgu.dwo", 6 * HOUR),
  ];
  const kept = [
    object("core-aa.cgu1.new.rcgu.o", 5 * HOUR),
    object("core-aa.cgu2.new.rcgu.o", 2 * HOUR),
  ];
  assertSwept(f.sweep(), gone, kept);
});

test("sessions that are alone, tied, recent, or not incremental stay", (t) => {
  const f = fixture(t);
  const objects = (names) => {
    const out = path.join(f.unit("core", `lib-${names[0][0]}`, HOUR), "out");
    return names.map(([name, ageMs]) => {
      const file = path.join(out, name);
      f.write(file);
      f.age(file, ageMs);
      return file;
    });
  };
  const kept = [
    ...objects([["single.cgu1.only.rcgu.o", 3 * HOUR], ["single.cgu2.only.rcgu.o", 2 * HOUR]]),
    ...objects([["tied.cgu1.first.rcgu.o", 2 * HOUR], ["tied.cgu1.reused.rcgu.o", 2 * HOUR]]),
    ...objects([["recent.cgu1.old.rcgu.o", 60_000], ["recent.cgu1.new.rcgu.o", 0]]),
    ...objects([["dep.dep.1f-cgu.0.rcgu.o", 3 * HOUR], ["dep.dep.1f-cgu.1.rcgu.o", 2 * HOUR]]),
  ];
  assertSwept(f.sweep(), [], kept);
});

test("old units go, recent ones and the newest of each target stay", (t) => {
  const f = fixture(t);
  const gone = [
    f.unit("core", "lib-core", 30 * HOUR),
    f.unit("serde", "lib-serde", 9 * DAY),
  ];
  const kept = [
    f.unit("core", "lib-core", 2 * HOUR),
    f.unit("core", "lib-core", 20 * HOUR),
    f.unit("core", "test-lib-core", 30 * DAY),
    f.unit("serde", "lib-serde", 8 * DAY),
    f.unit("gpui", "lib-gpui", 1 * DAY),
    f.unit("gpui", "lib-gpui", 6 * DAY),
  ];
  assertSwept(f.sweep(), gone, kept);
});

test("dependencies of a kept unit stay", (t) => {
  const f = fixture(t);
  const buildScript = f.unit("serde", "run-build-script", 30 * DAY);
  const serde = f.unit("serde", "lib-serde", 30 * DAY, { deps: [buildScript] });
  const core = f.unit("core", "lib-core", 3 * DAY, { deps: [serde] });
  const app = f.unit("app", "lib-app", HOUR, { deps: [core] });
  const idle = f.unit("rare", "lib-rare", 30 * DAY);
  const idleUser = f.unit("idle", "lib-idle", 20 * DAY, { deps: [idle] });
  const newer = [
    f.unit("serde", "run-build-script", DAY),
    f.unit("serde", "lib-serde", DAY),
    f.unit("core", "lib-core", HOUR),
    f.unit("rare", "lib-rare", DAY),
  ];
  assertSwept(f.sweep(), [], [buildScript, serde, core, app, idle, idleUser, ...newer]);
});

test("empty units go unless they are recent", (t) => {
  const f = fixture(t);
  const empty = (hash, ageMs) => {
    const unit = path.join(f.debug, "build", "core", hash);
    fs.mkdirSync(path.join(unit, "out"), { recursive: true });
    f.ageTree(unit, ageMs);
    return unit;
  };
  const gone = empty("00000000000000aa", HOUR);
  const kept = empty("00000000000000bb", 0);
  assertSwept(f.sweep(), [gone], [kept]);
});

test("old incremental caches go, except the newest of each crate", (t) => {
  const f = fixture(t);
  const gone = [f.incremental("core-1aaa", 30 * HOUR), f.incremental("knot_app-1ccc", 40 * HOUR)];
  const kept = [
    f.incremental("core-1bbb", HOUR),
    f.incremental("core-1ddd", 20 * HOUR),
    f.incremental("knot_app-1eee", 30 * HOUR),
  ];
  assertSwept(f.sweep(), gone, kept);
});

test("gn_out stays while a v8 unit remains, and goes with the last one", (t) => {
  const f = fixture(t);
  const gnOut = path.join(f.debug, "build", "gn_out");
  f.write(path.join(gnOut, "obj", "librusty_v8.a"));
  f.ageTree(gnOut, 30 * DAY);
  const v8 = f.unit("v8", "lib-v8", 30 * DAY);
  assertSwept(f.sweep(), [], [gnOut, v8]);
  assertSwept(f.sweep({ maxGb: 0 }), [gnOut, v8], []);
});

test("the size cap evicts workspace artifacts first, oldest first", (t) => {
  const f = fixture(t);
  const bytes = 2 * MB;
  const serde = f.unit("serde", "lib-serde", 3 * DAY, { bytes });
  const old = f.unit("core", "lib-core", 3 * HOUR, { bytes });
  const recent = f.unit("app", "lib-app", 2 * HOUR, { bytes });
  const building = f.unit("app", "test-lib-app", 0, { bytes });
  assertSwept(f.sweep({ maxGb: 0.007 }), [old], [serde, recent, building]);
  const result = f.sweep({ maxGb: 0 });
  assertSwept(result, [serde, recent], [building]);
  assert.ok(result.after >= bytes && result.after < 2 * bytes);
});

test("a hard-linked file counts once and is freed with its last link", (t) => {
  const f = fixture(t);
  const first = f.unit("core", "lib-core", 3 * HOUR, { bytes: 2 * MB });
  const second = f.unit("app", "lib-app", 2 * HOUR);
  fs.linkSync(path.join(first, "out", "libcore.rlib"), path.join(second, "out", "linked.rlib"));
  f.age(path.join(second, "out"), 2 * HOUR);
  const result = f.sweep({ maxGb: 0.001 });
  assert.ok(result.before < 3 * MB);
  assertSwept(result, [first, second], []);
  assert.equal(result.after, 0);
});

test("only the requested profile is swept", (t) => {
  const f = fixture(t);
  const debug = f.unit("serde", "lib-serde", 30 * DAY);
  const release = path.join(f.dir, "release", "build", "serde", path.basename(debug));
  fs.cpSync(debug, release, { recursive: true });
  f.ageTree(release, 30 * DAY);
  assertSwept(f.sweep({ profile: "release", maxGb: 0 }), [release], [debug]);
});

test("a dry run reports removals without deleting", (t) => {
  const f = fixture(t);
  const old = f.unit("core", "lib-core", 30 * HOUR, { bytes: MB });
  f.unit("core", "lib-core", HOUR);
  const result = f.sweep({ dryRun: true });
  assert.deepEqual(result.removed, [old]);
  assert.ok(result.after < result.before);
  assert.ok(fs.existsSync(old));
});
