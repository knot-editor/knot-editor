// What `@knot/tasks` offers config code: defining tasks. Config imports it with
// `import { tasks } from "@knot/tasks"` and calls `tasks.client()`. This module is pure
// schema code, so it imports only "knot/contract".
import { defineContract, s } from "knot/contract";

/** What a task's functions are given: where the command was run from. */
export const context = s.object({
  /** The active document's URI, or null without one. */
  uri: s.nullable(s.string()),
  /** The caret's 0-based line in it, or null without an editor. */
  line: s.nullable(s.int()),
  /** The workspace root holding the document, else the window's first root. */
  root: s.nullable(s.string()),
  /** The window's identity. */
  window: s.string(),
});

const program = s.object({ program: s.string(), args: s.optional(s.array(s.string())) });
const command = s.union([s.string(), program]);
const env = s.record(s.nullable(s.string()));

/** Named tasks. */
export const tasks = defineContract("tasks", {
  /** Defines a task; disposing the result removes it. */
  define: s.fn(
    s.object({
      label: s.string(),
      /** A shell line, a program with arguments, or a function of the context returning either. */
      command: s.union([command, s.callback(context, command)]),
      /** A directory URI; the context's root when omitted. */
      cwd: s.optional(s.union([s.string(), s.callback(context, s.string())])),
      /** Variables merged over the login-shell environment; null unsets one. */
      env: s.optional(s.union([env, s.callback(context, env)])),
      /** Restricts the task to contexts under this folder URI. */
      folder: s.optional(s.string()),
      /** Runs the task in the center instead of the Tasks tool window. */
      location: s.optional(s.literal("editor")),
    }),
    s.disposable(),
  ),
});
