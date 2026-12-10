# Public launch

Status: 🚧 approved, not started. Groups the [roadmap](../roadmap.md) items
and the non-code work that stand between Knot and a first public release.

## Goal

Knot is ready to be announced publicly: someone who installs it out of
curiosity can open a real project and edit in it on the first day, learn how to
configure and extend it from the website, and find a place to report problems
and follow progress. There is no target date; the launch happens when this plan
is done.

## How this plan is executed

This plan is an index. Code items are roadmap items, each planned in its own
session with `brainstorm-plan` and executed with `implement-plan`; this file
never holds their design. Non-code steps are done directly. Mark progress here
with ✅ and 🚧, and remove this plan once every step is done.

## Scope

- **No language servers.** D067 is deferred to after the launch. The launch
  material says so up front and presents language servers as the next step,
  built as an extension on the public API. Word completion, cross-file search,
  and tree-sitter navigation cover the gap.
- **macOS only.** Linux and Windows are re-evaluated in the pre-launch
  checkpoint.
- **Programmability is the pitch.** Knot is presented as an editor for people
  who want to shape their tools, not as a replacement for VS Code.

## 1. Daily-driver gaps

- ✅ D022 — Editor autocompletion, with the bundled provider of words in open
  documents.
- ✅ D085 — Cross-file search.
- ✅ D236 — Symbols and outline from the syntax tree.
- D088 — VS Code keymap preset; the other presets are not needed for launch.
- D166 — Guided personal configuration.
- ✅ D061 — Start surface in the empty center.
- ✅ D237 — Performance pass ([report](../reports/performance.md)).

## 2. macOS distribution

- D035 — macOS distribution: signing, notarization, a stable channel beside
  the nightly one, and an update path.
- D238 — Crash and log capture for bug reports.

## 3. Website

- D168 — Website screenshots and documentation.
- A 60–90 second demo video showing Knot being programmed, linked from the
  landing page.
- D167 — Website blog and newsletter: a static blog with an RSS feed and a
  hosted newsletter signup.

## 4. Content

- Two or three seed posts on the blog before launch: the architecture, the
  extension model, and why native code never waits for JavaScript.
- The launch essay: what Knot is, why it exists, and what is missing,
  language servers first.
- One or two example third-party extensions in their own repositories. If
  installing them needs more than a copy into the extensions root, do the
  minimal git-link install from D101's plan.

## 5. Community and repository

- README for visitors, `CONTRIBUTING.md`, issue templates, and a set of
  labeled good first issues.
- Decide how contributions are accepted under GPLv3 (with or without a CLA).
- GitHub Discussions as the only community space; a chat server is
  reconsidered after launch.

## 6. Pre-launch checkpoint

- Re-evaluate shipping Linux (D190) and Windows (D188, D189) at launch, from
  how much work they need and how Knot behaves on them by then.
- A private beta with 10–20 people; fix what they hit in their first hour.
- Review gate: the user decides the launch is ready.
