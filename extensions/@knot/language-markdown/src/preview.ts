// The Markdown preview: a composite tab whose web page renders a document's
// text, sent again after each edit. A document has at most one preview:
// opening it again shows the existing tab, and closing the document closes
// its preview. The page and the last focused editor on the document follow
// each other's scrolling.
import { commands, documents, icons, web, windows, workbench, workspaces } from "knot";
import type {
  Buffer, CommandContext, CompositeInstance, Disposable, DocumentId, DocumentInfo, EditorHandle, ExtensionWebView, JsonValue,
  ViewNodeTarget, Viewport,
} from "knot";

export const OPEN_PREVIEW = "markdown.openPreview";
export const OPEN_PREVIEW_TO_SIDE = "markdown.openPreviewToSide";

/** Milliseconds after the last edit before the page renders the text again. */
const DELAY = 100;

/** The page: the libraries and the script that renders what the package sends. */
export const PAGE = `<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<link rel="stylesheet" href="assets/preview.css">
<script src="assets/vendor/markdown-it.min.js"></script>
<script src="assets/vendor/purify.min.js"></script>
</head>
<body>
<main id="content"></main>
<script src="assets/links.js"></script>
<script src="assets/scroll.js"></script>
<script src="assets/preview.js"></script>
</body>
</html>
`;

/** The message that has the page render a document's text. */
export function renderMessage(text: string, documentUri: string | null): JsonValue {
  return { type: "render", text, documentUri };
}

/** The message that has the page put source line `line` at its top. */
export function scrollMessage(line: number): JsonValue {
  return { type: "scroll", line };
}

/** The fractional source line a `scroll` message from the page puts at the
 * top; null for any other message. */
export function scrolledLine(message: JsonValue): number | null {
  if (typeof message !== "object" || message === null || Array.isArray(message)) return null;
  const { type, line } = message as { readonly [key: string]: JsonValue };
  if (type !== "scroll" || typeof line !== "number" || !Number.isFinite(line)) return null;
  return Math.max(0, line);
}

/** How far apart two rows may be and still count as the same scroll: the
 * editor keeps its scroll in single precision. */
const SAME_ROW = 1e-3;

/** The rows buffer line `line` spans in `editor`: from its first row to the
 * next line's, at least one past the last line and none for a folded line. */
async function lineRows(editor: EditorHandle, line: number, lines: number): Promise<{ start: number; end: number }> {
  const start = await editor.rowOf(line, 0);
  const end = line + 1 < lines ? await editor.rowOf(line + 1, 0) : start + 1;
  return { start, end: Math.max(start, end) };
}

/** What a link the page reports leads to: `http:`, `https:`, and `mailto:`
 * open outside Knot, a `file:` link opens in Knot; null for the rest. */
export function linkAction(message: JsonValue): { type: "external" | "file"; url: string } | null {
  if (typeof message !== "object" || message === null || Array.isArray(message)) return null;
  const { type, url } = message as { readonly [key: string]: JsonValue };
  if (type !== "link" || typeof url !== "string") return null;
  if (/^(https?|mailto):/i.test(url)) return { type: "external", url };
  return /^file:/i.test(url) ? { type: "file", url } : null;
}

/** The resources a page may read: the document's folder, then the workspace roots. */
export function pageRoots(documentUri: string | null, workspaceRoots: readonly string[]): string[] {
  const folder = documentUri?.startsWith("file:") ? documentUri.slice(0, documentUri.lastIndexOf("/")) : null;
  return [...new Set([...(folder === null || folder === "" ? [] : [folder]), ...workspaceRoots])];
}

/** The title of a document's preview tab. */
export function previewTitle(document: Pick<DocumentInfo, "title">): string {
  return `Preview ${document.title}`;
}

/** The editor a preview's scrolling follows. */
type Source = {
  target: ViewNodeTarget;
  editor: EditorHandle;
  viewport: Disposable | null;
  /** The fractional row the preview scrolled the editor to, whose viewport
   * change is not sent back to the page. */
  expected: number | null;
};

type Preview = {
  document: DocumentInfo;
  composite: CompositeInstance;
  view: ExtensionWebView;
  changes: Disposable | null;
  messages: Disposable | null;
  timer: ReturnType<typeof setTimeout> | null;
  /** The editor being attached as the source, while it is. */
  following: ViewNodeTarget | null;
  source: Source | null;
  closed: boolean;
};

/** The buffer of the editor a command targets, else, while focus is on no
 * editor, of the window's active center editor. */
async function targetBuffer({ buffer, target }: CommandContext): Promise<Buffer | null> {
  if (buffer !== null || target.activeEditor === null) return buffer;
  const window = await windows.get(target.windowTarget);
  if (window === null) return null;
  return windows.findView(window, target.activeEditor)?.view.buffer ?? null;
}

/** The editor view a command ran on: the focused editor, else the window's active center editor. */
function targetEditor({ editor, target }: CommandContext): ViewNodeTarget | null {
  return editor !== null ? target.focusedView : target.activeEditor;
}

async function quietly(work: PromiseLike<unknown> | undefined) {
  try {
    await work;
  } catch {
    // The preview or its document is already gone.
  }
}

/** Registers the preview composite and its commands; disposing ends every preview. */
export async function startPreviews(): Promise<AsyncDisposable> {
  await icons.define("markdown.preview", { lucide: "scan-text" });
  const registration = await workbench.registerComposite({ id: "markdown.preview" });
  const previews = new Map<DocumentId, Preview>();

  async function send(preview: Preview) {
    const { text } = await preview.document.buffer.snapshot();
    if (preview.closed) return;
    await quietly(preview.view.post(renderMessage(text, preview.document.resourceUri)));
  }

  function schedule(preview: Preview) {
    if (preview.timer !== null) clearTimeout(preview.timer);
    preview.timer = setTimeout(() => {
      preview.timer = null;
      void quietly(send(preview));
    }, DELAY);
  }

  async function release(preview: Preview) {
    if (preview.closed) return;
    preview.closed = true;
    if (previews.get(preview.document.id) === preview) previews.delete(preview.document.id);
    if (preview.timer !== null) clearTimeout(preview.timer);
    await quietly(preview.changes?.[Symbol.asyncDispose]());
    await quietly(preview.messages?.[Symbol.asyncDispose]());
    if (preview.source !== null) await detach(preview.source);
    preview.source = null;
    await quietly(preview.view[Symbol.asyncDispose]());
  }

  async function detach(source: Source) {
    await quietly(source.viewport?.[Symbol.asyncDispose]());
    await quietly(source.editor[Symbol.asyncDispose]());
  }

  /** Sends the fractional line at the top of the source editor to the page. */
  async function toPage(preview: Preview, source: Source, viewport: Viewport) {
    const expected = source.expected;
    source.expected = null;
    if (expected !== null && Math.abs(viewport.top - expected) < SAME_ROW) return;
    const { line } = await source.editor.rowAt(Math.floor(viewport.top));
    const { start, end } = await lineRows(source.editor, line, await preview.document.buffer.lineCount());
    if (preview.source !== source) return;
    const fraction = end > start ? Math.min(1, Math.max(0, (viewport.top - start) / (end - start))) : 0;
    await preview.view.post(scrollMessage(line + fraction));
  }

  /** Scrolls the source editor to the fractional line the page has at its top. */
  async function fromPage(preview: Preview, line: number) {
    const source = preview.source;
    if (source === null) return;
    const lines = await preview.document.buffer.lineCount();
    const whole = Math.min(Math.floor(line), lines - 1);
    const { start, end } = await lineRows(source.editor, whole, lines);
    const row = start + Math.min(1, line - whole) * (end - start);
    if (Math.abs((await source.editor.viewport()).top - row) < SAME_ROW) return;
    source.expected = row;
    await source.editor.scrollTo(row);
  }

  /** Makes the editor view `target` the one the preview's scrolling follows,
   * and brings the page to it. */
  async function follow(preview: Preview, target: ViewNodeTarget | null) {
    if (target === null || preview.closed || preview.following === target || preview.source?.target === target) return;
    preview.following = target;
    const editor = await workbench.editor(target).catch(() => null);
    const current = preview.following === target && !preview.closed;
    if (preview.following === target) preview.following = null;
    if (editor === null) return;
    const source: Source = { target, editor, viewport: null, expected: null };
    if (!current) {
      await detach(source);
      return;
    }
    const previous = preview.source;
    preview.source = source;
    if (previous !== null) await detach(previous);
    source.viewport = await editor.onDidChangeViewport((viewport) => quietly(toPage(preview, source, viewport)));
    if (preview.source !== source) {
      await detach(source);
      return;
    }
    await toPage(preview, source, await editor.viewport());
  }

  async function close(preview: Preview) {
    await quietly(preview.composite.close());
    await release(preview);
  }

  const open = (beside: boolean) => async (context: CommandContext) => {
    const buffer = await targetBuffer(context);
    if (buffer === null) commands.unavailable();
    const document = (await documents.list()).find((candidate) => candidate.buffer === buffer);
    if (document === undefined) commands.unavailable();
    const existing = previews.get(document.id);
    if (existing !== undefined) {
      await existing.composite.activate();
      await quietly(follow(existing, targetEditor(context)));
      return;
    }
    const workspace = await workspaces.get(context.target.windowTarget);
    const roots = pageRoots(document.resourceUri, workspace?.roots.map((root) => root.uri) ?? []);
    const view = await web.create({ html: PAGE, roots, remote: true });
    let composite: CompositeInstance;
    try {
      composite = await registration.open({
        title: previewTitle(document),
        icon: "markdown.preview",
        layout: { type: "column", children: [{ type: "web", view }] },
        ...(beside ? { beside: true } : {}),
      });
    } catch (error) {
      await quietly(view[Symbol.asyncDispose]());
      throw error;
    }
    const preview: Preview = {
      document, composite, view, changes: null, messages: null, timer: null, following: null, source: null, closed: false,
    };
    previews.set(document.id, preview);
    preview.changes = await document.buffer.onDidChange(() => schedule(preview));
    preview.messages = view.onMessage((message) => {
      const line = scrolledLine(message);
      if (line !== null) return quietly(fromPage(preview, line));
      const action = linkAction(message);
      if (action === null) return;
      return quietly(action.type === "external" ? workbench.openExternal(action.url) : documents.open(action.url));
    });
    await send(preview);
    await quietly(follow(preview, targetEditor(context)));
  };

  const registered = [
    await commands.register(OPEN_PREVIEW, open(false), {
      title: "Markdown: Open Preview",
      when: ["language:markdown"],
      description: "Show the rendered document in a tab that follows its edits.",
    }),
    await commands.register(OPEN_PREVIEW_TO_SIDE, open(true), {
      title: "Markdown: Open Preview to the Side",
      when: ["language:markdown"],
      description: "Show the rendered document in a tab beside the editor, following its edits.",
    }),
  ];

  // A saved-as document changes its title and resource, which the tab and
  // the page follow.
  const tracking = await documents.track(({ id }, tracked) => {
    tracked.onDidChange(async (now) => {
      const preview = previews.get(id);
      if (preview === undefined) return;
      const before = preview.document;
      preview.document = now;
      if (now.title !== before.title) await quietly(preview.composite.update({ title: previewTitle(now) }));
      if (now.resourceUri !== before.resourceUri) await quietly(send(preview));
    });
    tracked.onDidClose(async () => {
      const preview = previews.get(id);
      if (preview !== undefined) await close(preview);
    });
  });

  /** Whether the preview's tab is still shown. */
  async function shown(preview: Preview) {
    for (const window of await windows.list()) {
      if (windows.findView(window, preview.composite.target) !== null) return true;
    }
    return false;
  }

  // A tab closes without a notice, so each change of the tabs looks for
  // previews that went. A change of focus to an editor on a previewed
  // document makes it the one the preview follows.
  const observation = await workbench.observe(async (event) => {
    if (event.type !== "presentationsChanged" && event.type !== "windowClosed") return;
    for (const preview of [...previews.values()]) {
      void shown(preview).then((visible) => (visible ? undefined : release(preview))).catch(() => {});
    }
    if (event.type !== "presentationsChanged" || event.window.focusedView === null) return;
    const view = windows.findView(event.window, event.window.focusedView)?.view;
    const preview = view?.kind === "editor" && view.document !== null ? previews.get(view.document) : undefined;
    if (preview !== undefined) await quietly(follow(preview, event.window.focusedView));
  });

  return {
    async [Symbol.asyncDispose]() {
      await observation[Symbol.asyncDispose]();
      await tracking[Symbol.asyncDispose]();
      for (const command of registered) await command[Symbol.asyncDispose]();
      for (const preview of [...previews.values()]) await close(preview);
      await registration[Symbol.asyncDispose]();
    },
  };
}
