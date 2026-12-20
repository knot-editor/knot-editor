// Window chrome: the context menu items, the Terminal window, and the status bar items for the
// editor a window describes: the cursor position and selection size, the
// indentation, and the language. Each window follows its own `statusView`
// and sets its items as that window's values, so two windows show their own
// editors.
import { commands, documents, languages, settings, workbench, windows } from "knot";
import type {
  Buffer, CommandContext, Disposable, DocumentId, DocumentInfo, EditorHandle, EditorSelectionWithLines, StatusItem,
  StatusItemOptions, ViewNodeTarget, WindowInfo, WindowTarget,
} from "knot";
import { registerMenus } from "./menus.js";
import { registerTerminal } from "./terminal.js";
import {
  COUNT_LIMIT, columnAt, indentationText, languageText, positionText, selectionSize,
} from "./text.js";

export const INDENTATION_COMMAND = "editor.change-indentation";
const GO_TO_LINE_COMMAND = "editor.go-to-line";
const SET_LANGUAGE_COMMAND = "editor.set-language-mode";

/** The editor one window's items describe. */
type Follow = {
  target: ViewNodeTarget | null;
  document: DocumentId | null;
  buffer: Buffer | null;
  handle: EditorHandle | null;
  selection: Disposable | null;
  /** Each item's text as last shown, null when cleared, so an unchanged
   * text sends nothing. */
  shown: Partial<Record<ItemName, string | null>>;
  /** The language ID whose registered name the language item shows. */
  named: string | null;
};

/** The items, each shown only where a window sets its text. */
const ITEMS = {
  position: { tooltip: "Go to Line/Column", command: GO_TO_LINE_COMMAND, priority: 30 },
  indentation: { tooltip: "Select Indentation", command: INDENTATION_COMMAND, priority: 20 },
  language: { tooltip: "Select Language Mode", command: SET_LANGUAGE_COMMAND, priority: 10 },
} as const;
type ItemName = keyof typeof ITEMS;

const options = (name: ItemName, text: string): StatusItemOptions => ({
  text,
  tooltip: ITEMS[name].tooltip,
  command: { name: ITEMS[name].command },
  side: "right",
  priority: ITEMS[name].priority,
});

async function caretText(
  handle: EditorHandle,
  buffer: Buffer,
  selection?: EditorSelectionWithLines,
): Promise<string> {
  const { anchor, caret, line, lines } = selection ?? await handle.selection({ lines: 0 });
  const { text, startByteOffset } = lines.find((item) => item.line === line)!;
  const column = columnAt(text, caret - startByteOffset);
  if (anchor === caret) return positionText(line + 1, column, null);
  const bytes = Math.abs(caret - anchor);
  const selected =
    bytes <= COUNT_LIMIT
      ? await buffer.snapshot({
          startByteOffset: Math.min(anchor, caret),
          endByteOffset: Math.max(anchor, caret),
        })
      : null;
  return positionText(line + 1, column, selectionSize(selected, bytes));
}

export async function start() {
  const items = {} as Record<ItemName, StatusItem>;
  for (const name of Object.keys(ITEMS) as ItemName[]) {
    items[name] = await workbench.registerStatusItem(name, options(name, ""));
  }
  const follows = new Map<WindowTarget, Follow>();

  // Sets one item's text for a window, or clears the window's value so the
  // empty shared one hides the item.
  const show = async (name: ItemName, window: WindowTarget, text: string | null) => {
    const shown = follows.get(window)?.shown;
    if (shown !== undefined) {
      if (name in shown && shown[name] === text) return;
      shown[name] = text;
    }
    if (text === null) await items[name].update(null, { window });
    else await items[name].update(options(name, text), { window });
  };

  const refreshPosition = async (window: WindowTarget, selection?: EditorSelectionWithLines) => {
    const follow = follows.get(window);
    if (follow?.handle == null || follow.buffer === null) {
      await show("position", window, null);
      return;
    }
    try {
      await show("position", window, await caretText(follow.handle, follow.buffer, selection));
    } catch (error) {
      // The editor or document closed meanwhile; the presentation event that
      // follows moves the window to its new target.
      const code = (error as { code?: string }).code;
      if (code !== "InvalidTarget" && code !== "BufferClosed") throw error;
      await show("position", window, null);
    }
  };

  // Shows the document's indentation and language, from `info` when the
  // caller already has it.
  const refreshDocument = async (window: WindowTarget, info?: DocumentInfo) => {
    const follow = follows.get(window);
    const document = follow?.document == null ? null : info ?? await documents.get(follow.document);
    if (follow === undefined || document === null || document === undefined) {
      if (follow !== undefined) follow.named = null;
      await show("indentation", window, null);
      await show("language", window, null);
      return;
    }
    await show("indentation", window, indentationText(document.indentation));
    // Names change only with the language, short of a re-registration.
    if (follow.named !== document.language) {
      const text = languageText(document.language, await languages.list());
      follow.named = text === document.language ? null : document.language;
      await show("language", window, text);
    }
  };

  const release = async (follow: Follow) => {
    await follow.selection?.[Symbol.asyncDispose]();
    await follow.handle?.[Symbol.asyncDispose]();
  };

  // Follows the window's status view, moving the selection listener to a
  // new editor when the target changes.
  const follow = async (info: WindowInfo) => {
    const window = info.target;
    let current = follows.get(window);
    if (current === undefined) {
      current = {
        target: null, document: null, buffer: null, handle: null, selection: null, shown: {}, named: null,
      };
      follows.set(window, current);
    }
    if (current.target !== info.statusView) {
      await release(current);
      const view = info.statusView === null ? null : windows.findView(info, info.statusView)?.view;
      current.document = view?.document ?? null;
      current.buffer = view?.buffer ?? null;
      current.handle = null;
      current.selection = null;
      // The target is recorded last, so a failed attach is retried by the
      // next event instead of leaving the window without a listener.
      current.target = null;
      if (info.statusView !== null) {
        current.handle = await workbench.editor(info.statusView);
        current.selection = await current.handle.onDidChangeSelection((selection) => refreshPosition(window, selection), { lines: 0 });
      }
      current.target = info.statusView;
    }
    await refreshPosition(window);
    await refreshDocument(window);
  };

  const observation = await workbench.observe(async (event) => {
    switch (event.type) {
      case "windowOpened":
      case "presentationsChanged":
        await follow(event.window);
        break;
      case "windowClosed": {
        const closed = follows.get(event.window);
        follows.delete(event.window);
        if (closed !== undefined) await release(closed);
        break;
      }
      case "documentChanged":
        for (const [window, current] of follows) {
          if (current.document === event.document.id) await refreshDocument(window, event.document);
        }
        break;
    }
  });
  for (const window of observation.snapshot.windows) await follow(window);

  await registerMenus();
  await registerTerminal();
  await commands.register(INDENTATION_COMMAND, changeIndentation, {
    title: "Change Indentation…",
    description: "Indent with spaces or tabs, change the tab size, or convert the document's indentation.",
  });
}

/** The document the window's status bar describes. */
async function statusDocument(context: CommandContext): Promise<DocumentId> {
  const window = await windows.get(context.target.windowTarget);
  const view = window?.statusView == null ? null : windows.findView(window, window.statusView)?.view;
  if (view?.document == null) commands.unavailable();
  return view.document;
}

/** The indentation actions, in VS Code's order and wording without its
 * separate "Indent Using" entries, which Convert Indentation already covers by
 * also making the style the document's own. All but the size run native
 * commands on the focused editor. */
const ACTIONS = [
  { id: "indent-size", label: "Change Indent Size" },
  { id: "size", label: "Change Tab Display Size" },
  { id: "detect", label: "Detect Indentation from Content", command: "editor.detect-indentation" },
  { id: "to-spaces", label: "Convert Indentation to Spaces", command: "editor.convert-indentation-to-spaces" },
  { id: "to-tabs", label: "Convert Indentation to Tabs", command: "editor.convert-indentation-to-tabs" },
  { id: "reindent", label: "Reindent Buffer", command: "editor.reindent-buffer" },
  { id: "reindent-selected", label: "Reindent Selected Lines", command: "editor.reindent-selected-lines" },
] as const;

async function changeIndentation(context: CommandContext) {
  const document = await statusDocument(context);
  const action = await workbench.showPicker({
    title: "Select Action",
    items: ACTIONS.map(({ id, label }) => ({ id, label })),
  });
  if (action.kind !== "selected") return;
  const chosen = ACTIONS.find(({ id }) => id === action.id)!;
  if ("command" in chosen) {
    await commands.invoke(chosen.command);
    return;
  }
  const indent = chosen.id === "indent-size";
  const key = indent ? "editor.indentSize" : "editor.tabSize";
  const info = await documents.get(document);
  const current = indent ? info?.indentation.indentSize : info?.indentation.tabSize;
  const size = await workbench.showPicker({
    title: indent ? "Select Indent Size for Current File" : "Select Tab Size for Current File",
    items: [1, 2, 3, 4, 5, 6, 7, 8].map((n) => ({
      id: String(n),
      label: String(n),
      ...(n === current ? { description: indent ? "Configured Indent Size" : "Configured Tab Size" } : {}),
    })),
  });
  if (size.kind === "selected") await settings.set(key, Number(size.id), { document });
}
