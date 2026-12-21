// Tasks: the `tasks` contract config code defines tasks through, and the Run
// Task and Rerun Last Task commands. A task runs in a command terminal keyed by
// its identity, so running it again restarts that terminal while it is open.
import { commands, terminals, workbench, workspaces } from "knot";
import type { CommandContext } from "knot";
import { tasks } from "./contract.js";
import { launchOf, rootFor, visible, type Context, type Entry, type Task } from "./model.js";

export const RUN = "tasks.run";
export const RERUN = "tasks.rerun-last";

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
  let last: string | null = null;

  const run = async (entry: Entry, context: Context) => {
    last = entry.id;
    await terminals.open(await launchOf(entry, context));
  };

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
      if (shown.length === 0) {
        await workbench.showMessage("No tasks are defined here.", { target: command.target.windowTarget });
        return;
      }
      const result = await workbench.showPicker({
        title: "Run Task",
        target: command.target.windowTarget,
        items: shown.map((entry) => ({ id: entry.id, label: entry.task.label })),
      });
      if (result.kind !== "selected") return;
      const chosen = shown.find((entry) => entry.id === result.id);
      if (chosen !== undefined) await run(chosen, context);
    },
    { title: "Run Task", opens: true },
  );

  await commands.register(
    RERUN,
    async (command) => {
      const entry = entries.find((candidate) => candidate.id === last);
      if (entry === undefined) commands.unavailable();
      await run(entry, await contextOf(command));
    },
    { title: "Rerun Last Task" },
  );
}
