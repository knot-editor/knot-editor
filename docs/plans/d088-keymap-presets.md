# D088 — Keymap presets

Status: 🚧 approved, not started. Source: [roadmap D088](../roadmap.md).
Launch needs checkpoints 1–4; 5 and 6 add IntelliJ.

## Outcome

Knot ships three keymap presets: `knot` (the default), `vscode`, and
`intellij`, per platform. Select Keymap Preset picks one, and the choice
survives restarts. A preset binds each editor's default keys to Knot's
equivalent commands. A key whose command Knot does not have stays unbound.
IntelliJ's double Shift opens Search Everywhere.

## Design

- **The Knot preset stays native and stays the default.** It is a mix of
  VS Code keys and IntelliJ's numbered tool windows, so checkpoint 1 reviews
  it as a whole before the other presets are derived from it.
- **Other presets are registrations of the bundled package `@knot/keymaps`**
  (in `knot-ext-workbench`), which follows the rule that presets other than
  Knot's are registrations
  ([decisions](../decisions/commands-and-settings.md#commands-and-keymaps)).
  Each preset is derived: it spreads `keymaps.getPreset("knot")` and then
  overrides or unbinds (`command: null`) the keys where the editor differs.
  Movement, editing, completion, and picker keys therefore stay shared. Each
  preset branches on `knot.platform` in code.
- **Terminal pass-through applies to every preset.** On Windows and Linux,
  global plain ctrl+printable bindings are unbound in terminals. Today only
  `knot_preset` computes this; it moves to where any selected preset is
  installed, so a derived preset that adds a ctrl+letter key leaves it to
  the shell.
- **Selection is stored by the package.** Settings are not persisted, so
  Select Keymap Preset writes `keymap.preset` and keeps the choice in the
  package's storage. At activation the package writes the stored choice
  again, as `@knot/themes` does for Select Theme. The picker does not preview
  presets.
- **No first-launch prompt.** D166 (guided personal configuration) can add one
  later.
- **Modifier-tap bindings.** A keystroke may be a lone modifier tap: `shift`,
  `ctrl`, `alt`, or `cmd` pressed and released with no other key, so
  `shift shift` is a two-tap sequence. A tap reaches the router as a
  keystroke when the modifier is released. A tap sequence times out after a
  short interval (proposed: 400 ms) instead of the one-second sequence
  timeout, so two separate Shift presses do not fire it. Formatting shows it
  as ⇧⇧ (macOS) or Shift Shift.

## Exclusions

- Zed and Sublime presets (D282).
- Asking for a preset at first launch (D166).
- Commands that only exist in the other editors, such as multiple cursors.
  Their keys stay unbound.

## Checkpoints

### 1. Review the Knot preset 🚧

**Agreed table.** The preset stays VS Code-based, with IntelliJ's fixed tool
window numbers (`mod-1`–`4`), Recent Files (`mod-e`), and Zed's `mod-k` pane
chords. Show Diff keeps `mod-d`, and Go to Line keeps `ctrl-g`. Added, all from VS Code: Save All
`mod-alt-s`; Split Right `mod-\`; palette `f1`; Toggle Soft Wrap `alt-z`; Fold
All `mod-k mod-0`; Unfold All `mod-k mod-j`; Trim Trailing Whitespace
`mod-k mod-x`; Fold and Unfold on Windows and Linux `ctrl-shift-[` and
`ctrl-shift-]`. Search Everywhere is `cmd-t` on macOS, as VS Code and Zed bind
workspace symbols, and has no key on Windows and Linux, which leave ctrl-t to
the shell. `@knot/bookmarks` binds its keys with ctrl instead of cmd on
Windows and Linux.

Hold a design discussion with the user about the Knot preset's defaults:
compare each group (files and tabs, panes, tool windows, search and
navigation, editing, terminal) with VS Code, IntelliJ, and Zed, and agree on a
coherent set. Record the agreed table's rationale in this plan, then apply it
to the native tables.

**Implementation context:** `src/app/commands/keymaps/presets.rs`
(`SHARED_BINDINGS`, `MACOS_BINDINGS`, `PC_BINDINGS`, and the OS tables); tests
in `src/app/commands/keymaps/tests.rs` and `src/app/product/tests/keybindings.rs`.
Docs that quote bindings: `docs/architecture/commands.md` (completion and
picker keys), `docs/architecture/editor-and-languages.md`, and packages that
document keys (grep the old key strings).

**Validation:** existing keymap tests updated to the new table; `just check`.
**Review gate:** the user approves the table before it is applied, then
tries the changed keys in the running app.
**Model:** Opus — it sets the defaults every other preset derives from.

### 2. Terminal pass-through for every preset

Move the Windows and Linux terminal pass-through (global plain ctrl+printable
keys unbound in terminals, except Go to File, plus ctrl-shift-c and
ctrl-shift-v) from `knot_preset` to where the selected preset is installed,
so registered presets get it too.

**Implementation context:** `knot_preset` and `reaches_the_shell` in
`src/app/commands/keymaps/presets.rs`; `PresetRegistry::select` in
`crates/knot-model/src/commands/keymaps/presets.rs` is the place that returns
the bindings to install, so the rule becomes model code with plain tests there
(taking the platform). `getPreset("knot")` must keep returning the bindings
without the pass-through, so a derived preset does not copy it twice.

**Validation:** model tests: a registered preset with a global ctrl-letter key
is unbound in terminals on Windows and Linux, but not on macOS; Go to File keeps
its key; the Knot preset's effective map is unchanged.
**Review gate:** `just check`; no manual check (no user-visible change).
**Model:** Sonnet.

### 3. `@knot/keymaps` with the VS Code preset

Add the package and register `vscode` ("VS Code"): Knot's bindings,
overridden and unbound where VS Code's defaults differ for each platform.
Add a test that every binding of every registered preset names a registered
command, under product startup with all bundled packages.

**Implementation context:** mirror `extensions/@knot/themes` (manifest,
`src/main.ts`, `test/`) and add it to `crates/knot-ext-workbench/build.rs`,
`crates/knot-app/tests/bundled_packages.rs`'s list, and a test module in
`crates/knot-ext-workbench/tests/workbench/`. The registered-command test goes
in `crates/knot-app/tests/` (it needs every group's commands), iterating
`listPresets`/`getPreset` through the product's preset registry; it covers the
current platform, and CI runs it on each. It can replace
`BUNDLED_PACKAGE_COMMANDS` in `src/app/commands/keymaps/tests.rs`. Package
unit tests use `scripts/extensions/testing/host.ts`.

**Validation:** package unit tests of the overrides per platform; the
registered-command test; a workbench test that selecting `vscode` through
the setting changes a key's command.
**Review gate:** in post-init.js, `settings.set("keymap.preset", "vscode")`,
then try the overridden keys (write the Try: lines into post-init.js).
**Model:** Sonnet.

### 4. Select Keymap Preset

A `keymaps.select-preset` command ("Select Keymap Preset") shows a picker of
`listPresets`, marking the current one, writes `keymap.preset`, and stores the
choice; activation writes the stored choice again.

**Implementation context:** mirror `extensions/@knot/themes/src/selection.ts`
(storage record, `restore`, `select`) and its tests.

**Validation:** package tests for restore, select, and dismiss; a workbench
test that a stored choice is applied at startup.
**Review gate:** run Select Keymap Preset, pick VS Code, restart, and check
the choice was kept.
**Model:** Sonnet.

### 5. Modifier-tap bindings

Let a keystroke be a lone modifier tap, and let `shift shift` sequences
match, with their short timeout. Show them in the palette, Show
Keybindings, and the API's key parsing.

**Implementation context:** keystroke parsing and formatting in
`crates/knot-model/src/keys.rs`; the router's sequence and timeout in
`crates/knot-model/src/commands/key_router.rs`; tap detection from
`ModifiersChangedEvent` (see `src/app/product/navigation.rs` and
`render.rs`'s `on_modifiers_changed`) feeding `src/app/product/key_routing.rs`.
A tap is cancelled by any key-down or mouse-down while the modifier is held.
Update [commands](../architecture/commands.md#keymaps).

**Validation:** router tests (tap, tap pairs within and past the timeout, a
tap followed by a typed key, shift held for a capital letter); a window test
that a `shift shift` binding runs its command.
**Review gate:** bind `shift shift` to the palette in post-init.js and try
it in an editor, a terminal, and a tree.
**Model:** Opus — new input state machine across platform events and the router.

### 6. IntelliJ preset

Register `intellij` ("IntelliJ IDEA") in `@knot/keymaps`: Knot's bindings,
overridden and unbound where IntelliJ's default keymap (macOS keymap on
macOS) differs, including `shift shift` for Search Everywhere.

**Implementation context:** as checkpoint 3, in a sibling module of the VS Code
preset.

**Validation:** package unit tests per platform; the registered-command test
covers it.
**Review gate:** select IntelliJ IDEA with Select Keymap Preset and try the
overridden keys.
**Model:** Sonnet.
