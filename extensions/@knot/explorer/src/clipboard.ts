// Copy, Cut, and Paste of files and folders, and drops onto rows.
import { commands, files, keymaps, platform, uris } from "knot";
import type { CommandContext, JsonValue, WindowTarget } from "knot";
import { withoutNested } from "../../../lib/tree/src/nested.js";
import { describe, object, report, rootsOf, rowFor, rowsFor, showCreated, type Row } from "./actions.js";
import { copyName } from "./names.js";
import { COPY, CUT, DROP, DROP_FILES, folderOf, parseRowId, PASTE, VIEW_ID } from "./rows.js";
import type { ExplorerState } from "./state.js";
import { refreshFolder } from "./watch.js";

async function take(state: ExplorerState, ctx: CommandContext, selected: boolean, cut: boolean) {
  const rows = await rowsFor(state, ctx, selected);
  const roots = await rootsOf(ctx.target.windowTarget);
  const isRoot = ({ uri }: Row) => roots.some((root) => uris.trim(root.uri) === uris.trim(uri));
  if (rows.length === 0 || rows.some(isRoot)) return commands.unavailable();
  state.taken = { uris: withoutNested(rows, ({ uri }) => uri).map(({ uri }) => uri), cut };
}

/** The first free name for `name` in `directory`: itself, else its copies. */
async function freeName(directory: string, name: string, isDirectory: boolean): Promise<string> {
  for (let n = 0; ; n++) {
    const candidate = n === 0 ? name : copyName(name, isDirectory, n);
    if ((await files.stat(uris.join(directory, candidate))) === null) return candidate;
  }
}

async function paste(state: ExplorerState, ctx: CommandContext, selected: boolean) {
  const taken = state.taken;
  if (taken === null) return commands.unavailable();
  const window = ctx.target.windowTarget;
  const id = await rowFor(state, ctx, selected);
  let row = id === null ? null : parseRowId(id);
  if (row === null) {
    const [first] = await rootsOf(window);
    if (first === undefined) return report("Open a folder first");
    row = { root: first.id, uri: first.uri };
  }
  // A file's pasted sibling goes beside it.
  const directory = (await files.stat(row.uri))?.kind === "file" ? folderOf(row.uri) : row.uri;
  const results = await transfer(state, window, row.root, taken.uris, directory, taken.cut);
  // A copy or cut made meanwhile replaces what this paste took.
  if (state.taken !== taken) return;
  // What is gone cannot be pasted again, nor what a cut already moved.
  const left = taken.uris.filter((_, index) => {
    const result = results[index];
    return result !== "missing" && !(taken.cut && result === "done");
  });
  state.taken = left.length === 0 ? null : { uris: left, cut: taken.cut };
}

/** What became of an entry to move or copy; `kept` left it where it was. */
type Result = "done" | "kept" | "missing";

/**
 * Moves or copies `sources` into `directory`, then selects the last result
 * under `root`. One that fails is reported and the rest continue. Returns the
 * result of each source.
 */
async function transfer(
  state: ExplorerState,
  window: WindowTarget,
  root: string,
  sources: readonly string[],
  directory: string,
  move: boolean,
): Promise<Result[]> {
  const results: Result[] = [];
  const changed = new Set<string>();
  let last: string | null = null;
  for (const source of sources) {
    const name = uris.name(source);
    try {
      const stat = await files.stat(source);
      if (stat === null) {
        await report(`${name} no longer exists`);
        results.push("missing");
        continue;
      }
      const target = await place(source, stat.kind === "directory", directory, move);
      results.push(target === null ? "kept" : "done");
      if (target === null) continue;
      last = target;
      if (move) changed.add(folderOf(source));
    } catch (error) {
      await report(`Cannot ${move ? "move" : "copy"} ${name}: ${describe(error)}`);
      results.push("kept");
    }
  }
  for (const folder of changed) await refreshFolder(state, window, root, folder);
  if (last !== null) await showCreated(state, window, root, directory, last);
  return results;
}

/** Moves or copies `source` into `directory` and returns its new URI, or null
 * when it stays. A copy takes the first free name; a move refuses a taken one. */
async function place(source: string, isDirectory: boolean, directory: string, move: boolean): Promise<string | null> {
  const name = uris.name(source);
  if (isDirectory && uris.contains(source, directory)) {
    await report(`Cannot put ${name} into itself`);
    return null;
  }
  if (!move) {
    const target = uris.join(directory, await freeName(directory, name, isDirectory));
    await files.copy(source, target);
    return target;
  }
  if (folderOf(source) === uris.trim(directory)) return null;
  const target = uris.join(directory, name);
  if ((await files.stat(target)) !== null) {
    await report(`${name} already exists in the destination`);
    return null;
  }
  await files.rename(source, target);
  return target;
}

/** The tree's `drop`: moves the dragged rows into the folder they were dropped
 * on, or beside a file they were dropped on; a copy when Option was held. */
async function drop(state: ExplorerState, { arguments: args, target }: CommandContext) {
  const value = object(args);
  if (!Array.isArray(value?.sources)) return;
  const dragged = value.sources
    .map((source) => object(source)?.id)
    .filter((id) => typeof id === "string")
    .map((id) => parseRowId(id).uri);
  const sources = withoutNested(dragged, (uri) => uri);
  await dropOn(state, target.windowTarget, value.target ?? null, sources, value.copy !== true);
}

/** The tree's `dropFiles`: copies files dragged from another application into
 * the folder they were dropped on, or beside a file. */
async function dropFiles(state: ExplorerState, { arguments: args, target }: CommandContext) {
  const value = object(args);
  if (!Array.isArray(value?.files)) return;
  const sources = value.files.filter((uri) => typeof uri === "string");
  await dropOn(state, target.windowTarget, value.target ?? null, sources, false);
}

/** Moves or copies `sources` into the folder of the row `target`, a drop's. */
async function dropOn(state: ExplorerState, window: WindowTarget, target: JsonValue, sources: readonly string[], move: boolean) {
  const id = object(target)?.id;
  if (typeof id !== "string") return;
  const { root, uri } = parseRowId(id);
  const stat = await files.stat(uri);
  if (stat === null) return report(`${uris.name(uri)} no longer exists`);
  await transfer(state, window, root, sources, stat.kind === "file" ? folderOf(uri) : uri, move);
}

export async function registerClipboard(state: ExplorerState) {
  const ICONS: Record<string, string> = { [CUT]: "edit.cut", [COPY]: "edit.copy", [PASTE]: "edit.paste" };
  const definitions: [string, string, string, (ctx: CommandContext, selected: boolean) => Promise<void>][] = [
    [CUT, "Cut", "Cut the selected files and folders of the explorer, to move them with Paste.", (ctx, s) => take(state, ctx, s, true)],
    [COPY, "Copy", "Copy the selected files and folders of the explorer, to duplicate them with Paste.", (ctx, s) => take(state, ctx, s, false)],
    [PASTE, "Paste", "Paste the cut or copied files and folders into the selected folder of the explorer.", (ctx, s) => paste(state, ctx, s)],
  ];
  for (const [name, title, description, run] of definitions) {
    await commands.register(name, (ctx) => run(ctx, false), { title, description, icon: ICONS[name]! });
    await commands.registerForView(VIEW_ID, name, (ctx) => run(ctx, true));
  }
  // A view handler needs the global command of its name.
  await commands.register(DROP, (ctx) => drop(state, ctx), { palette: false });
  await commands.registerForView(VIEW_ID, DROP, (ctx) => drop(state, ctx));
  await commands.register(DROP_FILES, (ctx) => dropFiles(state, ctx), { palette: false });
  await commands.registerForView(VIEW_ID, DROP_FILES, (ctx) => dropFiles(state, ctx));
  const mod = platform === "macos" ? "cmd" : "ctrl";
  keymaps.bind(`${mod}-x`, CUT, { view: VIEW_ID });
  keymaps.bind(`${mod}-c`, COPY, { view: VIEW_ID });
  keymaps.bind(`${mod}-v`, PASTE, { view: VIEW_ID });
}
