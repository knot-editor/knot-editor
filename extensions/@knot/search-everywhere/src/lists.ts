// The three lists of Search Everywhere's tabs for one window: files, open
// buffers, and actions. The picker and the `workspace` contract build their
// rows here, with plain row IDs: a file URI, a document ID, a command name.
import { commands, completion, documents, history, windows, workspaces } from "knot";
import type { ContractCallContext } from "knot/contract";
import type { Buffer, CommandInfo, DocumentInfo, PickerRow, ViewNodeTarget, ViewTarget, WindowTarget } from "knot";
import { candidates, offered, rankedRows } from "./actions.js";
import { fileRows } from "./fileRows.js";
import { ACTION_HISTORY, BUFFER_HISTORY, documentOf } from "./recent.js";

/** What a window offers the lists. */
export interface WindowLists {
  readonly window: WindowTarget;
  readonly roots: readonly string[];
  /** The last focused editor of the window, if any. */
  readonly shown: ViewTarget | null;
  /** The editor view `shown` presents. */
  readonly shownView: ViewNodeTarget | null;
  readonly current: DocumentInfo | null;
  readonly available: readonly CommandInfo[];
  /** Whether the window has an editor tab, so a line can be jumped to. */
  readonly hasEditor: boolean;
  readonly editorBuffer: Buffer | null;
}

export async function windowLists(window: WindowTarget): Promise<WindowLists> {
  const workspace = await workspaces.get(window);
  const info = await windows.get(window);
  const shownView = info?.statusView ?? null;
  const location = info === undefined || info === null || shownView === null ? null : windows.findView(info, shownView);
  const shown = location?.tab.target ?? null;
  return {
    window,
    roots: (workspace?.roots ?? []).map((root) => root.uri),
    shown,
    shownView,
    current: shownView === null ? null : await documentOf(shownView),
    available: offered(await commands.list(info?.currentTarget ?? shown ?? undefined)),
    hasEditor: location !== null,
    editorBuffer: location?.view.buffer ?? null,
  };
}

/** The recent files first, then the other files of the roots matching `text`. */
export function filesRows(lists: WindowLists, text: string): Promise<PickerRow[]> {
  return fileRows(lists.window, lists.roots, lists.roots.length > 1, text);
}

/**
 * The open documents matching `text` on their title, most recently active
 * first and the one the window shows last.
 */
export async function buffersRows(lists: WindowLists, text: string): Promise<PickerRow[]> {
  const { current } = lists;
  const others = (await documents.list()).filter((document) => document.id !== current?.id);
  const ordered = await history.order(BUFFER_HISTORY, others, (document) => document.id);
  const all = current === null ? ordered : [...ordered, current];
  const matches =
    text.trim() === ""
      ? all.map((document) => ({ document, ranges: [] as readonly (readonly [number, number])[] }))
      : (await completion.match(text, all.map((document) => document.title))).map((match) => ({
          document: all[match.index]!,
          ranges: match.ranges,
        }));
  return matches.map(({ document, ranges }) => ({
    id: document.id,
    label: document.title,
    icon: { file: document.title },
    description: document.resourceUri,
    labelMatches: ranges,
  }));
}

/** The actions matching `query`, best first, recently run ones first among equals. */
export async function actionRows(all: readonly CommandInfo[], query: string): Promise<PickerRow[]> {
  const ordered = await history.order(ACTION_HISTORY, all, (command) => command.name);
  return rankedRows(ordered, await completion.match(query, candidates(ordered)));
}

/** The `workspace` contract's methods: each answers the rows of one list for a
 * query, in the caller's window. */
export function listProvider(lists: Record<"files" | "buffers" | "actions", (lists: WindowLists, query: string) => Promise<PickerRow[]>>) {
  const answer = (rows: (lists: WindowLists, query: string) => Promise<PickerRow[]>) =>
    async (query: string, context: ContractCallContext): Promise<PickerRow[]> =>
      context.window === null ? [] : rows(await windowLists(context.window), query);
  return { files: answer(lists.files), buffers: answer(lists.buffers), actions: answer(lists.actions) };
}
