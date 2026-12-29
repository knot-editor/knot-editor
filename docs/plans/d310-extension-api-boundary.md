# D310: Modularize the extension API boundary

Status: 🚧 in progress. Executes [D310](../roadmap.md).

## Outcome

- The five monoliths are split by domain.
- An operation's arguments are declared once, as a Rust struct. The decoder and the TypeScript type of its internal call are derived from it.
- The fake test host holds state and records calls. It no longer computes what native code computes.
- Extension authors see no API change, except the wording of argument errors.

## Design

### Test host

- **Kept:** commands, prompt answers, settings and storage records, window and document lists, notices, contracts, and `failNext`.
- **Dropped:** buffer text, edits, marks, find, replace and diff; fuzzy matching; editor handles (selection, viewport, folds, bars, zones, decorations); session restore and layouts; ignore, rename and watch rules for files.
- **Where a test goes**, in this order: delete it if a native test covers it; make it a pure test of a function that doesn't import `knot`; otherwise write a headless product test. Never merge unrelated cases into one product test to save time.
- **Speed gate:** checkpoint 1 measures this on Find and Diff before anything else moves. Measured on 2026-12-29: Find's 24 fake tests take 0.5 s wall; its 13 product tests take 0.44 s wall and 2.2 s summed (0.07–0.44 s each); the whole TypeScript suite takes 6.6 s wall for 993 tests.

### Schema

- **Rust argument structs are the source.** `#[derive(HostArguments)]` generates the decoder and a TypeScript type. Rejected: generating from `knot.d.ts`, which can't express integer ranges and isn't one-to-one with operations; and a neutral IDL, a third language that Rust types would still have to mirror.
- **Calls are named:** `request("openTerminal", { cwd, append })` replaces positional arguments.
- **Rust is the only shape validator.** It throws the same `TypeError` and `RangeError` categories, with the path of the bad field. The facade keeps callbacks, handles, defaults, and rules across fields.
- **The generated types are checked in** as `crates/knot-host/src/js/operations.d.ts`, with a test that fails when they are stale. They can't be built on the fly: the handlers' crate depends on `knot-host`, whose build script compiles the facade.
- **`knot.d.ts` stays handwritten**, because it holds the documentation, generics, and branded types.
- **Decoding still runs no author hooks** and still rejects numeric precision loss.

### Excluded

- Values JavaScript returns to Rust (provider answers, command outcomes) and native events keep their [hand-written decoders](../decisions/extension-host.md#handler-declarations).
- The ordered keybinding batch keeps its own path.
- Running the TypeScript tests inside the real editor.

### Deferred decisions

- Whether to continue replacing the fake: checkpoint 1.
- Whether to migrate every domain, and whether results are typed too: checkpoint 11.

Every checkpoint ends with `just check` and updates the docs that link a moved file.

## Checkpoints

### Part 1: test host

These checkpoints change only tests, so none waits for a manual review. When a checkpoint's **Automatic gate** passes, commit, note the numbers here, and continue with the next one. Stop and ask only when a gate fails, or when a test exposes a product bug. Part 1 ends with one summary: tests deleted, made pure, and made native, and the timings before and after.

#### 1. ✅ Pilot on Find and Diff

**Go.** Medians of three runs:

| | Before | After |
| --- | --- | --- |
| TypeScript suite, wall | 6.2 s, 993 tests | 6.0 s, 971 tests |
| Rust suite, wall | 37.7 s, 3447 tests | 35.3 s, 3458 tests |
| Rust suite, summed | 365.0 s | 342.0 s |
| Find's product tests, summed | 2.0 s, 13 tests | 3.2 s, 24 tests |

- The Rust suite's drop is run-to-run variation, larger than the cost of the new tests.
- **Find's 24 fake tests:** 10 deleted, 1 made pure, 13 made native as 11 tests averaging 0.11 s.
- **Diff's 6 tests with a fake window or buffer:** 1 deleted, 5 made pure.
- **Projection for checkpoints 2–4:** about 160 tests outside Vim use dropped behavior. At Find's rate they become about 70 product tests, adding 0.8 s of wall time, or 1.7 s if every one became native. Vim's Ex cases share one editor.
- The list logic of Find's history moved to `history.ts`, so its limit has a pure test.
- **Product bug found and fixed:** Replace All pressed right after typing used the old replacement. Find's commands now read the bar's fields when they start.

#### 2. ✅ Text and editor packages

- Move the affected tests of `vim`, `word-highlight`, `words`, and `search`.
- **Implementation context:** `crates/knot-ext-vim/tests/vim/` runs table-driven cases on one reused editor, so add Ex cases there. The others go to `crates/knot-ext-workbench/tests/workbench/`.
- **Automatic gate:** the Rust suite's wall time stays within 2 s of the checkpoint 1 baseline, counting all moves so far, and the commit message names the native test covering each deleted one.
- **Model:** Sonnet 5.6; the pilot has set the pattern.
- **Done.** TypeScript: 971 → 945 tests. Rust: 3458 → 3466, with no measurable slowdown: the machine's runs vary by 10 s (37–48 s after, 41–48 s on the commit before).

#### 3. ✅ Version control

- Move the tests of `vcs` that depend on dropped behavior: gutter, hunk, blame, and the text and diff parts of changes and commit. Tests of its registry and state stay.
- **Implementation context:** `crates/knot-ext-vcs/tests/vcs/`, with its fake backend in `fake.rs`.
- **Automatic gate:** as checkpoint 2.
- **Model:** Opus 5.6; the largest suite, with debounces and ordering.
- **Done.** TypeScript: 945 → 904 tests (60 fake tests removed, 19 added, 18 of them pure). Rust: 3466 → 3489, median wall time 40.6 s before and 39.9 s after, over three runs each. Hunk and blame tests used no dropped behavior, so they stay.

#### 4. ✅ Files, sessions, and matching

- Move the affected tests of `explorer`, `projects`, `project-settings`, and `search-everywhere`.
- **Implementation context:** `explorer.rs`, `project_sessions.rs`, `projects.rs`, and `search_everywhere.rs` in the workbench suite.
- **Automatic gate:** as checkpoint 2.
- **Model:** Sonnet 5.6; follows the same pattern.
- **Done.** TypeScript: 904 → 874 tests. Rust: 3489 → 3501, median wall time 41.6 s before and 42.6 s after, over three runs each.
- An empty query matches everything without fuzzy matching, so the fake keeps that case for `completion.match` and `files.search`, and checkpoint 5 does too.

#### 4b. ✅ Remaining packages

- Move the affected tests of `chrome`, `outline`, `tasks`, `language-markdown`, and `vcs` (ref, staging, status), which use the fake's editor handles.
- **Implementation context:** `chrome.rs`, `outline.rs`, and `tasks.rs` in the workbench suite; `crates/knot-ext-vcs/tests/vcs/`. To find the tests, make the dropped behavior throw and run the suite.
- **Automatic gate:** as checkpoint 2.
- **Model:** Sonnet 5.6; follows the same pattern.
- **Done.** TypeScript: 874 → 866 tests. Rust: 3501 → 3504, median wall time 42.0 s before and 42.5 s after, over three runs each.
- Tests that don't need an editor open their windows after the package starts, so no handle is attached.

#### 5. ✅ Shrink and split the fake

- **Done.** The [rule for the fake](../extension-api/README.md#write-and-test-in-typescript) and [its rationale](../decisions/extension-host.md#extension-authoring-and-tests) are documented. `host.ts` went from 4469 lines to an index over one file per domain in `scripts/extensions/testing/host/`, 2800 lines in all.
- Beyond the kept list, the fake still stores files, views, composites, web views, and themes, icons, keymaps, and languages as registered, because package tests read them. It computes nothing native for them.
- TypeScript: 866 → 827 tests. Rust: 3504 → 3511, median wall time 36.4 s over three runs.

**Part 1 in total**, against the commit before checkpoint 1:

| | Before | After |
| --- | --- | --- |
| TypeScript suite, wall | 6.4 s, 993 tests | 2.0 s, 827 tests |
| Rust suite, wall | 37.7 s, 3447 tests | 36.4 s, 3511 tests |

241 fake tests were removed or renamed, 42 of them the fake's own; 62 pure and 64 native tests were added. The TypeScript times were measured side by side; the Rust ones on different runs, whose variation exceeds their difference.

### Part 2: split the files

Moves only: no renames or behavior changes, so each diff reviews as moved code. The domains are the same in every file: documents and windows, files, buffers, editor, views (trees, composites, modals), transient, commands and keymaps, contracts, languages, settings, appearance (themes, icons), chrome (status, menus, notices, decorations), storage and recovery.

#### 6. 🚧 `handlers.rs`

- One module per domain under `src/app/extensions/host/handlers/`. `handlers.rs` keeps `HostContext` and the shared errors.
- **Implementation context:** follow the existing `handlers/{process,text_search,web}.rs`. Handlers register through `inventory`, so no list changes; `tests/handler_linking.rs` proves none was lost.
- **Review gate:** `git diff --color-moved` shows moves only.
- **Model:** Sonnet 5.6; mechanical.

#### 7. `host.rs`

- Move the editor handle watches and undo groups, startup and configuration loading, observation, and file watches into modules under `src/app/extensions/host/`. `host.rs` keeps the struct, lifecycle, and request routing.
- **Implementation context:** follow `host/{modals,web_views,folder_configs}.rs`, which hold `impl ProductExtensionHost` blocks.
- **Review gate:** as checkpoint 6.
- **Model:** Sonnet 5.6; mechanical.

#### 8. `bootstrap.ts`

- One module per domain, plus shared modules for `request`, validation, ownership, and frames. `bootstrap.ts` re-exports them for `knot.ts`.
- **Implementation context:** `crates/knot-host/src/engine/mod.rs` embeds each compiled module with `include_str!`, and `resolve_module_specifier` in `engine/modules.rs` must let private modules import each other while extensions still can't. Update the `knot:bootstrap` paths in `src/js/tsconfig.json` and `scripts/extensions/tsconfig.test.json`. `tests/handler_linking.rs` scans `bootstrap.ts` for operation names and must read every module.
- **Review gate:** a test shows an extension can't import a private module, and the time and heap of an empty package's start are no worse than before beyond noise. If they are, concatenate the modules at build time.
- **Model:** Opus 5.6; module resolution and shared mutable state.

#### 9. `knot.d.ts`

- One declaration file per domain, with `knot.d.ts` as the index that references them.
- **Implementation context:** first check that brands such as `windowIdentity` still resolve across merged `declare module "knot"` blocks. `HostErrorCode` is read by `declaration_tests.rs`, and color keys by `crates/knot-model/src/theme.rs`. `crates/knot-bundled/src/build.rs` lists `knot.d.ts` as a build input and must list every file.
- **Review gate:** every package and `scripts/extensions/examples` type-checks unchanged, and editing one declaration file rebuilds the packages.
- **Model:** Sonnet 5.6; mechanical after the brand check.

### Part 3: schema

#### 10. Derive and generator, on terminals

- Add the derive, named decoding with field paths in errors, the generated `operations.d.ts`, and its freshness test. Type `request` from it.
- Migrate `openTerminal`. Unmigrated operations keep the positional reader.
- **Implementation context:** the derive goes in `crates/knot-handler-macros`, the traits beside `ArgumentReader` in `crates/knot-protocol/src/declarations.rs`, and the V8 side in `DeclarationReader` in `crates/knot-host/src/engine/marshal.rs`. `TerminalArguments` has eleven positional fields, including a destination. The registry already lists every operation.
- **Review gate:** unit tests cover a missing, mistyped, unknown, and out-of-range field, a nested path, and an object whose getter or `toJSON` would run code. A wrong field name in the facade fails type checking.
- **Model:** Opus 5.6; the central design of the plan.

#### 11. Pickers and prompts

- Migrate the picker, input, confirmation, and folder picker operations, the hardest shapes: nested rows, tabs, sections, and callbacks beside data.
- Remove the facade checks Rust now makes.
- **Implementation context:** `PickerArguments`, `FollowPickerArguments`, and their neighbors in the transient handlers; `showPicker` and `pickerSpec` in the facade.
- **Review gate (go/no-go):** compare lines and error messages before and after, and time a large picker. Decide whether to migrate the rest, and whether to type results.
- **Model:** Opus 5.6; the hard case that decides the rest.

#### 12–17. Remaining domains

One checkpoint per line. Each migrates its operations and removes the facade checks they replace.

- **12.** Documents, windows, workspaces, and files.
- **13.** Buffers, and the editor's selection, scrolling, folds, undo groups, and recordings.
- **14.** Editor decorations, blocks, annotations, bars, popovers, and zones.
- **15.** Trees, views, composites, and modals.
- **16.** Commands, keymap presets, contracts, languages, and settings.
- **17.** Themes, icons, status items, menus, notices, decorations, storage, recovery, processes, and web views.

- **Implementation context:** follow checkpoints 10 and 11, in the domain modules from part 2. For 13, run the Vim suite before and after, since every key pays for these calls. For 14 and 15, `serde_json::from_str` on text arguments disappears too.
- **Review gate:** the domain's tests pass with only error wording changed, and `operations.d.ts` shows its operations.
- **Model:** Sonnet 5.6; repeats an agreed pattern. Opus 5.6 for 13, on the hot path.

#### 18. Remove the positional reader

- Delete `ArgumentReader`'s positional methods and any helper left unused.
- Update `docs/architecture/extension-host.md`, the guide for adding an operation, and the handler declarations decision. Then remove this plan and the roadmap item.
- **Review gate:** adding a sample operation touches the Rust handler, the facade, and `knot.d.ts` only.
- **Model:** Sonnet 5.6; cleanup.
