# Disable packages from personal config

Status: checkpoint 1 implemented, awaiting review.

## Outcome

Personal config can stop any package, bundled or installed, from loading by
listing its name in the native `extensions.disabled` setting, usually from
`pre-init.js`:

```js
knot.settings.set("extensions.disabled", ["@knot/vim"]);
```

A disabled package shows in the startup report as not loaded with the cause
"disabled by extensions.disabled", and its dependents fail as they do after an
entitlement denial.

## Design

- `extensions.disabled` is a native `Strings` setting (default `[]`) next to
  the other native definitions. Startup reads its unscoped value once
  pre-init has finished and before installed discovery results are consented
  or loaded.
- Disabled packages join the existing `DependencyPlan::with_not_loaded` map,
  merged with the entitlement denials, so dependency failure and report
  entries reuse the current path.
- Disabled packages are left out of entitlement consent, as
  [the entitlement decision](../decisions/extension-host.md) already expects.
- Names that match no discovered package are ignored.
- Restart Extension re-reads the setting: a disabled package stays not loaded
  with the same cause. Writing the setting after startup has no other effect;
  there is no live unload.

## Exclusions

- No `knot.extensions` API or pre-init-only call.
- No UI for toggling packages, and no persistence beyond the config file that
  sets the value on every launch.

## Checkpoint 1: disabled setting at startup and restart ✅

Deliverables:

- The native setting and its description.
- A model policy function that, given discovered packages and the disabled
  names, returns the not-loaded causes and the packages still eligible for
  consent.
- Startup and Restart Extension honor it.
- Docs: `docs/settings.md` lists the setting; the startup paragraph of
  `docs/architecture/extension-host.md` mentions it; the entitlement
  paragraph of `docs/decisions/extension-host.md` names the setting instead of
  "a future pre-init API"; `docs/extension-api/settings.md` or the personal
  config section of `docs/extension-api/README.md` shows the pre-init example.

Validation:

- Model tests: disabled names become not-loaded causes, unknown names are
  ignored, disabled packages are excluded from consent candidates.
- Product startup test: pre-init disables a bundled package; it is reported
  not loaded, its commands are absent, and a package requiring it fails.
- Product test: Restart Extension on a disabled package returns not loaded.
- `just check`.

Review gate: a `post-init.js`/`pre-init.js` pair whose `Try:` commands show
the startup report with `@knot/vim` (or another bundled package) disabled.

**Implementation context**

- Setting: add an `EXTENSIONS_DISABLED` constant and definition in
  `crates/knot-model/src/settings.rs` (`native_definitions`, mirroring
  `FONT_FALLBACKS`); read it in the app with `settings::strings` as
  `src/app/picker.rs` does for `COMPLETION_STYLES`.
- Policy: `crates/knot-model/src/extensions/` next to `entitlements.rs`
  (`not_loaded`, `undecided`), which take plain package lists and return
  maps; mirror its tests.
- Startup: `start_installed_extensions_with_completion` and
  `consent_to_entitlements` in `src/app/extensions/host.rs`; filter the
  packages passed to consent and merge the disabled causes into the map given
  to `with_not_loaded`.
- Restart: `restart_package` and `restart_block` in the same file; check the
  disabled list before asking about entitlements.
- Tests: `src/app/product/tests/startup.rs` (pre-init fixtures already exist
  there) and the restart tests beside it.
