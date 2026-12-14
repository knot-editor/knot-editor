// The Markdown preview: a composite tab whose web page renders a document's
// text, sent again after each edit. A document has at most one preview:
// opening it again shows the existing tab, and closing the document closes
// its preview.
import { commands, documents, icons, web, windows, workbench, workspaces } from "knot";
import type { Buffer, CommandContext, CompositeInstance, Disposable, DocumentId, DocumentInfo, ExtensionWebView, JsonValue } from "knot";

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
<script src="assets/preview.js"></script>
</body>
</html>
`;

/** The message that has the page render a document's text. */
export function renderMessage(text: string, documentUri: string | null): JsonValue {
  return { type: "render", text, documentUri };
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

type Preview = {
  document: DocumentInfo;
  composite: CompositeInstance;
  view: ExtensionWebView;
  changes: Disposable | null;
  links: Disposable | null;
  timer: ReturnType<typeof setTimeout> | null;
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
    await quietly(preview.links?.[Symbol.asyncDispose]());
    await quietly(preview.view[Symbol.asyncDispose]());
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
    const preview: Preview = { document, composite, view, changes: null, links: null, timer: null, closed: false };
    previews.set(document.id, preview);
    preview.changes = await document.buffer.onDidChange(() => schedule(preview));
    preview.links = view.onMessage((message) => {
      const action = linkAction(message);
      if (action === null) return;
      return quietly(action.type === "external" ? workbench.openExternal(action.url) : documents.open(action.url));
    });
    await send(preview);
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

  // A tab closes without a notice, so each change of the tabs looks for previews that went.
  const observation = await workbench.observe((event) => {
    if (event.type !== "presentationsChanged" && event.type !== "windowClosed") return;
    for (const preview of [...previews.values()]) {
      void shown(preview).then((visible) => (visible ? undefined : release(preview))).catch(() => {});
    }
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
