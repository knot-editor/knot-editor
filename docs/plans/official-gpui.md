# Official gpui, without gpui-component

Source task: gpui now lives in its own repository
(<https://github.com/zed-industries/gpui>), published on crates.io as `gpui`
and `gpui_platform` 0.3.0. Move Knot onto it and drop gpui-component.

Depends on: [git-ui-polish 5b](git-ui-polish.md#5b-one-design-system-for-native-views).
The native widgets here are built on its tokens.

## Outcome

Knot builds on the official `gpui` and `gpui_platform` crates. It has no
dependency on `gpui-pre`, gpui-component, or gpui-kit-assets. Tooltips,
buttons, checkboxes, icons, and the context menu look and behave as they do
today.

## Findings (2026-12-12)

- The official gpui is the core only: it has no widgets. Its element
  `.tooltip()` hook (already used today) is all it offers in that area.
- gpui-component 0.13 still pins `gpui-pre =0.3.16`, so it can't move first.
- What Knot uses from gpui-component: `Tooltip` (12 sites), `ElementExt::on_prepaint`
  (4 files), `Button` and `Checkbox` (`view_controls.rs`), `Icon`, plus the
  gpui-kit-assets glyphs, `PopupMenu` (`context_menu.rs`, `product/stripes.rs`),
  and the theme and key-binding bridge in `components.rs`.

## Design

- Each widget becomes Knot-owned code in `src/app`, styled only through
  the 5b tokens and theme keys. There is no generic component library: Knot
  builds what it uses and nothing else.
- Widgets are replaced one at a time, in order of rising risk. The crate
  is dropped once nothing uses it, and gpui is swapped last, so each
  upgrade-time break comes from gpui alone.
- Icons: vendor only the Lucide SVGs Knot uses (ISC license) into Knot's
  own asset source.
- The native menu routes its keys (arrows, Enter, Escape) through the
  keymap's existing `Focus::Popup` layer. That retires the restore of
  gpui-component's bindings.

Exclusions: new widgets or visual changes beyond matching today's look;
gpui's optional `[patch.crates-io]` forks unless the upgrade needs one.

Deferred: whether to depend on gpui via crates.io or a git revision. Use
crates.io unless CP6 finds a fix only available on `main`.

## Checkpoints

### CP1 — Native tooltip and prepaint hook

Deliverables: a Knot tooltip view replaces `gpui_component::tooltip::Tooltip`
at all its sites, and a Knot `on_prepaint` element extension replaces
`gpui_component::ElementExt`.

Validation: existing view tests stay green; a test that a hovered element
with a tooltip shows its text.

Review gate: `just check`; hover a tree action, a picker row, a tab-stripe
button, and an editor bar item.

**Implementation context:** sites from `rg 'Tooltip::new|ElementExt'
src` (`tree_view.rs`, `picker.rs`, `product/render.rs`,
`product/stripes.rs`, `editor/{bars,paint,breadcrumbs}.rs`,
`view_layout.rs`, `view_controls.rs`, `product/dropdown.rs`); new
`src/app/tooltip.rs`. Mirror the popup tokens from 5b.

**Model:** Sonnet.

### CP2 — Native button and checkbox

Deliverables: `view_controls.rs` renders buttons (the primary one included,
disabled faded) and checkboxes with Knot elements. Click, disabled state,
tooltip, and the debug selectors tests use all stay the same.

Validation: the existing `view_controls` tests stay green.

Review gate: `just check`; the commit panel (primary button, amend
checkbox) and any package view using controls.

**Implementation context:** `src/app/view_controls.rs`;
`button.primary.*` theme keys; 5b control tokens.

**Model:** Sonnet.

### CP3 — Native icon element, own glyphs

Deliverables: `AppIcon` paints tinted icons without `gpui_component::Icon`.
The glyphs Knot references come from vendored SVGs under Knot's assets,
and gpui-kit-assets is removed.

Validation: `icons/tests.rs`: the asset source serves every glyph a native
icon name maps to, and a tinted icon renders.

Review gate: `just check`; the icons in trees, tabs, the gutter, and tool
windows (no question marks).

**Implementation context:** `src/app/icons.rs`, `src/app/icons/tests.rs`,
`src/app/mod.rs` (`with_assets`), `NATIVE_ICONS` in
`crates/knot-model/src/icons.rs`, root `Cargo.toml`.

**Model:** Sonnet.

### CP4a — Native popup menu, on the stripes menu

Deliverables: a Knot popup menu entity. It has rows (icon, label, key caps,
disabled, busy), separators between groups, hover and keyboard selection,
activation, dismissal on Escape, a click outside, or blur, and window-edge
snapping. Menu keys are bound in the keymap's popup layer. Only the stripes
menu uses it; `ContextMenu` stays on `PopupMenu`.

Validation: tests for selection movement (skipping disabled rows),
activation, dismissal, and blur.

Review gate: `just check`; open a stripe menu, then navigate it with the
mouse and the keys, activate, and dismiss.

**Implementation context:** new `src/app/popup_menu.rs`,
`src/app/product/stripes.rs`, `Focus::Popup` key routing in the window's
key handling; reuse `MenuRow`'s rendering from `src/app/context_menu.rs`.

**Model:** Opus. Focus, blur, and key-routing lifecycle.

### CP4b — Context menus on the native menu

Deliverables: `ContextMenu` and every owner use the CP4a menu. The keymap
rebuild no longer restores gpui-component's bindings.

Validation: existing context-menu tests stay green.

Review gate: `just check`; open a tree, a tab, and an editor context menu,
then navigate, activate, and dismiss.

**Implementation context:** `src/app/context_menu.rs` (`MenuRow`,
`ContextMenu`) and its callers; `components::key_bindings` and its
caller in the keymap rebuild; `docs/architecture/commands.md` (context
menu section).

**Model:** Sonnet.

### CP5 — Drop gpui-component

Deliverables: `src/app/components.rs` (theme bridge, binding restore, and
`drift` test hook) is removed, along with the gpui-component dependency
and its test-support feature. Docs describe the native widgets, and
the platform decision is rewritten.

Validation: `just check`; `cargo tree` shows no gpui-component crate.

Review gate: `just check`; switch theme light/dark with a menu and a
tooltip open.

**Implementation context:** root `Cargo.toml`, `src/app/components.rs`
and its callers (`init`, `apply_theme`, `key_bindings`);
`docs/decisions/platform.md#gpui-snapshots-and-gpui-component`,
`docs/decisions/semantic-ui.md`, `docs/architecture/semantic-ui.md`,
`docs/architecture/commands.md`.

**Model:** Sonnet.

### CP6a — Swap gpui-pre for official gpui

Deliverables: `gpui`/`gpui_platform` 0.3.0 from crates.io replace
`gpui-pre`/`gpui-pre-platform`; API drift is fixed; the dev-profile override
is renamed.

Validation: `just check`; full suite green.

Review gate: `just check`; a manual pass of typing, scrolling, the terminal,
the web view, menus, and window open/close.

**Implementation context:** root `Cargo.toml` (`[workspace.dependencies]`,
`[profile.dev.package.gpui-pre]`), `crates/*/Cargo.toml` test-support
features, `crates/knot-app` (platform crate).

**Model:** Opus. Upstream drift across every view, plus focus and presentation behavior.

### CP6b — Measure and record

Deliverables: the suite time and release binary size, measured against the
platform decision's numbers and recorded there. D274's presentation delay is
re-checked, and the roadmap item is updated or closed.

Validation: none beyond the measurements.

Review gate: the recorded numbers and D274's status.

**Implementation context:** `docs/decisions/platform.md`,
`docs/roadmap.md` D274, `docs/reports/performance.md` (typing-latency
method).

**Model:** Sonnet.
