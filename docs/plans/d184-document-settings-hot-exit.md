# D184 — Document-scoped settings survive hot exit

Source: [roadmap D184](../roadmap.md).

## Outcome

After quit and relaunch, or a project session restore, or Reopen Closed Tab, a
document keeps its own setting values (`editor.tabSize`, `editor.softWrap`,
`editor.insertSpaces`, `editor.renderWhitespace`, and any value an extension
scoped to the document), not only its explicit language.

## Design

- No new store. Document state already persists in three places, and this
  reuses the first:
  1. window layouts (`LayoutTab::Document`, in `window_session`, extension
     sessions, and the reopen stack): open tabs only;
  2. view-state memory (`view_state` keyed table, per URI): closed files;
  3. the recovery database: dirty text.
- `LayoutTab::Document` gains `settings`: a map of setting key to JSON value,
  omitted when empty. Capture records every entry whose scope is exactly the
  document (no language or view fact), defined or not.
- Restore writes them back at document scope wherever the explicit language
  is applied (`apply_layout`, reopen), after the document has attached, so
  they land after load-time indentation detection and win over it. Detected
  values are recorded too; restoring them is harmless.
- Nothing is kept for documents that are not open; view-state memory is not
  extended.

## Exclusions

- Entries scoped to a document together with a language or view fact.
- Persisting document settings across closing a file (view-state memory).

## Checkpoint 1 — Record and restore document settings ✅

Done: see [window layouts](../architecture/workbench-and-lifecycle.md#window-layouts) and [documents and persistence](../architecture/documents-and-persistence.md).

Deliverables:
- `SettingsStore` lists the entries scoped exactly to a document.
- `LayoutTab::Document.settings`, captured and planned alongside `language`
  (`PlannedTab::Document`), restored by both window restore and Reopen Closed
  Tab; bump `WINDOW_LAYOUT_VERSION`.
- Docs: the window-layouts section of
  [workbench and lifecycle](../architecture/workbench-and-lifecycle.md#window-layouts)
  and the language paragraph of
  [documents and persistence](../architecture/documents-and-persistence.md)
  name the recorded document settings; remove D184 from the roadmap.

Validation:
- Model test for the store listing (document-only entries, other scopes
  excluded, undefined keys included).
- Layout tests: capture records document values and omits an empty map;
  serialization round-trips.
- Restore tests: a restored tab gets its values back; a recorded `tabSize`
  beats the value detection writes on load; Reopen Closed Tab restores them.

Review gate: in the running app, set a document's tab size (Change Indentation)
and toggle soft wrap, quit, relaunch: both persist. Close the tab and Reopen
Closed Tab: both persist.

**Implementation context:**
- `crates/knot-model/src/settings.rs`: add a listing next to
  `release_document` (`SettingsStore::entries` keyed by key, `Entry.scope`).
- `src/app/window_layout.rs`: `LayoutTab::Document` (field next to `language`,
  same serde skip pattern), capture at the `language_is_explicit` filter
  (~line 328), `PlannedTab::Document` in `plan` (~line 427), existing layout
  tests around line 700–920.
- `src/app/settings.rs`: an app helper writing a document's values at its
  document scope, mirroring `set_document_tab_size`.
- Restore sites: `apply_layout` in `src/app/product/sessions.rs` (~line 764)
  and the reopen path in `src/app/product/reopen.rs` (~line 86–155), next to
  `set_document_language`.
- Ordering: `DocumentCollection::attach` in `src/app/documents.rs` runs load
  detection; restore runs after it.

**Model:** Sonnet.
