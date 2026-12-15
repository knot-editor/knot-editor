# D089 — Project-local settings

Status: 🚧 in progress. Source: [roadmap D089](../roadmap.md).

## Outcome

A folder holding `.knot/settings.json` applies those settings to every
document under it, in any project and any window that opens it. Editing,
adding, or deleting the file updates open documents.

## Design

- **File.** `.knot/settings.json`, declarative data that runs no code. Top-level
  keys apply to the folder; `"languages": { "<id>": { … } }` scopes values to a
  language too. A per-project JavaScript file waits for workspace trust (D124).
- **`path` scope fact.** A glob over normalized document paths, matched with
  `globset` as the store reads it. It counts as one fact like the others, so
  `{ path, language }` beats `{ path }`, which beats an unscoped value; ties go
  to the latest write. A path value and a document value therefore tie, and
  the later write wins (editing the file overrides an earlier per-document
  toggle).
- **Reader.** A bundled package, `@knot/project-settings`, using only the public
  API. For each opened document it reads the files on the way from the
  document's folder up to the filesystem root, as EditorConfig does, and writes
  each with `{ path: "<folder>/**" }`, from the root down, so the nearest file
  wins. It watches the files it found; when one changes or goes away, it resets
  what that file wrote and rewrites the chain root-down to keep the order.
  Invalid JSON or a value of the wrong type is reported as a notice, and the
  file's other values still apply.
- **EditorConfig** (D090) lands later in this same package, on the same
  discovery, watching, and ordering.

## Exclusions

- Keys read without context ("Global" in [settings](../settings.md)) ignore
  path values; making them follow the project needs a path at every read.
- No per-project values in the `@knot/projects` record.
- No code in project settings and no workspace trust (D124).

## Checkpoints

### 1. 🚧 `path` fact in the store

Add `path: Option<String>` to `SettingsScope`, counting in `fact_count`,
`describe`, and `matches`; keep the compiled glob with the entry so reads
don't recompile it. A context's `path` is a document path, a scope's is a glob.
**Implementation context:** `crates/knot-model/src/settings.rs`
(`SettingsScope`, `Entry`, `find`); tests in `settings/tests.rs`. Normalize the
same way documents do for their URIs (see
[documents and persistence](../architecture/documents-and-persistence.md)).
Validation: unit tests for glob match and miss, precedence with language and
document facts, ties to the latest write, `reset` of an exact path scope.
Review gate: code review of the store change.
**Model:** Sonnet.

### 2. Document reads carry their path, and the API takes it

Every read made for a document passes its path: editors, save cleanup,
autosave, indentation detection, view-state memory. `settings.set`, `get`,
and `reset` take `path` in their scope.
**Implementation context:** `settings_scope` in `src/app/editor.rs`, the
document scopes in `src/app/settings.rs`, `autosave.rs`, `documents.rs`,
`view_state_memory.rs`; scope decoding near `handlers.rs:7243`;
`SettingsScope` in `crates/knot-host/src/js/knot.d.ts`. Update
[settings](../settings.md) and the
[settings API guide](../extension-api/settings.md).
Validation: product tests that a path-scoped `editor.tabSize` reaches an editor
under the folder and not one outside it, and that save cleanup follows a
path-scoped `files.trimTrailingWhitespace`.
Review gate: in `post-init.js`, `settings.set("editor.tabSize", 2, { path: "<repo>/**" })`; open files inside and outside the repo.
**Model:** Sonnet.

### 3. `@knot/project-settings` reads files when documents open

New package in the workbench group: on each opened document, find the
`.knot/settings.json` files from its folder up, parse them, and write them
root-down with path (and language) scopes, once per file per session. Report
bad JSON and rejected values as notices.
**Implementation context:** mirror a small workbench package such as
`extensions/@knot/words`; register it in `crates/knot-ext-workbench`. Document
opening through the `opened` observation event in `knot.d.ts`; files through
the `files` API.
Validation: package tests for discovery, root-down order (nearest file wins),
language sections, and a bad value not blocking the others.
Review gate: a sample repository with nested `.knot/settings.json` files; open
documents at several depths and check tab size and wrapping.
**Model:** Sonnet.

### 4. Watching: edits, new files, and deletions

Watch each found file and its `.knot` folders; on a change, reset the file's
previous values and rewrite the affected chains root-down. A newly created file
above an open document applies too.
**Implementation context:** `files.watch` in `knot.d.ts`; the package's state
from checkpoint 3 records what each file wrote, so a reset removes exactly that.
Validation: package tests that edit, delete, and create files, including an
upper file edit that must not override a nearer one.
Review gate: edit, delete, and recreate the sample files while documents are
open.
**Model:** Opus — ordering of rewrites across nested files and watch events is
the subtle part.
