# D307 — System notifications

Status: 🚧 agreed, not started. Source: [roadmap](../roadmap.md), D307.
Current behavior: [notifications](../architecture/workbench-and-lifecycle.md#notifications),
[terminal](../architecture/terminal.md#program-status).

## Outcome

While Knot is not the active app, a program in a terminal that finishes, fails,
needs input, or asks for a notification reaches the system's notification
center. A click opens Knot on that terminal. Few notices qualify, so this stays
quiet.

## Design

- **Opt-in.** A notice goes to the system only if its raiser asks. Terminal
  notices do, as do a commit's result and a failed push, pull, or fetch. Config
  warnings and other failures don't.
- **Only while Knot is inactive**, meaning that no Knot window is active. With
  any Knot window active, notices behave as today.
- **A visible terminal counts as unseen while Knot is inactive**, so it raises
  the notice that only hidden tabs raise today. The notice becomes read when
  its window is activated with that tab shown.
- **No buttons.** A click activates the notice's window and marks the notice
  read. A terminal's notice also shows the terminal. A notice without a window,
  or whose window is gone, opens the most recently active window.
- **Withdrawn on return.** Activating any Knot window removes every system
  notification of this run; popups and the panel take over.
- **One setting**, `notifications.system`, a global boolean, on by default and
  independent of `notifications.popups`. macOS asks for permission at the first
  notification, not at launch.
- **gpui delivers.** Its `show_system_notification`,
  `dismiss_system_notification`, and `on_system_notification_response` cover
  the three platforms, so there is no new dependency.

The rules follow other apps. IntelliJ sends selected events, only while
inactive, behind one checkbox. Zed notifies for a visible thread when its window
is inactive, without buttons and through the same gpui API. VS Code focuses the
window and opens the session on a click.

## Boundaries

`knot-model` decides whether a notice qualifies and what a click means.
`src/app/notifications.rs` calls gpui. The notice store stays the only record:
the notification's tag names the notice, and a click looks it up there. The
activation caused by a click may arrive before the click itself, so withdrawing
must not discard what the click needs.

## Excluded

- Sounds, Dock badges, and bouncing.
- Buttons on notifications.
- Per-source or per-severity settings.
- A delay before notifying, as herdr has.
- Notifications for bells, OSC 9;4 progress, or commands typed in a shell
  (D039).
- Notifying about another Knot window while one is active.

## Risk

macOS delivers only from an app bundle, never `cargo run`, and nobody has
checked that the ad-hoc signature gets permission. Checkpoint 1 checks it. If it
fails, stop and discuss, since signing belongs to D035.

## Checkpoint 1 — Existing terminal notices reach the system

- `notifications.system` setting.
- The notice's opt-in with its optional click command, set by terminal notices.
- Delivery while inactive, click handling, and withdrawal on activation.
- The application identity, set at startup.

**Implementation context**

- `crates/knot-model/src/notifications.rs`: add `system: Option<SystemDelivery>`
  to `NoticeSpec` and `Notice`, where `SystemDelivery` holds an optional
  `StatusCommand` for the click. Put the qualifying rule and the title and body
  here; the title falls back to the source.
- `crates/knot-model/src/settings.rs`: define the setting beside
  `NOTIFICATIONS_POPUPS`. Also add it to `docs/settings.md` and
  `crates/knot-host/src/js/knot/settings.d.ts`.
- `src/app/notifications.rs`: post from `raise` when `cx.active_window()` is
  none, and keep the posted tags in a global. A tag holds a per-launch ID and
  the notice ID, so a click on a leftover from an earlier run only opens Knot.
- `src/app/product/launch.rs`, `run`: call `set_app_identity` with the bundle
  identifier of `packaging/macos/Info.plist`, and register the response handler.
- `src/app/product.rs`: withdraw in the activation observer of
  `observe_extension_host`; `raise_terminal_notice` opts in with
  `terminal.show`. Reuse `find_window`, `activate_window`, and the dispatch in
  `run_notice_action` (`src/app/product/notifications.rs`).

**Validation:** model tests for the rule and the text. Application tests in
`src/app/product/tests/notifications.rs` and `terminal.rs`, using gpui's
`delivered_system_notifications` and `simulate_system_notification_response`:
active and inactive, setting off, not opted in, click on a terminal, click after
withdrawal, closed window, stale tag. `just check`.

**Review gate:** build the bundle with `scripts/build-macos-app.sh` and open it.
In a terminal run `sleep 5; printf '\e]777;notify;Test;Hello\a'` and switch to
another app. Allow notifications, repeat, and click. Repeat once more and return
with Cmd+Tab: the notification is gone from the notification center.

**Model:** Opus. Activation order and the platform check need judgment.

## Checkpoint 2 — Visible terminals notify while Knot is inactive

- A blocked, done, or failed program, or a command terminal's end, raises its
  notice when the tab is hidden or Knot is inactive.
- Activating a window marks read the notices of the terminals it shows.

**Implementation context**

- `src/app/product.rs`: `raise_terminal_attention` holds the hidden-tab test.
  The activation observer marks notices read; `see_terminal_results` shows how
  to list the shown terminals.
- `crates/knot-model/src/notifications.rs`: find a terminal's notices by their
  click command, then use `mark_read`.
- Tab marks and "seen" results keep their current rules.
- Update the rationale in `docs/decisions/workbench-and-lifecycle.md#terminal`,
  which says that only a hidden tab raises notices.

**Validation:** extend `a_hidden_terminals_results_and_end_raise_notices` in
`src/app/product/tests/terminal.rs`: shown and active raises nothing, shown and
inactive raises and posts, returning marks it read, and returning with another
tab shown leaves it unread. `just check`.

**Review gate:** in the bundle, give Claude Code a task in a visible terminal
and switch app. A notification arrives when it finishes or asks, and back in
Knot no unread notice is left.

**Model:** Sonnet. A small change on tested seams.

## Checkpoint 3 — Extensions opt in

- `system?: boolean` in the options of `workbench.showNotice`, false by default.
  A click opens the window only.
- A commit's result and a failed push, pull, or fetch set it. Successful pushes
  stay messages, and so never reach the system.

**Implementation context**

- `NoticeArguments` and `show_notice` in
  `src/app/extensions/host/handlers/chrome.rs`; `showNotice` in
  `crates/knot-host/src/js/bootstrap/chrome.ts`; the options type in
  `crates/knot-host/src/js/knot/chrome.d.ts`; regenerate `operations.d.ts` the
  way the last argument changes did.
- `extensions/@knot/vcs/src/commit.ts`: the `notice` helper of `commit`, only
  for the result and not for the failed save before it.
- `extensions/@knot/git/src/operation.ts` and `remotes.ts`: an option on `fail`,
  set by the network command's failure only.
- `docs/extension-api/ui.md`, beside `notifications.popups`.

**Validation:** an extension API test beside
`extensions_raise_read_dismiss_and_clear_notices`, and package tests in
`commit.test.ts` and `remotes.test.ts` for which notices opt in. `just check`.

**Review gate:** in the bundle, commit in a repository whose `pre-commit` hook
runs `sleep 5`, switch app, and click the notification: Knot's window comes
forward.

**Model:** Sonnet. It follows existing API and package patterns.

## Completion

Move the lasting behavior into the notifications and terminal architecture
sections and the choices into `docs/decisions/`, then remove this plan and the
roadmap item.
