// Tasks: the `tasks` contract config code defines tasks through, the Tasks tool
// window, and the Run Task and Rerun Last Task commands. A task runs in a
// command terminal keyed by its identity, so running it again restarts that
// terminal while it is open.
import { commands, history, icons, keymaps, platform, terminals, workbench, workspaces } from "knot";
import type { CommandContext } from "knot";
import { tasks } from "./contract.js";
import {
  adhocItems,
  adhocLaunch,
  adhocLine,
  historyName,
  launchOf,
  rootFor,
  TASKS_VIEW,
  visible,
  type Context,
  type Entry,
  type Launch,
  type Task,
} from "./model.js";

export const RUN = "tasks.run";
export const RERUN = "tasks.rerun-last";

/** Binds IntelliJ's macOS keys there. Elsewhere its Run keys, shift-f10 and
 * alt-shift-f10, open menus in Knot, so Rerun takes its ctrl-f5. */
export function bindKeys(os: typeof platform) {
  keymaps.bind("ctrl-alt-r", RUN);
  if (os === "macos") {
    keymaps.bind("ctrl-r", RERUN);
    // Shells search their history with ctrl-r.
    keymaps.bind("ctrl-r", null, { view: "terminal" });
  } else {
    keymaps.bind("ctrl-f5", RERUN);
  }
}

/** The context a command was invoked in. */
async function contextOf(command: CommandContext): Promise<Context> {
  const workspace = await workspaces.get(command.target.windowTarget);
  const roots = workspace?.roots.map((root) => root.uri) ?? [];
  const uri = command.resource?.kind === "file" ? command.resource.uri : null;
  const line = command.editor === null ? null : (await command.editor.selection({ lines: 0 })).line;
  return { uri, line, root: rootFor(uri, roots), window: command.target.window };
}

export async function start() {
  let entries: Entry[] = [];
  let next = 0;
  /** How to run the last thing run again: a task's entry or an ad-hoc line. */
  let last: { readonly entry: Entry } | { readonly line: string } | null = null;

  const open = (launch: Launch) => terminals.open(launch);

  const run = async (entry: Entry, context: Context) => {
    last = { entry };
    await open(await launchOf(entry, context, platform));
  };

  const runLine = async (line: string, context: Context) => {
    last = { line };
    await history.record(historyName(context.root), line);
    await open(adhocLaunch(line, context.root, platform));
  };

  await icons.define(`tool.${TASKS_VIEW}`, { lucide: "hammer" });
  await workbench.registerView({
    id: TASKS_VIEW,
    title: "Tasks",
    newTab: RUN,
    placement: { location: "bottomRight", visible: false },
  });

  await tasks.serve({
    define: (task: Task) => {
      const entry: Entry = { id: String(next++), task };
      entries = [...entries, entry];
      return {
        [Symbol.asyncDispose]: async () => {
          entries = entries.filter((candidate) => candidate !== entry);
        },
      };
    },
  });

  await commands.register(
    RUN,
    async (command) => {
      const context = await contextOf(command);
      const shown = visible(entries, context);
      const recent = await history.recent(historyName(context.root));
      const result = await workbench.showPicker({
        title: "Run Task",
        target: command.target.windowTarget,
        acceptsQuery: true,
        items: [...shown.map((entry) => ({ id: entry.id, label: entry.task.label })), ...adhocItems(recent)],
      });
      if (result.kind === "query") {
        const line = result.query.trim();
        if (line !== "") await runLine(line, context);
        return;
      }
      if (result.kind !== "selected") return;
      const line = adhocLine(result.id);
      if (line !== null) {
        await runLine(line, context);
        return;
      }
      const chosen = shown.find((entry) => entry.id === result.id);
      if (chosen !== undefined) await run(chosen, context);
    },
    { title: "Run Task", opens: true },
  );

  await commands.register(
    RERUN,
    async (command) => {
      if (last === null || ("entry" in last && !entries.includes(last.entry))) commands.unavailable();
      const context = await contextOf(command);
      if ("line" in last) await runLine(last.line, context);
      else await run(last.entry, context);
    },
    { title: "Rerun Last Task" },
  );

  bindKeys(platform);
}
