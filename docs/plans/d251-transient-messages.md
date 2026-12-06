# D251 — Transient messages

Source: [roadmap D251](../roadmap.md). Related:
[notifications](../architecture/workbench-and-lifecycle.md#notifications),
[status bar](../architecture/workbench-and-lifecycle.md#status-bar),
[failure notices](../decisions/platform.md#product-window-chrome-and-failure-notices).

## Outcome

A command's outcome, such as "Nothing to stage." or "Pushed main.", shows as a
short message in the window where the command ran and goes away on its own.
It leaves nothing in the Notifications panel. Notices remain for what the user
should be able to find later, and transient notices go away.

## Design

- **One message per window.** A new message replaces the current one. It
  hides after `messages.timeout` seconds. A message has no severity, title,
  actions, history, or stacking, like Emacs's echo area and VS Code's status
  bar message. A command produces one outcome, so an older message is stale
  once a newer one arrives.
- **API.** `workbench.showMessage(text, { target? })`. `target` is a
  `WindowTarget`, and the active window when omitted; an unknown target
  rejects like `showNotice`. Lifecycle teardown leaves a shown message to
  time out.
- **Placement.** The `messages.placement` setting:
  - `statusBar` (the default): a slot on the left of the status bar, after
    the left items (such as Vim's mode), truncated to fit. Nothing shows when
    the status bar is hidden.
  - `editor`: a pill at the bottom of the center card, over the editor.
  - `off`: messages never show.
- **Ownership.** The window owns its current message, with the timeout task
  revalidated by message generation, as popup timers are by notice ID. A small
  `knot-model` type holds the message and generation, so replacement and
  expiry are plain tests.
- **Notices lose `transient`.** The flag, its read-on-raise rule, and the test
  host's copy go away; every transient caller becomes a message.
- **Successes.** Every success that `@knot/git` and `@knot/vcs` confirm today
  (stage, commit, branch switch, delete, merge, stash, fetch, pull, push)
  becomes a message, and `vcs.successNotices` goes away: `messages.placement:
  off` covers it. The set is trimmed after real use.

Excluded: severities, actions, queueing, and showing several messages at once.

## Checkpoints

### 1. Messages in the status bar ✅

Done: the message model, per-window state with its timeout, the status bar
slot, `workbench.showMessage`, and the two settings, documented in
[Messages](../architecture/workbench-and-lifecycle.md#messages) and
[`docs/settings.md`](../settings.md). `editor` placement falls back to
`statusBar` until checkpoint 2. With no `target`, a message goes to the most
recently activated window.

### 2. Editor placement

Deliverables: `messages.placement: editor` paints the message as a pill at the
bottom of the center card, over the editor, independent of the status bar.

Validation: product tests that `editor` paints the pill and not the slot, with
the status bar shown and hidden, and that a placement change moves a shown
message.

Review gate: `just check`; switch `messages.placement` in settings with a
message showing.

**Implementation context:** the center card's render in
`src/app/product/render.rs`; mirror `render_notices` for an overlay painted
over the workbench, and use `notification.*` color keys
([semantic UI](../architecture/semantic-ui.md)) unless a `message.*` key is
needed.

### 3. Callers move to messages; notices lose `transient`

Deliverables: every `transient: true` notice in `extensions/@knot/*` becomes
`showMessage` (diff, git, vcs, vim); `@knot/git`'s `confirm` and `nothing` and
`@knot/vcs`'s commit success use messages; `vcs.successNotices` is removed;
`transient` is removed from notices end to end.

Validation: existing package tests updated to assert messages instead of
notices; the `vcs.successNotices` test in
`crates/knot-ext-vcs/tests/vcs/branches.rs` is removed; notification store
tests lose the transient case.

Review gate: `just check`; in the app, Stage on a clean file, Compare with
Saved on a saved file, and a push show a message and nothing in the
Notifications panel.

**Implementation context:**
- Callers: `extensions/@knot/git/src/operation.ts`,
  `extensions/@knot/vcs/src/{commit,changes,extension}.ts`,
  `extensions/@knot/diff/src/extension.ts`, `extensions/@knot/vim/src/normal.ts`.
- `transient`: `crates/knot-model/src/notifications.rs`,
  `src/app/notifications.rs`, `show_notice` in
  `src/app/extensions/host/handlers.rs`, `NoticeOptions` in `knot.d.ts`, the
  test host, and `scripts/extensions/testing/notices.test.ts`.
- Docs: the transient notice paragraph in
  `docs/architecture/workbench-and-lifecycle.md#notifications` and
  `docs/extension-api/ui.md`; `docs/settings.md`; record the choice in
  `docs/decisions/platform.md` (failure notices section) and its index entry.
