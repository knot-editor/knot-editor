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
- **Rust is the only shape validator.** It throws the same `TypeError` and `RangeError` categories, with the path of the bad field. It also checks the rules across fields that only involve data, such as unique IDs and references between fields, because the facade would run them on unchecked shapes. The facade keeps callbacks, handles, and the rules about callbacks.
- **The generated types are checked in** as `crates/knot-host/src/js/operations.d.ts`, with a test that fails when they are stale. They can't be built on the fly: the handlers' crate depends on `knot-host`, whose build script compiles the facade.
- **`knot.d.ts` stays handwritten**, because it holds the documentation, generics, and branded types.
- **Decoding never calls `toJSON`** and still rejects numeric precision loss. It reads each field once, as an ordinary property: a getter runs, and what it throws reaches the caller. Rejecting getters would change the API and cost a descriptor lookup per field.
- **An unknown field is an error only at the top level** of a call, where it is a facade bug. Nested author data keeps ignoring them, as `knot.d.ts` promises, except in types marked `strict`, for data whose unknown fields were already errors: the controls of a layout, the options of a contract's `serve`, icon definitions, the syntax styles of a theme, and resource decorations.

### Excluded

- Values JavaScript returns to Rust and native events, except the answers of picker and input callbacks (11) and of providers (18), keep their [hand-written decoders](../decisions/extension-host.md#handler-declarations).
- The ordered keybinding batch keeps its own path.
- Running the TypeScript tests inside the real editor.
- Typing the results of operations.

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

#### 6. ✅ `handlers.rs`

- **Done.** One module per domain under [`handlers/`](../../src/app/extensions/host/handlers/); `handlers.rs` keeps `HostContext`, the shared errors, and the tests that span domains.

#### 7. ✅ `host.rs`

- **Done.** One module per domain under [`host/`](../../src/app/extensions/host/); `host.rs` keeps the struct, lifecycle, and request routing.

#### 8. ✅ `bootstrap.ts`

- **Done.** One module per domain under [`bootstrap/`](../../crates/knot-host/src/js/bootstrap/); `bootstrap.ts` re-exports what the facade imports.
- The [build joins them into one module](../development.md): loaded apart, they made an empty package start in 5.2 ms with 0.82 MB of heap, against 4.6 ms and 0.71 MB joined, the same as before the split.

#### 9. ✅ `knot.d.ts`

- **Done.** One declaration file per domain under [`knot/`](../../crates/knot-host/src/js/knot/); `knot.d.ts` is the index that references them. Brands resolve across the merged `declare module "knot"` blocks.

### Part 3: schema

#### 10. ✅ Derive and generator, on terminals

- **Done.** `openTerminal` takes named arguments; [handler declarations](../architecture/extension-host.md#handler-declarations-and-transport) describes the derive and the generated types.
- After changing a struct, run `just operation-types` before editing the facade: stale types fail the build that regenerates them.
- An optional field takes `null` as left out, so `terminals.open({ cwd: null })` no longer throws.
- `processes` keeps the facade's `processArguments` until checkpoint 17, which can reuse the `EnvironmentOverrides` type that terminals decode `env` into.

#### 11. ✅ Pickers and prompts

- **Go:** migrate the remaining domains. Results stay untyped: Rust already builds them, so typing them would remove no checks.
- **Done.** The answers of picker and input callbacks [decode with the same structs](../architecture/extension-host.md#handler-declarations-and-transport) as the arguments. The facade's `transient.ts` went from 372 lines to 157, and the handlers from 864 to 728; the shared rules are in `answers.rs`.
- In a release build with 10,000 rows, on the extension's thread, `showPicker({ items })` takes 12 ms, from 74 ms, and checking an `onQuery` answer takes 19 ms, from 11 ms.
- `just operation-types` fails when the facade already uses the new types: generate them before editing the facade, or set its edits aside.

#### 12–17. ✅ Remaining domains

One checkpoint per line. Each migrates its operations and removes the facade checks they replace.

- **12.** ✅ Documents, windows, workspaces, and files. `documentSymbols`, `watchDocumentSymbols`, `languageForFile`, and `recoveryRetain` are already migrated.
- **13.** ✅ Buffers, and the editor's selection, scrolling, folds, undo groups, and recordings. Buffer contributions move with the decorations of 14, whose items they share. In a release build, reading the arguments of `setSelection` takes 1 µs, from 0.15 µs, and those of `selection` 0.5 µs, from 0.1 µs; the Vim suite takes 2.2 s, from 2.1 s, within the variation between runs.
- **14.** ✅ Editor decorations, blocks, annotations, bars, popovers, and zones.
- **15.** ✅ Trees, views, composites, and modals. The facade still checks the items tree providers answer, until 18.
- **16.** ✅ Commands, keymap presets, contracts, languages, and settings. The arguments of `commands.invoke` now nest at most 128 deep, like the JSON data of other migrated calls. Contract descriptors, arguments, and results stay JSON text, which passes between packages unchanged.
- **17.** ✅ Themes, icons, status items, menus, notices, decorations, storage, recovery, processes, and web views. Stored values nest at most 128 deep, like the JSON data of other migrated calls, and the facade still makes the strict JSON copy of stored values and web view messages. A bad `when` term of a menu item is a `RangeError`, as for commands.

- **Implementation context:** follow checkpoints 10 and 11, in the domain modules from part 2. For 13, run the Vim suite before and after, since every key pays for these calls. For 14 and 15, `serde_json::from_str` on text arguments disappears too.
- **Review gate:** the domain's tests pass with only error wording changed, and `operations.d.ts` shows its operations.
- **Model:** Sonnet 5.6; repeats an agreed pattern. Opus 5.6 for 13, on the hot path.

#### 18. 🚧 Provider answers

- **Why:** a tree item is checked twice, by `treeItem` in `views.ts` and by the hand-written decoder in `engine/marshal.rs`. It comes after 17, which derives the decorations that tree items carry.
- **Go:** derive the decoder of tree items and remove `treeItem` and the helpers only it uses. Decode straight into the Rust type instead of through JSON text, because trees can be large. The facade keeps the callbacks.
- **Audit:** list the other values callbacks return (such as completions and command outcomes) that both sides check. Agree with the user which ones to migrate here before changing them.
- Correct the [handler declarations decision](../decisions/extension-host.md#handler-declarations), which says that nothing in this direction can drive generation and that each type has one conversion.
- **Review gate:** the tree tests pass with only error wording changed, and a release build decodes an answer of 10,000 tree items no slower than before, or the difference is agreed.
- **Model:** Opus 5.6; a new decoding path, on large answers.

#### 19. Remove the positional reader

- Delete `ArgumentReader`'s positional methods and any helper left unused.
- Update `docs/architecture/extension-host.md`, the guide for adding an operation, and the handler declarations decision. Then remove this plan and the roadmap item.
- **Review gate:** adding a sample operation touches the Rust handler, the facade, and `knot.d.ts` only.
- **Model:** Sonnet 5.6; cleanup.
