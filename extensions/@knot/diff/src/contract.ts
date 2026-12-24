// What `@knot/diff` serves to packages that show a comparison. A caller
// imports this module from "@knot/diff" and lists `@knot/diff` in its
// manifest's `requires`. This module is pure schema code, so it imports only
// "knot/contract".
import { defineContract, s } from "knot/contract";

/** A read-only text, such as a version control baseline. */
const snapshot = s.object({ label: s.string(), text: s.string(), language: s.optional(s.string()) });

/** An open document, which the tab edits live. */
const document = s.object({ label: s.string(), document: s.string() });

/** A toolbar button of the tab: `command` runs with the tab as its target. */
const action = s.object({
  label: s.string(),
  icon: s.string(),
  command: s.string(),
  arguments: s.optional(s.json()),
  /** Draws the button pressed or unpressed; absent for a plain button. */
  toggled: s.optional(s.boolean()),
  /** `end` puts the button at the right, among the switches of how the diff is shown. */
  placement: s.optional(s.enum(["start", "end"])),
});

/** Where Next or Previous Difference goes past the last or first hunk: `command` runs to open the diff `label` names. */
const step = s.object({ label: s.string(), command: s.string(), arguments: s.optional(s.json()) });

/** The diffs around this one. A missing one means this diff is the first or last. */
const steps = s.object({ previous: s.optional(step), next: s.optional(step) });

/** The hunk the caret is placed at. */
const start = s.enum(["firstHunk", "lastHunk"]);

/** Served by `@knot/diff`. */
export const diffs = defineContract("diff", {
  /**
   * Opens a tab comparing the original with the modified side and returns its
   * ID. The tab is titled `title` (the two labels when absent) and its
   * tooltip lists `path` and the labels. Each side's label heads its editor. A document side is editable and a snapshot side read-only. `line` is
   * the 0-based line of the modified side the caret starts at. With `preview`
   * the tab is the pane's preview, which the next preview replaces; the
   * replacement closes the diff as closing its tab does. With `focus` false
   * the focus stays where it was. `staged` is a text
   * between the sides, such as a version control index: the hunks whose lines
   * the modified side already has as in `staged` are drawn dimmer.
   * `actions` are buttons the toolbar adds after its own, such as file-level
   * actions of the opener. With `steps`, Next and Previous Difference stop at
   * the ends, and a second press runs the step; without, they wrap. `start`
   * places the caret at a hunk instead of `line`.
   */
  open: s.fn(
    s.object({
      original: s.union([snapshot, document]),
      modified: s.union([snapshot, document]),
      title: s.optional(s.string()),
      path: s.optional(s.string()),
      line: s.optional(s.int()),
      preview: s.optional(s.boolean()),
      focus: s.optional(s.boolean()),
      staged: s.optional(s.string()),
      actions: s.optional(s.array(action)),
      steps: s.optional(steps),
      start: s.optional(start),
    }),
    s.string(),
  ),
  /** Replaces the toolbar buttons the opener supplied. */
  setActions: s.fn(s.object({ id: s.string(), actions: s.array(action) }), s.void()),
  /** Replaces the steps the opener supplied; without `steps` the diff wraps. */
  setSteps: s.fn(s.object({ id: s.string(), steps: s.optional(steps) }), s.void()),
  /**
   * Replaces the text of a snapshot side, for example with a new baseline, or
   * the `staged` text. A document side or a closed diff rejects it. `label`
   * renames the side; the `staged` text has none. `refold` hides the unchanged
   * runs afresh after the next comparison when the tab hides any.
   */
  setText: s.fn(
    s.object({
      id: s.string(),
      side: s.enum(["original", "modified", "staged"]),
      text: s.string(),
      label: s.optional(s.string()),
      refold: s.optional(s.boolean()),
    }),
    s.void(),
  ),
  /** Makes a preview diff a regular tab; a regular one stays as it is. */
  keep: s.fn(s.string(), s.void()),
  /** Shows the diff's tab and focuses it, unless `focus` is false. `start` moves the caret of both sides to a hunk. */
  activate: s.fn(
    s.object({ id: s.string(), focus: s.optional(s.boolean()), start: s.optional(start) }),
    s.void(),
  ),
  /** Closes the diff's tab; one already closed is ignored. */
  close: s.fn(s.string(), s.void()),
});
