# D287 — Git polish and performance

Status: 🚧 in progress. Source: [roadmap D287](../roadmap.md).

## Outcome

- Clicking the bold repository name in the Commit section of the Changes tool
  chooses the repository, like the button on its right.
- The Version Control output never marks trailing whitespace, and its toolbar
  button shows and hides it.
- Push says what it sends.
- We know how many `git` processes Knot forks per action on a huge repository
  (where `git status` takes about 3s), from its own logs.

## Design

- **Editor member options become settings.** The `gutter` and `rulers` options
  of an extension editor member are dropped. The member resolves settings in
  the scope of the view that holds it (the scope's `view` fact already accepts
  a contributed view ID), and packages write scoped values: `editor.rulers`
  exists, `editor.renderWhitespace` exists, and a new boolean `editor.gutter`
  (default true) covers the gutter. Documents keep their gutter; the setting
  applies to extension editor members only. `follow`, `frame`, and
  `placeholder` stay: they are behavior of the member, not user preferences.
- **Clickable text.** A text piece of a controls label gains an optional
  `command` (with `arguments`), painted as a link; a click runs it with the
  composite as target, as a button does. The repository name uses it with
  `vcs.commit.chooseRepository`, which then offers the same choice as the
  dropdown.
- **Toggle.** A `vcs.toggleOutput` command calls `view.toggle` of the output
  view; menus and the toolbar use it in place of Show Version Control Output,
  which stays as a command.
- **Push preview.** Before pushing, list the outgoing commits
  (`git log --oneline @{u}..HEAD`, or the commits of `HEAD` not on the chosen
  remote on a first push) and their `--stat` in the Version Control output,
  then push without a confirmation prompt. The notice names the commit count.
- **Forks.** Measure before fixing: the git package logs each `git` it runs
  (arguments, duration, working directory) in the Version Control output
  under the existing debug setting, with a per-action count. Fixes come from
  the numbers, in a later checkpoint.

## Exclusions

Confirmation before push, any fix to git performance (decided after
checkpoint 5), and changing the settings scope model.

## Checkpoints

### 1. 🚧 Editor member options as settings

Deliver `editor.gutter`, drop `gutter` and `rulers` from `CompositeEditor`,
resolve extension editor members in their view's scope, and migrate every use
(vim marks, search results, the Version Control output, the commit message,
the baseline peek). Docs: `editor-and-languages.md` gutter and rulers
paragraphs, `knot.d.ts`.

**Decision:** the baseline peek (a zone) has no view ID, so `openZone` and
`openPopover` take an optional `view` that scopes their editors; vcs uses
`vcs.baselinePeek`.

**Implementation context:** `src/app/view_layout.rs:790-816` calls
`set_show_gutter` and `set_rulers`; replace with scope resolution in
`src/app/editor/view.rs` (`rulers` field, `shows_gutter`, `src/app/settings.rs`
`editor_rulers` as the pattern); define the setting beside
`editor.lineNumbers` in `crates/knot-model/src/settings.rs`; packages:
`extensions/@knot/{vim/src/marks.ts,search/src/resultsTab.ts,vcs/src/output.ts,vcs/src/commit.ts,vcs/src/extension.ts:599}` write scoped values with
`settings.set(..., { view })`. Check which view ID the inline baseline peek
resolves with; if it has none, ask before inventing one.
Validation: unit tests for resolution in a view scope; the existing
`editor/tests/rulers.rs` moves to settings.
Review gate: Search results, Vim marks, the commit message, and the output
look as before.
**Model:** Sonnet.

### 2. Clickable text in controls labels

Deliver the `command` on text pieces (host protocol, `knot.d.ts`, native
painting and click, docs in `semantic-ui.md`) and use it for the repository
name in `vcs/src/commit.ts` `headerOf`.

**Implementation context:** `CompositeControlLabel` and `TextPiece` in
`crates/knot-host/src/js/knot.d.ts`; mirror the button's command dispatch in
the composite controls view under `src/app/`; `headerOf` at
`extensions/@knot/vcs/src/commit.ts:176`, `chooseRepository` at `:381`.
Validation: protocol round trip, click runs the command with the composite
target, vcs test that the name's command is `CHOOSE_REPOSITORY`.
Review gate: click the name in a multi-repository window.
**Model:** Sonnet.

### 3. Output without whitespace marks, and a toggle

Write `editor.renderWhitespace = none` scoped to the output view
(`vcs/src/output.ts`), add `vcs.toggleOutput`, and use it where
`SHOW_OUTPUT` is used for the toolbar and menu (`vcs/src/commit.ts:270`).
Validation: vcs tests for the scoped value and for toggling open and closed.
Review gate: the button shows, then hides, the output; a trailing space in a
logged line shows no mark.
**Model:** Sonnet.

### 4. Push shows what it sends

In `extensions/@knot/git/src/remotes.ts` `push`, write the outgoing commits
and stat to the output through `gitLogged` before the push, for both the
upstream and first-push paths, and put the commit count in the notice.
Validation: git package tests over a temporary repository with a remote:
output holds the commits; nothing outgoing says so.
Review gate: push from the app.
**Model:** Sonnet.

### 5. Count forks from the logs

Log every `git` fork (arguments, duration, cwd) from `git()` and `gitWhile()`
in `extensions/@knot/git/src/git.ts` to the output under the debug setting,
and a per-action tally. Suspects to read in the logs: `status` on every
refresh, up to four processes per `baseline` (`baseline.ts`), `headPath`
re-running `status`, and the working-tree watch's `statusChanged` rate.
Validation: test that a fork is logged with its duration.
Review gate: **the user runs it on the work repository** and we read the
numbers together, then add a checkpoint for the fixes.
**Model:** Sonnet.
