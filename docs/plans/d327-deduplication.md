# Deduplicate storage, protocol, handler, view, and extension code

Status: 🚧 in progress. Roadmap item [D327](../roadmap.md), from the
[architecture review](../reports/architecture-review.md#concrete-duplication-and-robustness-hotspots).

## Goal

Each copied layer has one owner. Extension authors get small URI, error, and
text helpers from `knot`. The only visible change is that folder URIs at a
filesystem root are handled correctly.

## Design

- **SQLite.** One module opens a database file and checks its schema. The
  pragmas `state_database.rs` omits are already the defaults of SQLite and
  rusqlite, so sharing the opener changes no behavior there. The state database
  keeps its tables created on demand and versioned per record, and still never
  creates its file on a read.
- **Locks.** The three stores use `parking_lot::Mutex`, as `knot-host` does.
- **Pickers.** `knot-model` uses the protocol's `PickerTab`, `PickerSection`,
  `PickerAction`, and `PickerToggle`.
- **ID newtypes.** One `macro_rules!` in `knot-protocol` declares them.
- **Handlers.** `#[derive(HostSuccess)]` covers types encoded as JSON, and
  `#[from]` on a `HostError` variant generates its conversions.
- **Extension identity.** Every struct and function that carries `extension`
  and `lifecycle` carries one `ExtensionKey` instead: `key` on transport types,
  `owner` on registrations.
- **Settings.** Native keys become `Setting<T>` constants. `T` also gives the
  definition its type and default, so a read with the wrong type does not
  compile. Extension keys stay strings checked at runtime.
- **Extension helpers.** They are public API, since packages have no npm
  dependencies to get them from. They are pure TypeScript in the host's
  modules, and the fake host exports the same code:

  ```ts
  uris.trim(uri)            // no trailing slash; "file:///" and "file:///C:/" keep theirs
  uris.parent(uri)          // string | null at a root
  uris.name(uri)            // decoded last segment, "" at a root
  uris.contains(root, uri)  // at a path boundary
  uris.relative(root, uri)  // decoded path below root, or null
  uris.join(base, path)     // encodes the segments of "a/b"
  uris.path(uri)            // decoded path, for display
  errorCode(error)          // string | undefined
  isGone(error)             // InvalidTarget, BufferClosed, ViewNotFound, Cancelled, OwnershipDisposed
  utf8Length(text)          // length in buffer-offset units
  ```

  Decoding a malformed escape returns the raw text. A lone surrogate counts
  as 3 bytes. A missing contract provider is
  `errorCode(error) === "ContractNotFound"`, not `isGone`.
- **Views.** Editors and terminals share one scrollbar hover and drag state,
  and the product's three divider drags become one type.

## Exclusions

- `rowId`/`parseRowId`: the copies encode different data.
- `Modifiers` and `ExitStatus`: their fields differ, and sharing them would
  couple independent leaf crates.
- Hand-copied contract `.d.ts` files (D242), splitting
  `knot-protocol/src/lib.rs` (D326), and moving policy out of `src/app` (D325).
- Other `unwrap`/`expect` hotspots the review lists.

## Checkpoints

### ✅ 1. One SQLite opener

**Implementation context**
- New `crates/knot-model/src/sqlite.rs`: `open(path)` creates the directory,
  opens with the flags of `recovery.rs`, and sets the three pragmas;
  `ensure_schema(transaction, application_id, version, objects)` creates an
  empty database's schema or rejects a different one.
- `Database::open` in `recovery.rs` and `extensions/storage.rs` call both.
  Recovery still reads its highest generation there.
- `state_database.rs`: `read`, `read_rows`, and `with_writer` call `open`. It
  must accept `IN_MEMORY`, whose parent is empty.
- Add `parking_lot` to `knot-model` and use it in these three files only.

**Tests:** the opener's pragmas, a new schema, and a rejected version,
application, and schema, in `sqlite.rs`. The stores keep their own tests of
preserved databases.

**Review gate:** `just check`.

**Model:** Sonnet; small and well covered.

### ✅ 2. Picker types and ID newtypes

**Implementation context**
- Delete the four structs from `crates/knot-model/src/picker.rs` and
  `picker/session.rs` and re-export the protocol's. `PickerToggle::on` becomes
  `toggled`.
- Drop the field-by-field copies in `From<knot_protocol::PickerLevel>`
  (`session.rs`), `src/app/product.rs` (around the `PickerScope`
  destructuring), and `src/app/extensions/host/handlers/transient.rs`.
- An `id_type!` macro in `crates/knot-protocol/src/lib.rs` takes the doc
  comment, extra derives, and name. All get `const fn new` and `value`.

**Tests:** existing picker and protocol tests.

**Review gate:** `just check`.

**Model:** Sonnet; mechanical.

### ✅ 3. Handler derives

**Implementation context**
- `crates/knot-handler-macros/src/lib.rs`: add `derive(HostSuccess)`, which
  calls `encode_json`, and `#[from]` in `expand_error`. Plain `#[from]` converts
  from the variant's own field type; `#[from(AccessError)]` also converts
  through it with `.into()`, as `WorkspaceError` needs.
- Use them in `crates/knot-protocol/src/declarations.rs`, `knot-model`
  (`window_layout.rs`, `editor.rs`), and `src/app/extensions`.
- Impls that do more stay written out: `()`, `TextSnapshot`, generic types, and
  `From<AccessError> for TransientError`.

**Tests:** both forms of `#[from]` and the derive, beside the existing
`HostError` derive tests.

**Review gate:** `just check`.

**Model:** Opus; macro design.

### ✅ 4. `ExtensionKey` in the protocol and host

**Implementation context**
- `RequestContext`, `HostRequest`, `HostResponse`, and `CommandInvocation` in
  `crates/knot-protocol/src/lib.rs` get `key: ExtensionKey`.
- Follow the compiler through `crates/knot-host/src` (scheduler, pool, engine)
  and the readers in `src/app`. Handlers use `context.request.key`.

**Tests:** existing tests, updated.

**Review gate:** `just check`;
`rg "ExtensionKey::new\(.*request" src/app` finds nothing.

**Model:** Sonnet; wide but compiler-driven.

### ✅ 5. `ExtensionKey` in commands, providers, and buffers

**Implementation context**
- `crates/knot-model/src`: `commands/catalog.rs`, `commands/keymaps/presets.rs`,
  `providers.rs`, `completion.rs`, `tree.rs`, and `buffer.rs`.
- Their wrappers: `src/app/commands`, `tree_view.rs`, `model.rs`,
  `transient.rs`, and `extensions/{semantics,buffers}.rs` and `host/`.

**Tests:** existing tests, updated.

**Review gate:** `just check`.

**Model:** Sonnet; same change as checkpoint 4.

### ✅ 6. `ExtensionKey` in the remaining registries

**Implementation context**
- `crates/knot-model/src`: `icons.rs`, `themes.rs`, `languages.rs`, `menus.rs`,
  `status_bar.rs`, `window_title.rs`, `resource_decorations.rs`, and
  `settings.rs` (including `SettingOwner::Extension`).
- Their wrappers of the same names in `src/app`. Every `remove_lifecycle` takes
  one `ExtensionKey`.

**Tests:** existing tests, updated.

**Review gate:** `just check`;
`rg "lifecycle: ExtensionLifecycleId" src crates` finds only `ExtensionKey`.

**Model:** Sonnet; same change as checkpoint 4.

### ✅ 7. Typed keys for editor and font settings

**Implementation context**
- `crates/knot-model/src/settings.rs`: `Setting<T>` holds the key name; a
  `SettingValue` trait gives each `T` its `SettingType`, reading, and writing.
  Implement it for `bool`, `i64`, `f64`, `String`, `Vec<String>`, `Vec<i64>`,
  and an integer-or-text enum for `editor.indentSize`.
- `SettingsStore::value(&Setting<T>, context) -> T` holds the one `expect`,
  which names the key. `native_definitions` builds definitions from typed keys.
- Convert the `EDITOR_*` and `FONT_*` constants, `typography.rs`, and their
  functions in `src/app/settings.rs`. The five `set_document_*` functions share
  one typed document write. Clamps and named values, such as `LineNumbers`, stay
  in those functions.

**Tests:** each `SettingValue` round-trips and matches its `SettingType`; every
native default reads back through its typed key.

**Review gate:** `just check`.

**Model:** Opus; the type design decides checkpoint 8.

### ✅ 8. Typed keys for the other settings

**Implementation context**
- Convert the remaining constants and their readers in `src/app`: files,
  workbench, terminal, notifications, messages, status bar, breadcrumbs,
  completion, picker, theme, icons, keymap, and extensions.
- `boolean`, `integer`, `number`, `text`, `strings`, and `set_boolean` in
  `src/app/settings.rs` become one typed read and one typed write. The dynamic
  key in `src/app/theme.rs` keeps a string lookup.

**Tests:** existing tests, updated.

**Review gate:** `just check`; `src/app/settings.rs` has no `expect`.

**Model:** Sonnet; follows checkpoint 7.

### ✅ 9. Public extension helpers

**Implementation context**
- New pure modules `uris.ts` and `text.ts` in
  `crates/knot-host/src/js/bootstrap/`; `isGone` joins `errorCode` in
  `errors.ts`, whose `errorCode` now returns only strings. Export them through
  `bootstrap.ts` and `knot.ts`.
- Declare them in a new `knot/uris.d.ts`, `common.d.ts`, and `buffers.d.ts`,
  and reference the new file from `knot.d.ts`.
- `scripts/extensions/testing/knot.ts` re-exports the same modules, as
  `testing/contract.ts` does with the host's schema builder. The modules must
  not import native bindings.
- `uris` follows `ResourceUri` in `crates/knot-model/src/resource.rs`.
- Document them in `docs/extension-api/application.md`.

**Tests:** `crates/knot-host/js-tests/` for every function: filesystem and
drive roots, trailing slashes, other schemes, sibling names with a shared
prefix, malformed escapes, and surrogates. One engine test that an extension
can import them.

**Review gate:** `just check`; read the declarations.

**Model:** Opus; public API.

### ✅ 10. Packages use `isGone`, `errorCode`, and `utf8Length`

**Implementation context**
- Remove the local `isGone` from `word-highlight`, `diff`, `bookmarks`,
  `outline`, and `vcs` (`blame.ts`, and `isBufferGone` in
  `extension.ts`). `vcs/src/repositories.ts` and `welcome/src/providers.ts`
  check `ContractNotFound` instead, under a name that says so.
- Replace the `(error as { code?: string }).code` casts with `errorCode`.
- Remove `utf8Length` from `vim/src/text.ts`, `search/src/results.ts` (callers
  that pass `end` slice the text), and `find/src/search.ts`.

**Tests:** existing package tests.

**Review gate:** `just check`.

**Model:** Sonnet; mechanical.

### ✅ 11. Packages use `uris`

**Implementation context**
- Delete `extensions/lib/tree/src/uri.ts`, which turns `file:///` into `file:`,
  and the same helper in `projects/src/inference.ts`. `compact.ts` stays.
- Delete `git/src/uri.ts` except `ancestor`, built on `uris.parent`.
- Replace the helpers in `explorer/src/{rows,names}.ts`,
  `projects/src/registry.ts`, `bookmarks/src/rows.ts`, `search/src/rows.ts`,
  `search-everywhere/src/{rows,recent}.ts`, `git/src/operation.ts`,
  `vcs/src/{repositories,ref,rows}.ts`, `welcome/src/sections.ts`, and
  `vim/src/ex.ts`, plus inline `lastIndexOf("/")` on URIs.
- Package-specific rules stay: `~` for the home folder, the text `:e` accepts,
  and `project-settings`' scope globs.
- Update [shared source between bundled packages](../decisions/bundled-packages.md#shared-source-between-bundled-packages):
  general helpers are public API, and `extensions/lib` holds feature code.

**Tests:** explorer and projects cases with `file:///` as the root.

**Review gate:** `just check`; `just run`, open `/` as a folder, then expand,
create, and rename in the explorer.

**Model:** Opus; the copies differ subtly at roots and in decoding.

### ✅ 12. One scrollbar state

**Implementation context**
- `src/app/scrollbar.rs`: a `Scrollbars` value holds the painted bars, the
  hovered axis, and the drag. Its press, move, and release return the offset to
  scroll to and whether to repaint.
- Replace the fields and handling in `src/app/editor/{view,input,paint}.rs` and
  `src/app/terminal/view.rs`. Each view still converts the offset to its own
  unit. `over_list` uses the same state.

**Tests:** press, drag, release outside, and hover changes, in `scrollbar.rs`.

**Review gate:** `just check`; `just run`, drag and hover the scrollbars of an
editor (both axes), a terminal, and a picker.

**Model:** Opus; input handling across three surfaces.

### 13. One divider drag, and cleanup

**Implementation context**
- `src/app/product.rs`: `DockResizeDrag`, `SlotResizeDrag`, and
  `SplitResizeDrag` become one `DividerDrag` with the start pointer and value
  and a target enum, in one field instead of three. Its users are in
  `product/render.rs`.
- Remove what this plan fixed from the architecture review report. Remove D327
  from the roadmap, and this plan.

**Tests:** the existing `layout_resize.rs` and dock tests.

**Review gate:** `just check`; `just run`, drag a dock edge, the divider
between two tool windows of one side, and a split.

**Model:** Sonnet; contained.
