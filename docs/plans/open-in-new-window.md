# Open projects and folders in a new window by default

User-visible outcome: opening a project or folder keeps the current window
as it is and shows the project or folder in a new window, unless the user
opts into replacing. A rootless (empty) window is still reused in place.

## Agreed design

- New Global boolean setting `projects.openInNewWindow`, owned by
  `@knot/projects`, default `true`.
- Projects picker (`extensions/@knot/projects/src/commands.ts`): Enter
  follows the setting (new window when true, replace when false); the
  alternate accept (Cmd+Enter) does the opposite. The explicit row actions
  "Open in This Window" / "Open in New Window" always do what they say.
  Picking a project that already has a window still focuses it instead of
  opening a duplicate.
- Folder opens follow the same setting: the picker's "Open Folder…" row
  (`openFolder` in `commands.ts`) and explorer's Open Folder command
  (`extensions/@knot/explorer/src/commands.ts`, which reads the shared
  setting — precedent: `chrome` reads `editor.*`, `themes` reads `theme.*`).
  New-window folder opens use `windows.open({ roots })`; tracking remembers
  the folder as an unnamed project as today.
- Rootless window reuse: when the origin window has no roots (or only an
  untouched untitled document, per `isReusable` in `layout.ts`), open in
  place even when the setting says new window. No `workspaces.openFolder`
  API change — it keeps its replace contract; the call sites branch.
- Out of scope: CLI/`knot <folder>` launch behavior, start-surface rows
  (they route through `projects.open`), `workspaces.openFolder` contract.

## Checkpoint 1 — Setting + picker flip 🚧

**Implementation context:** `extensions/@knot/projects/src/prune.ts`
(`defineSettings`, `REMEMBERED_LIMIT` pattern — or a new `settings.ts` if
the second key makes `prune.ts` the wrong home); `commands.ts`
`openProjects` (lines ~245-260: `picked.alternate`, `bound`, `origin:
"keep"`); `switch.ts` `SwitchOptions`. Mirror the existing package-test
style in `extensions/@knot/projects/test/commands.test.ts` + `support.ts`.

Deliverables: setting defined with description; Enter/Cmd+Enter follow it;
row actions unchanged; already-open project focuses; package tests cover
setting true/false × Enter/alternate.

Review gate: run the `@knot/projects` package tests. Try: the package's
test command with the picker selecting a recent project under each setting
value.

**Model:** Sonnet — small, well-tested seam.

## Checkpoint 2 — Folder opens honor the setting

**Implementation context:** `openFolder` in `projects/commands.ts:273`
(`workspaces.pickFolder` + `workspaces.openFolder` → branch to
`windows.open({ roots: [uri] })` when set, reusing a rootless origin in
place); `explorer/commands.ts:49` `openFolder` (same branch; reads
`projects.openInNewWindow` through the shared settings store). Reuse check
mirrors `isReusable` (`projects/layout.ts:124`) — rootless or single clean
empty untitled document opens in place.

Deliverables: both folder paths open a new window when set (in place for
reusable origins); tests in both packages.

Review gate: run `@knot/projects` and `@knot/explorer` package tests. Try:
Open Folder… from the picker and from the explorer, with a rooted and a
rootless origin, under each setting value.

**Model:** Sonnet — same shape as checkpoint 1.

## Checkpoint 3 — Docs + check

Deliverables: `docs/settings.md` gets the `projects.openInNewWindow` row
(Global scope, `@knot/projects` owner); the picker paragraph in
`docs/architecture/workbench-and-lifecycle.md` (~line 590: "Selecting a
project suspends…") updated to the new default; explorer command
description ("Choose a folder to show in this window") adjusted if its
behavior is now setting-dependent.

Review gate: `just check` clean (per repo rules, before reporting done).

**Model:** Sonnet — docs only.

## Decisions deferred

- Whether the alternate accept key needs a visible hint change in the picker
  (currently "→" hint only). Default: no change.
- Whether CLI folder launch should also default to a new window. Default:
  out of scope.
