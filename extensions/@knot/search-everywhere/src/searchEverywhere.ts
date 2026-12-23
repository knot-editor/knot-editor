// The one picker: files, open buffers, and the palette's commands under All,
// Buffers, Files, and Actions tabs, plus Symbols and Line tabs when the window
// has an editor. Go to File opens it on Files. Choosing a buffer or file shows
// it, choosing an action runs it in the window the picker opened from, `text:N`
// opens the match at line N, and a bare `:N` (in any tab) or a query in the
// Line tab moves the caret while typing. A query starting with `@` (or in the
// Symbols tab) lists the document's symbols and highlighting one moves the
// caret to it. Enter keeps the caret, dismissing restores the view.
import { commands, documents, history, workbench } from "knot";
import type { Buffer, CommandContext, DocumentInfo, Editor, PickerAnswer, PickerRow, ViewNodeTarget } from "knot";
import { actionRows, buffersRows, filesRows, windowLists } from "./lists.js";
import { columnAt, columnOffset, parseLocation } from "./location.js";
import type { Location } from "./location.js";
import { ACTION_HISTORY } from "./recent.js";
import { symbolRows } from "./symbols.js";

/** Actions the All tab shows, so buffers and files stay visible beside them. */
const ALL_TAB_ACTIONS = 8;

const TABS = [
  { id: "all", label: "All", placeholder: "Search everything" },
  { id: "buffers", label: "Buffers", placeholder: "Search open buffers" },
  { id: "files", label: "Files", placeholder: "Search files" },
  { id: "actions", label: "Actions", placeholder: "Search actions" },
];

const SYMBOLS_TAB = { id: "symbols", label: "Symbols", placeholder: "Search symbols" };
const LINE_TAB = { id: "line", label: "Line" };

/** What a query starts with to move the picker to a tab. */
const PREFIXES: Record<string, string> = { symbols: "@", line: ":" };

type Kind = "buffer" | "file" | "line" | "command" | "symbol";

/** A row ID: what the row is, the line to go to after opening it, and its target. */
function rowId(kind: Kind, line: number | null, target: string): string {
  return `${kind}:${line ?? ""}:${target}`;
}

function parseRowId(id: string): { kind: Kind; line: number | null; target: string } {
  const [, kind, line, target] = /^(\w+):(\d*):([^]*)$/.exec(id)!;
  return { kind: kind as Kind, line: line === "" ? null : Number(line), target: target! };
}

/**
 * A query split into the text to match and the line after its last `:`. A
 * query of `:`, a line, and an optional `:` column is a jump: it lists nothing
 * but its line row, and `location` is what follows the first `:`.
 */
export function parseQuery(query: string): { text: string; line: number | null; jump: boolean; location: string } {
  const jump = /^:\d*(?::\d*)?$/.test(query);
  const found = /^([^]*):(\d*)$/.exec(query);
  if (found === null) return { text: query, line: null, jump, location: "" };
  return { text: found[1]!, line: found[2] === "" ? null : Number(found[2]), jump, location: jump ? query.slice(1) : "" };
}

/** The start of the 1-based `line`, clamped to the text. */
async function lineStart(buffer: Buffer, line: number) {
  const index = Math.min(Math.max(line, 1), await buffer.lineCount()) - 1;
  return (await buffer.lineRange(index)).startByteOffset;
}

/** Puts the caret at the start of the 1-based `line`, as a jump. */
async function goToLine(target: ViewNodeTarget, buffer: Buffer | null, line: number) {
  if (buffer === null) return;
  const offset = await lineStart(buffer, line);
  const editor = await workbench.editor(target);
  await editor.setSelection({ anchor: offset, caret: offset }, { reveal: "center", jump: true });
}

/** A resolved target: its byte offset and the 1-based line and column it
 * clamped to. */
type Target = { offset: number; line: number; column: number };

async function resolve(buffer: Buffer, location: Location, lineCount: number): Promise<Target> {
  const line = Math.min(location.line, lineCount);
  const range = await buffer.lineRange(line - 1);
  if (location.column === null) return { offset: range.startByteOffset, line, column: 1 };
  const text = await buffer.snapshot(range);
  const offset = columnOffset(text, location.column);
  return { offset: range.startByteOffset + offset, line, column: columnAt(text, offset) };
}

async function caretPosition(buffer: Buffer, caret: number) {
  const line = await buffer.lineAt(caret);
  const range = await buffer.lineRange(line);
  const text = await buffer.snapshot(range);
  const offset = Math.min(caret, range.endByteOffset) - range.startByteOffset;
  return { line: line + 1, column: columnAt(text, offset) };
}

/**
 * The caret preview of the editor the picker opened from, with the view state
 * and line count as the picker opened.
 */
async function openLineMode(editor: Editor, buffer: Buffer) {
  const original = await editor.viewState();
  const lineCount = await buffer.lineCount();
  const current = await caretPosition(buffer, original.caret);
  const usage = `${current.line} of ${lineCount} lines`;
  let previewing = false;
  let latest = 0;
  let queue: Promise<unknown> = Promise.resolve();

  // Moves the caret to a typed location, or restores the view for anything
  // else, and returns the message to show. Queries overlap, so previews run
  // one at a time and an older one never moves the caret after a newer one.
  const show = (value: string | null): Promise<string> => {
    const mine = ++latest;
    const run = queue.then(async () => {
      const location = value === null ? null : parseLocation(value);
      if (location === null) {
        if (mine === latest && previewing) await editor.restoreViewState(original);
        if (mine === latest) previewing = false;
        return usage;
      }
      const target = await resolve(buffer, location, lineCount);
      if (mine === latest) {
        previewing = true;
        await editor.setSelection({ anchor: target.offset, caret: target.offset }, { reveal: "center" });
      }
      return location.column === null
        ? `Go to line ${target.line}`
        : `Go to line ${target.line}, character ${target.column}`;
    });
    queue = run.catch(() => {});
    return run;
  };
  // Moves the caret to a byte offset, or restores the view for null, in line
  // with the typed locations.
  const previewAt = (offset: number | null): Promise<void> => {
    const mine = ++latest;
    const run = queue.then(async () => {
      if (mine !== latest) return;
      if (offset === null) {
        if (previewing) await editor.restoreViewState(original);
      } else {
        await editor.setSelection({ anchor: offset, caret: offset }, { reveal: "center" });
      }
      previewing = offset !== null;
    });
    queue = run.catch(() => {});
    return run;
  };
  // Accepts a location: the view returns to where the picker opened, so the
  // jump records that caret rather than a preview's.
  const commit = async (offset: number): Promise<void> => {
    ++latest;
    await queue;
    if (previewing) await editor.restoreViewState(original);
    previewing = false;
    await editor.setSelection({ anchor: offset, caret: offset }, { reveal: "center", jump: true });
  };
  return { placeholder: `${current.line}:${current.column}`, show, previewAt, commit, resolveOffset: async (location: Location) => (await resolve(buffer, location, lineCount)).offset };
}

/** The tab ID `argument` names, if it names one of `tabs`. */
function requestedTab(argument: CommandContext["arguments"], tabs: readonly { id: string }[]): string | undefined {
  const tab = (argument as { readonly tab?: unknown } | null)?.tab;
  return tabs.find((candidate) => candidate.id === tab)?.id;
}

export async function searchEverywhere({ target, arguments: argument }: CommandContext) {
  const lists = await windowLists(target.windowTarget);
  const { shownView, editorBuffer } = lists;
  const lineMode =
    shownView === null || editorBuffer === null ? null : await openLineMode(await workbench.editor(shownView), editorBuffer);
  const tabs =
    lineMode === null ? TABS : [...TABS, SYMBOLS_TAB, { ...LINE_TAB, placeholder: lineMode.placeholder }];

  // The tab a prefix moved the picker from, while it is on the tab it moved
  // to: deleting the prefix goes back.
  let switched: { to: string; from: string } | null = null;
  const moveTo = (to: string, from: string, rows: PickerRow[]): PickerAnswer => {
    switched = { to, from };
    return { rows, tab: to };
  };

  const rows = async (query: string, tab: string | null): Promise<PickerRow[] | PickerAnswer> => {
    const { text, line, jump, location } = parseQuery(query);
    const scope = tab ?? "all";
    if (switched !== null && scope !== switched.to) switched = null;
    if (switched !== null && !query.startsWith(PREFIXES[switched.to]!)) {
      const { from } = switched;
      switched = null;
      const back = await rows(query, from);
      return { rows: Array.isArray(back) ? back : back.rows, tab: from };
    }
    if (lineMode !== null && (scope === "symbols" || query.startsWith("@"))) {
      const symbols = (await symbolRows(lists, query.replace(/^@/, ""))).map((row) => ({
        ...row,
        id: rowId("symbol", null, row.id),
      }));
      // The `@` prefix moves any other tab to Symbols.
      return scope === "symbols" ? symbols : moveTo(SYMBOLS_TAB.id, scope, symbols);
    }
    if (lineMode !== null && (scope === "line" || jump)) {
      const typed = scope === "line" ? query.trim().replace(/^:/, "") : location;
      const row = { id: rowId("line", null, typed), label: await lineMode.show(typed), labelMatches: [] };
      // A leading `:` moves any other tab to Line.
      return scope === "line" ? [row] : moveTo(LINE_TAB.id, scope, [row]);
    }
    if (jump) return [];
    await lineMode?.show(null);
    const wrap = (kind: Kind) => (row: PickerRow) => ({ ...row, id: rowId(kind, kind === "command" ? null : line, row.id) });
    const buffers = scope === "all" || scope === "buffers" ? (await buffersRows(lists, text)).map(wrap("buffer")) : [];
    let files: PickerRow[] = [];
    if (scope === "all" || scope === "files") {
      files = await filesRows(lists, text);
      if (scope === "all") {
        const open = new Set((await documents.list()).map((document) => document.resourceUri));
        files = files.filter((row) => !open.has(row.id));
      }
      files = files.map(wrap("file"));
    }
    let actions: PickerRow[] = [];
    // An empty All tab lists buffers and recent files; actions join once
    // something is typed, and a line has no use for them.
    if ((scope === "all" || scope === "actions") && line === null) {
      actions = await actionRows(lists.available, text);
      if (scope === "all") actions = text.trim() === "" ? [] : actions.slice(0, ALL_TAB_ACTIONS);
      // A command that shows a picker shows it in place of its row.
      const opening = new Set(lists.available.filter((command) => command.opens).map((command) => command.name));
      actions = actions.map((row) => ({ ...wrap("command")(row), ...(opening.has(row.id) ? { command: row.id } : {}) }));
    }
    return [...buffers, ...files, ...actions];
  };

  const initialTab = requestedTab(argument, tabs);
  const result = await workbench.showPicker({
    title: "Search Everywhere",
    restoreQuery: true,
    tabs,
    ...(initialTab === undefined ? {} : { initialTab }),
    onQuery: rows,
    // Accepting the row of a command that shows a picker does not settle this one.
    onCommand: (id) => history.record(ACTION_HISTORY, parseRowId(id).target),
    ...(lineMode === null
      ? {}
      : {
          // A highlighted symbol previews; any other row but the line's own
          // restores the view.
          onHighlight: async (id: string | null) => {
            const row = id === null ? null : parseRowId(id);
            if (row?.kind !== "line") await lineMode.previewAt(row?.kind === "symbol" ? Number(row.target) : null);
          },
        }),
  });
  if (result.kind !== "selected") {
    await lineMode?.show(null);
    return;
  }
  const { kind, line, target: chosen } = parseRowId(result.id);
  if (kind === "line") {
    // The accepted text may be newer than the last preview.
    const location = parseLocation(chosen);
    if (lineMode !== null && location !== null) await lineMode.commit(await lineMode.resolveOffset(location));
    else await lineMode?.show(chosen);
  } else if (kind === "symbol") {
    await lineMode?.commit(Number(chosen));
  } else if (kind === "command") {
    await history.record(ACTION_HISTORY, chosen);
    await commands.invoke(chosen);
  } else {
    if (kind === "buffer") {
      const opened = await documents.present(chosen as DocumentInfo["id"]);
      if (line !== null) await goToLine(opened.presentation.root.target, opened.presentation.buffer, line);
    } else if (line === null) {
      await documents.open(chosen);
    } else {
      const offset = await lineStart((await documents.load(chosen)).buffer, line);
      await documents.open(chosen, { selection: { anchor: offset, caret: offset }, reveal: "center" });
    }
  }
}
