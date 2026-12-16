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
  wins. It watches each folder it scanned and its `.knot` folder; when a file
  changes, appears, or goes away, it resets what that file wrote, reads it
  again, and rewrites the files below it so the nearest still wins.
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

### 1. ✅ `path` fact in the store

`SettingsScope.path` is a glob in a write's scope and a normalized document
path in a read's context, matched as described in
[settings](../settings.md); an invalid glob is rejected with
`InvalidSettingPath`. Existing callers pass `path: None` until checkpoint 2.

### 2. ✅ Document reads carry their path, and the API takes it

Every document-scoped read passes the document's decoded URI path, and
`settings.set`, `get`, and `reset` take `path` in their scope; see
[settings](../settings.md) and the
[settings API guide](../extension-api/settings.md).

### 3. ✅ `@knot/project-settings` reads files when documents open

The bundled package reads the `.knot/settings.json` files from an opened
document's folder up, once per file per session, and writes them root-down
with `{ path }` (and `{ path, language }`) scopes, so the nearest file wins.
Bad JSON and rejected values are reported as notices while the other values
apply. It records what each file wrote, for checkpoint 4. It works for any URI
scheme.

### 4. 🚧 Watching: edits, new files, and deletions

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
**Scope note:** opens and watch batches run one at a time. While nested files
are rewritten after an upper edit, documents below them briefly read the upper
value.
