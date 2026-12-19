// The Markdown preview: a composite tab whose web page renders a document's
// text, sent again after each edit. A document has at most one preview:
// opening it again shows the existing tab. Closing the document leaves its
// preview showing the last text until the document's file is opened again,
// which the preview follows anew. The page and the last focused editor on the document follow
// each other's scrolling.
import { commands, documents, icons, web, windows, workbench, workspaces } from "knot";
import type {
  Buffer, CommandContext, CompositeInstance, Disposable, DocumentId, DocumentInfo, EditorHandle, ExtensionWebView, JsonValue,
  ViewNodeTarget, Viewport, WindowTarget,
} from "knot";

export const OPEN_PREVIEW = "markdown.openPreview";
export const OPEN_PREVIEW_TO_SIDE = "markdown.openPreviewToSide";
export const SHOW_SOURCE = "markdown.showSource";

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
<div id="notice" hidden>Remote images blocked · <button type="button">Trust folder</button></div>
<main id="content"></main>
<script src="assets/links.js"></script>
<script src="assets/scroll.js"></script>
<script src="assets/preview.js"></script>
</body>
</html>
`;

/** The message that has the page render a document's text. */
export function renderMessage(text: string, documentUri: string | null, trusted: boolean): JsonValue {
  return { type: "render", text, documentUri, trusted };
}

/** Whether a message from the page asks to trust the document's folder. */
export function trustRequested(message: JsonValue): boolean {
  if (typeof message !== "object" || message === null || Array.isArray(message)) return false;
  return (message as { readonly [key: string]: JsonValue }).type === "trust";
}

/** The folder of a file document, which a trust decision covers; null for a
 * document with no folder. */
export function documentFolder(documentUri: string | null): string | null {
  if (documentUri === null || !documentUri.startsWith("file:")) return null;
  const folder = documentUri.slice(0, documentUri.lastIndexOf("/"));
  return folder === "" ? null : folder;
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

/** How far apart two lines may be and still count as the same scroll: the
 * editor keeps its scroll in single precision. */
const SAME_LINE = 1e-3;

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
  const folder = documentFolder(documentUri);
  return [...new Set([...(folder === null ? [] : [folder]), ...workspaceRoots])];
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
  /** The fractional line the preview scrolled the editor to, whose viewport
   * change is not sent back to the page. */
  expected: number | null;
};

type Preview = {
  document: DocumentInfo;
  composite: CompositeInstance;
  view: ExtensionWebView;
  /** The window the preview opened in, which a trust prompt names. */
  window: WindowTarget;
  /** The resources the page may read. */
  roots: readonly string[];
  /** Whether the page may load remote images: the document's folder is
   * trusted, or the document has no folder. */
  trusted: boolean;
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
  /** Previews whose document closed, waiting for its file to open again. */
  const orphans = new Set<Preview>();
  const every = () => [...previews.values(), ...orphans];

  async function send(preview: Preview) {
    const { text } = await preview.document.buffer.snapshot();
    if (preview.closed) return;
    await quietly(preview.view.post(renderMessage(text, preview.document.resourceUri, preview.trusted)));
  }

  async function trustOf(document: DocumentInfo): Promise<boolean> {
    const folder = documentFolder(document.resourceUri);
    return folder === null || (await workspaces.isTrusted(folder).catch(() => false));
  }

  /** Handles what the page reports: scrolling, links, and the trust action. */
  function listen(preview: Preview, view: ExtensionWebView): Disposable {
    return view.onMessage((message) => {
      const line = scrolledLine(message);
      if (line !== null) return quietly(fromPage(preview, line));
      if (trustRequested(message)) {
        const folder = documentFolder(preview.document.resourceUri);
        return folder === null ? undefined : quietly(workspaces.requestTrust(folder, { target: preview.window }));
      }
      const action = linkAction(message);
      if (action === null) return;
      return quietly(action.type === "external" ? workbench.openExternal(action.url) : documents.open(action.url));
    });
  }

  /** Brings the page in line with the folder's trust: a change of trust
   * replaces the page with one that loads remote images or none. */
  async function reconcile(preview: Preview) {
    const trusted = await trustOf(preview.document);
    if (preview.closed || trusted === preview.trusted) return;
    const view = await web.create({ html: PAGE, roots: preview.roots, remote: trusted });
    const old = preview.view;
    try {
      await preview.composite.update({ layout: { type: "column", children: [{ type: "web", view }] } });
    } catch (error) {
      await quietly(view[Symbol.asyncDispose]());
      throw error;
    }
    await quietly(preview.messages?.[Symbol.asyncDispose]());
    preview.view = view;
    preview.trusted = trusted;
    preview.messages = listen(preview, view);
    await quietly(old[Symbol.asyncDispose]());
    const source = preview.source;
    await send(preview);
    if (source !== null && preview.source === source) await quietly(toPage(preview, source, await source.editor.viewport()));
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
    orphans.delete(preview);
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
    if (preview.source !== source) return;
    if (expected !== null && Math.abs(viewport.line - expected) < SAME_LINE) return;
    await preview.view.post(scrollMessage(viewport.line));
  }

  /** Scrolls the source editor to the fractional line the page has at its top. */
  async function fromPage(preview: Preview, line: number) {
    const source = preview.source;
    if (source === null) return;
    source.expected = line;
    await source.editor.scrollToLine(line);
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

  /** Has the preview follow `document`, which it renders at once. */
  async function attach(preview: Preview, document: DocumentInfo) {
    preview.document = document;
    previews.set(document.id, preview);
    orphans.delete(preview);
    preview.changes = await document.buffer.onDidChange(() => schedule(preview));
    await send(preview);
  }

  /** Stops following a closed document, leaving the page as it is. */
  async function orphan(preview: Preview) {
    if (preview.closed) return;
    if (previews.get(preview.document.id) === preview) previews.delete(preview.document.id);
    if (preview.timer !== null) clearTimeout(preview.timer);
    preview.timer = null;
    await quietly(preview.changes?.[Symbol.asyncDispose]());
    preview.changes = null;
    if (preview.source !== null) await detach(preview.source);
    preview.source = null;
    orphans.add(preview);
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
    const trusted = await trustOf(document);
    const view = await web.create({ html: PAGE, roots, remote: trusted });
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
      document, composite, view, window: context.target.windowTarget, roots, trusted, changes: null, messages: null, timer: null, following: null, source: null, closed: false,
    };
    preview.messages = listen(preview, view);
    await attach(preview, document);
    await quietly(follow(preview, targetEditor(context)));
  };

  /** Shows the editor of the document whose preview tab the command ran in,
   * opening the document again when its editor tab was closed. */
  async function showSource({ target }: CommandContext) {
    for (const preview of every()) {
      if ((await preview.composite.currentTarget()) !== target.viewTarget) continue;
      const { id, resourceUri } = preview.document;
      try {
        await documents.present(id, { target: target.windowTarget });
      } catch (error) {
        if (resourceUri === null) throw error;
        await documents.open(resourceUri, { target: target.windowTarget });
      }
      return;
    }
    commands.unavailable();
  }

  const registered = [
    await commands.register(SHOW_SOURCE, showSource, {
      title: "Markdown: Show Source",
      when: ["view:web"],
      description: "Show the editor of the document a preview tab renders.",
    }),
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
  const tracking = await documents.track(async (info, tracked) => {
    const { id } = info;
    const waiting = info.resourceUri === null ? undefined : every().find((p) => !p.closed && p.changes === null && p.document.resourceUri === info.resourceUri);
    if (waiting !== undefined) await quietly(attach(waiting, info));
    tracked.onDidChange(async (now) => {
      const preview = previews.get(id);
      if (preview === undefined) return;
      const before = preview.document;
      preview.document = now;
      if (now.title !== before.title) await quietly(preview.composite.update({ title: previewTitle(now) }));
      if (now.resourceUri !== before.resourceUri) await quietly(reconcile(preview).then(() => send(preview)));
    });
    tracked.onDidClose(async () => {
      const preview = previews.get(id);
      if (preview !== undefined) await orphan(preview);
    });
  });

  // A tab closes without a notice, so each change of the tabs looks for
  // previews that went. A change of focus to an editor on a previewed
  // document makes it the one the preview follows.
  const observation = await workbench.observe(async (event) => {
    if (event.type === "trustChanged") {
      for (const preview of every()) await quietly(reconcile(preview));
      return;
    }
    if (event.type !== "presentationsChanged" && event.type !== "windowClosed") return;
    for (const preview of every()) {
      void preview.composite.currentTarget().then((now) => (now !== null ? undefined : release(preview))).catch(() => {});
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
      for (const preview of every()) await close(preview);
      await registration[Symbol.asyncDispose]();
    },
  };
}
