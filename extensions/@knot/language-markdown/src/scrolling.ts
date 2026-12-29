// The page of a preview and the last focused editor on its document follow
// each other's scrolling.
import type { Disposable, EditorHandle, ExtensionWebView, JsonValue, ViewNodeTarget, Viewport } from "knot";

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

/** The editor a preview's scrolling follows. */
export type Source = {
  target: ViewNodeTarget;
  editor: EditorHandle;
  viewport: Disposable | null;
  /** The fractional line the preview scrolled the editor to, whose viewport
   * change is not sent back to the page. */
  expected: number | null;
};

/** What of a preview its scrolling needs. */
export type Followed = {
  view: Pick<ExtensionWebView, "post">;
  /** The editor being attached as the source, while it is. */
  following: ViewNodeTarget | null;
  source: Source | null;
  closed: boolean;
};

export async function quietly(work: PromiseLike<unknown> | undefined) {
  try {
    await work;
  } catch {
    // The preview or its document is already gone.
  }
}

export async function detach(source: Source) {
  await quietly(source.viewport?.[Symbol.asyncDispose]());
  await quietly(source.editor[Symbol.asyncDispose]());
}

/** Sends the fractional line at the top of the source editor to the page. */
export async function toPage(preview: Followed, source: Source, viewport: Viewport) {
  const expected = source.expected;
  source.expected = null;
  if (preview.source !== source) return;
  if (expected !== null && Math.abs(viewport.line - expected) < SAME_LINE) return;
  await preview.view.post(scrollMessage(viewport.line));
}

/** Scrolls the source editor to the fractional line the page has at its top. */
export async function fromPage(preview: Followed, line: number) {
  const source = preview.source;
  if (source === null) return;
  source.expected = line;
  await source.editor.scrollToLine(line);
}

/** Makes the editor view `target` the one the preview's scrolling follows,
 * and brings the page to it. */
export async function follow(
  preview: Followed,
  target: ViewNodeTarget | null,
  open: (target: ViewNodeTarget) => Promise<EditorHandle>,
) {
  if (target === null || preview.closed || preview.following === target || preview.source?.target === target) return;
  preview.following = target;
  const editor = await open(target).catch(() => null);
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
