// The bundled outline: the symbols of the editor a window last focused, as a
// tree in a tool window. It reloads when the document's symbols change, selects
// the innermost symbol around the caret as the caret rests, and jumps to a
// symbol when its row is activated.
import { commands, documents, icons, windows, workbench } from "knot";
import type {
  CommandContext,
  Disposable,
  DocumentId,
  DocumentSymbol,
  JsonValue,
  ViewNodeTarget,
  ViewRegistration,
  WindowInfo,
  WindowTarget,
} from "knot";
import { childRows, GO_TO_SYMBOL, pathAt, VIEW_ID } from "./rows.js";

/** Milliseconds a change waits for another before the tree follows it. */
const DELAY = 200;

/** What one window's outline follows. */
type Follow = {
  target: ViewNodeTarget | null;
  disposables: Disposable[];
  timer: ReturnType<typeof setTimeout> | null;
  /** The tree needs to load again, not only to select the caret's symbol. */
  reload: boolean;
};

function isGone(error: unknown) {
  const code = (error as { code?: string }).code;
  return code === "InvalidTarget" || code === "BufferClosed" || code === "ViewNotFound" || code === "Cancelled";
}

/** The document of the editor `window` last focused, or null. */
function documentOf(info: WindowInfo): DocumentId | null {
  return info.statusView === null ? null : (windows.findView(info, info.statusView)?.view.document ?? null);
}

async function symbolsOf(window: WindowTarget): Promise<DocumentSymbol[] | null> {
  const info = await windows.get(window);
  const document = info === null ? null : documentOf(info);
  return document === null ? null : [...(await documents.symbols(document)).symbols];
}

function offsetOf(argument: JsonValue): number | null {
  const payload = (argument as { arguments?: { offset?: unknown } } | null)?.arguments;
  return typeof payload?.offset === "number" ? payload.offset : null;
}

/** Puts the caret of the window's editor at the activated symbol; Enter and a
 * double click also move focus there. */
async function goToSymbol({ target, arguments: argument }: CommandContext) {
  const offset = offsetOf(argument);
  const window = target.windowTarget;
  const info = await windows.get(window);
  if (offset === null || info?.statusView == null) return;
  const editor = await workbench.editor(info.statusView);
  await editor.setSelection({ anchor: offset, caret: offset }, { reveal: "center" });
  const gesture = (argument as { gesture?: unknown } | null)?.gesture;
  if (gesture === "enter" || gesture === "doubleClick") await windows.focus(window);
}

export async function start() {
  await icons.define("tool.builtin.outline", { lucide: "list-tree" });
  const view: ViewRegistration = await workbench.registerView({
    id: VIEW_ID,
    title: "Outline",
    content: {
      kind: "tree",
      provider: {
        async getChildren(parentId, context) {
          return childRows(await symbolsOf(context.window), parentId);
        },
      },
    },
    placement: { location: "rightTop", order: 0 },
  });
  await commands.register(GO_TO_SYMBOL, goToSymbol, { palette: false });
  await commands.registerForView(VIEW_ID, GO_TO_SYMBOL, goToSymbol);
  await commands.register("outline.toggle", async ({ target }) => {
    await view.toggle(target.windowTarget);
  }, { title: "Toggle Outline", keywords: ["symbols", "structure"], description: "Show and focus the outline, or hide it when focused." });

  const follows = new Map<WindowTarget, Follow>();

  // Loads the tree again, or only selects the caret's symbol, once changes rest.
  const run = async (window: WindowTarget, follow: Follow) => {
    try {
      if (follow.reload) {
        follow.reload = false;
        await view.invalidate(null, window);
      }
      const info = await windows.get(window);
      if (info?.statusView == null) return;
      const symbols = await symbolsOf(window);
      const { caret } = await (await workbench.editor(info.statusView)).selection();
      const path = symbols === null ? [] : pathAt(symbols, caret);
      if (path.length > 0) await view.reveal(path, window);
    } catch (error) {
      if (!isGone(error)) throw error;
    }
  };
  const schedule = (window: WindowTarget, follow: Follow, reload: boolean) => {
    follow.reload ||= reload;
    if (follow.timer !== null) {
      follow.timer.refresh();
      return;
    }
    follow.timer = setTimeout(() => {
      follow.timer = null;
      return run(window, follow);
    }, DELAY);
  };
  const release = async (follow: Follow) => {
    if (follow.timer !== null) clearTimeout(follow.timer);
    follow.timer = null;
    for (const disposable of follow.disposables) await disposable[Symbol.asyncDispose]();
    follow.disposables = [];
  };

  // Follows the window's status view, the editor its caret belongs to.
  const follow = async (info: WindowInfo) => {
    const window = info.target;
    const current: Follow = follows.get(window) ?? { target: null, disposables: [], timer: null, reload: false };
    follows.set(window, current);
    if (current.target === info.statusView) return;
    await release(current);
    current.target = info.statusView;
    const document = documentOf(info);
    if (document !== null && info.statusView !== null) {
      const handle = await workbench.editor(info.statusView);
      current.disposables.push(
        await handle.onDidChangeSelection(() => schedule(window, current, false)),
        await documents.onDidChangeSymbols(document, () => schedule(window, current, true)),
        handle,
      );
    }
    // A new editor loads at once rather than after the delay.
    current.reload = true;
    await run(window, current);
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
    }
  });
  for (const window of observation.snapshot.windows) await follow(window);
}
