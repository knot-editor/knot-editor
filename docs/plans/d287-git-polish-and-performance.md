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
- Showing the ref costs no fork of its own, and `status` stays one fork per
  refresh.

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
- **Ref from status.** `status --porcelain=v2 --branch` already prints the
  branch, its upstream, and ahead/behind, so the backend's `status` returns
  the ref with the files and the separate `ref` call leaves the contract.
  `@knot/vcs` keeps the ref in the status snapshot; the status bar, Changes
  header, commit panel, and file diff read it there. Every `status` runs with
  `--no-optional-locks`, so it never rewrites the index and wakes the
  metadata watch.

## Exclusions

Confirmation before push, per-repository Git configuration (untracked
cache, fsmonitor), and changing the settings scope model.

## Checkpoints

### 1. ✅ Editor member options as settings

Done: `gutter` and `rulers` are gone from `CompositeEditor`. Extension editor
members resolve `editor.gutter`, `editor.rulers`, and `editor.renderWhitespace`
in the scope of the view that holds them; `openZone` and `openPopover` take an
optional `view` for theirs (the baseline peek uses `vcs.baselinePeek`). See
[settings](../settings.md) and
[editor and languages](../architecture/editor-and-languages.md).

### 2. ✅ Clickable text in controls labels

Done: a controls label piece takes `command`, `arguments`, and `options`; it
draws as a link, runs the command on a click, and with `options` opens the
same choice list as a dropdown. The commit header's repository name uses it.
See [extension UI](../extension-api/ui.md).

### 3. ✅ Output without whitespace marks, and a toggle

Done: the output view writes `editor.renderWhitespace = none` in its scope,
and `vcs.toggleOutput` shows and hides it from the Changes toolbar. The button
does not yet show pressed while the output is visible (checkpoint 6). See
[version control](../architecture/version-control.md).

### 4. ✅ Push shows what it sends

Done: push writes the outgoing commits and their stat to the output before it
runs, and the notice names the commit count; with nothing outgoing it says so
and does not push. Approving the commits before the push is D293. See
[version control](../architecture/version-control.md).

### 5. 🚧 Count forks from the logs

Log every `git` fork (arguments, duration, cwd) from `git()` and `gitWhile()`
in `extensions/@knot/git/src/git.ts` to the output under the debug setting,
and a per-action tally. Suspects to read in the logs: `status` on every
refresh, up to four processes per `baseline` (`baseline.ts`), `headPath`
re-running `status`, and the working-tree watch's `statusChanged` rate.
Validation: test that a fork is logged with its duration.
Review gate: **the user runs it on the work repository** and we read the
numbers together, then add a checkpoint for the fixes.
**Model:** Sonnet.

### 6. The ref from the status fork

Add `--branch` and `--no-optional-locks` to `status`, parse the ref from its
header lines (a detached HEAD shows the short ID; a branch with no commit
keeps its name), return it from the backend's `status`, and drop the `ref`
call from the contract. The four ref readers in `@knot/vcs` read the status
snapshot instead. Update `docs/reports/git-forks.md` with the new counts.
Validation: parser tests for branch, detached, unborn, and diverged headers;
vcs tests that the ref follows the snapshot.
Review gate: with `vcs.debug`, open the repository and edit a file from
outside: no `symbolic-ref` or `rev-list`, one `status` per refresh.
**Model:** Sonnet.

### 7. Toolbar button pressed while its view is shown

The extension API cannot read a view's visibility, so the output button never
draws pressed. Add a native, per-window `toggled` that follows a view: a
toolbar action takes `toggled: { view: "<view id>" }` and paints pressed while
that view is shown in the window, with no extension round trip. The output
button uses it.
Validation: native test that the button follows show and hide; vcs test for the
toolbar declaration.
Review gate: the button is lit when the output is visible, and not when hidden.
**Model:** Sonnet.
