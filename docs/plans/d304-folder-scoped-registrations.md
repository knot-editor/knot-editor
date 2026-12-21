# D304 — Folder-scoped registrations

Status: 🚧 approved, not started. Source: [roadmap D304](../roadmap.md).
Builds on the [folder configuration](../architecture/extension-host.md#folder-configuration) lifecycle.

## Outcome

What a folder's `.knot/init.js` registers applies only where that folder is
open. Its commands, key bindings, menu items, status bar items, window-title
parts and tool windows show and run only in windows that hold the root. Its
completion and paste providers, resource decorations, languages and language
defaults apply only to documents and files under the root. The config cannot
opt out.

## Design

- **Owner scope.** `knot-model` holds one map from lifecycle to folder root,
  filled when the host admits a folder config lifecycle and cleared with it.
  It gives two rules. An owner is visible in a window when it has no root or
  the window holds that exact root. An owner applies to a resource when it has
  no root or the resource is the root or below it. Registries keep their
  entries unchanged; each read path that has a window or a resource filters
  owners through the rule. No registration carries its own scope, so nothing
  can be left out or removed.
- **Window scope:**
  - commands: palette, availability and dispatch, so running one by name
    elsewhere is rejected;
  - key bindings and menu items;
  - status bar items and window-title parts;
  - tool windows and composite view kinds.
- **Resource scope:**
  - Knot's completion and paste contracts;
  - resource decorations;
  - language definitions and associations in document detection;
  - language defaults in settings resolution.
- **Global:**
  - themes, icon definitions, keymap presets and settings definitions;
  - application observers;
  - providers of package contracts, whose calls carry no resource Knot knows.
- **Live roots.** Windows share one lifecycle per root, so visibility changes
  with a window's roots and not with the lifecycle. A window that drops the
  root closes the folder config's views it shows, as if their lifecycle had
  ended, and stops showing its other contributions.
- Personal config and packages have no root and are unaffected.

## Exclusions

- Scoping package-contract providers.
- A public API to scope a package's registrations.
- Per-window lifecycles.

## Checkpoints

### 1. Owner scope and commands 🚧

Deliverables:
- The owner-scope map and its two rules in `knot-model`, kept by the host.
- Window roots in the condition scope, and the window rule applied to command
  availability, which covers the palette, dispatch, key bindings and menu
  items.

Validation:
- Model tests for both rules: exact root, parent and child roots, and an owner
  with no root.
- Product tests with two windows on different roots: palette, a key binding
  that falls through, a menu item, and invocation by name rejected in the
  other window.
- A window that adds the root gains the command.

Review gate: `just check`; two windows, a folder with a `.knot/init.js` and another
one; Folder Fixture: Hello in the fixture's palette only.

**Implementation context:**
- New owner-scope type in `crates/knot-model/src/folder_config.rs`, held as an
  application global.
- Updated in `host/folder_configs.rs` (`start_folder_lifecycle`,
  `remove_folder_config_lifecycle`).
- `ContextScope` in `crates/knot-model/src/commands/condition.rs` gains the
  window's roots and the command's owner check. The catalog in
  `commands/catalog.rs` knows each definition's owner.
- Scopes are built in `context_scope` in `src/app/product.rs` and in
  `src/app/product/key_routing.rs`. They are checked at the palette filter in
  `product.rs`, the palette listing in `host/handlers.rs`, and
  `src/app/commands/dispatch.rs`.
- Menu entries in `crates/knot-model/src/menus.rs` (`groups`, `entries`) take
  the window's roots.

**Model:** Opus. A new cross-registry invariant over command availability.

### 2. Window surfaces

Deliverables:
- Status bar items, window-title parts, tool windows and composite kinds
  follow the window rule.
- A window that drops the root closes the folder config's tool windows and
  composite tabs it shows.

Validation:
- Product tests with two windows: status bar item, title prefix, tool window
  stripe.
- Dropping the root closes an open tool window and a composite tab, and the
  lifecycle stays loaded for the other window.

Review gate: `just check`; a fixture `init.js` adding a status bar item and a
tool window, seen in one window only, and gone when that window removes the
root.

**Implementation context:**
- Model reads: `items` and `toolbar_items` in
  `crates/knot-model/src/status_bar.rs`, and `prefix` and `accent` in
  `crates/knot-model/src/window_title.rs`, filtered by owner.
- App reads: rendered in `src/app/product/render.rs`.
- Tool views come from `view_definitions` in `src/app/extensions/host.rs` and
  `src/app/extensions/semantics.rs`.
- Closing on root loss hooks into `replace_workspace_roots` in
  `src/app/product/tools.rs`, mirroring `remove_view_kind` and
  `release_composites_of` in the host.

**Model:** Sonnet.

### 3. Resource-scoped providers and decorations

Deliverables: completion and paste providers and resource decorations follow
the resource rule.

Validation:
- Product tests: a folder config's completion provider answers in a document
  under its root and not in one outside.
- Its paste provider applies the same way.
- Its decoration on a file outside the root is ignored.

Review gate: `just check`; a fixture `init.js` serving completion, used in
files inside and outside the root.

**Implementation context:**
- Providers: `completion_providers` and `paste_provider_call` in
  `src/app/extensions/host.rs` filter by the document's URI.
- Decorations: `lookup` in `crates/knot-model/src/resource_decorations.rs`.

**Model:** Sonnet.

### 4. Resource-scoped languages

Deliverables: language definitions and associations in document detection,
and language defaults in settings resolution, follow the resource rule.

Validation: product tests where a folder config's association and its
language defaults apply to a document below the root and not to one outside.

Review gate: `just check`; a fixture `init.js` associating an extension with
a language, opened inside and outside the root.

**Implementation context:**
- Detection: `detect_document` in `src/app/languages.rs` and the registry in
  `crates/knot-model/src/languages.rs`.
- Language defaults: resolution by document scope in
  `crates/knot-model/src/settings.rs`.

**Model:** Sonnet.

### 5. Documentation

Deliverables:
- The owner scope in `docs/architecture/extension-host.md`, next to the folder
  configuration lifecycle.
- The decision and its index line.
- The extension API note on what a folder config's registrations reach.
- Removal of D304 and of this plan.

Validation: none beyond `just check`.
Review gate: the docs read against the shipped behavior.
**Implementation context:** follow `.agents/skills/review-docs/SKILL.md` and
`docs/README.md`.
**Model:** Sonnet.
