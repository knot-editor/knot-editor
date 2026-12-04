// The bundled bookmarks. A bookmark of an open file is a native mark that
// follows edits, painted as a dot in the gutter; a deletion of its text drops
// it. Commands toggle, remove, open, and step between bookmarks.
import { commands, documents, keymaps, windows } from "knot";
import type { Buffer, CommandContext, ContributionCommand, DocumentId, DocumentInfo, EditorContribution, Mark, TextEdit } from "knot";
import { workbench } from "knot";
import { defineColors, MARKER_COLOR } from "./colors.js";
import { deletesLine, inFile, neighbor, place, sameIdentity, type Bookmark, type Placement, type Span } from "./model.js";

export const TOGGLE = "bookmarks.toggle";
export const NEXT = "bookmarks.next";
export const PREVIOUS = "bookmarks.previous";
export const REMOVE = "bookmarks.remove";
export const OPEN = "bookmarks.open";

/** An open document with a file, and the marks of its bookmarks. */
type Live = {
  readonly id: DocumentId;
  uri: string;
  readonly buffer: Buffer;
  readonly marks: Map<string, Mark>;
  /** The lines the bookmarks were on at revision `synced`. */
  spans: Map<string, Span>;
  synced: number;
  /** Operations on one document take turns. */
  turn: Promise<void>;
};

let bookmarks: Bookmark[] = [];
let counter = 0;
const live = new Map<DocumentId, Live>();

function isGone(error: unknown) {
  const code = (error as { code?: string }).code;
  return code === "InvalidTarget" || code === "BufferClosed" || code === "Cancelled";
}

function code(error: unknown) {
  return (error as { code?: string }).code;
}

/** Runs `work` after the document's earlier operations. */
function exclusive<T>(document: Live, work: () => Promise<T>): Promise<T> {
  const result = document.turn.then(work);
  document.turn = result.then(() => undefined, () => undefined);
  return result;
}

/** The byte offset of a line and column, clamped to the buffer as it is now. */
export async function offsetAt(buffer: Buffer, line: number, column: number): Promise<number> {
  const last = (await buffer.lineCount()) - 1;
  const range = await buffer.lineRange(Math.min(line, last));
  if (line > last) return range.startByteOffset;
  const wanted = range.startByteOffset + column;
  return wanted <= range.endByteOffset ? wanted : range.startByteOffset;
}

async function createMarkFor(document: Live, bookmark: Bookmark) {
  try {
    const mark = await document.buffer.createMark(await offsetAt(document.buffer, bookmark.line, bookmark.column));
    document.marks.set(bookmark.id, mark);
  } catch (error) {
    // An empty buffer has no position to mark; the bookmark keeps its place.
    if (code(error) !== "InvalidRange") throw error;
  }
}

async function dropMark(document: Live, id: string) {
  const mark = document.marks.get(id);
  document.marks.delete(id);
  if (mark !== undefined) await mark[Symbol.asyncDispose]();
}

/** Reads each bookmark's mark back into the list, drops those whose text was
 * deleted, and repaints the gutter. */
async function sync(document: Live) {
  const { buffer } = document;
  const { revision } = await buffer.snapshot({ startByteOffset: 0, endByteOffset: 0 });
  document.synced = revision;
  const spans = new Map<string, Span>();
  const lineCount = await buffer.lineCount();
  const updated = new Map<string, Bookmark | null>();
  const items: EditorContribution[] = [];
  for (const bookmark of bookmarks.filter((candidate) => candidate.uri === document.uri)) {
    const mark = document.marks.get(bookmark.id);
    if (mark === undefined) continue;
    const offset = await mark.position();
    if (offset === null) {
      updated.set(bookmark.id, null);
      continue;
    }
    const line = await buffer.lineAt(offset);
    const range = await buffer.lineRange(line);
    const text = (await buffer.snapshot(range)).text;
    spans.set(bookmark.id, {
      start: range.startByteOffset,
      end: line + 1 < lineCount ? (await buffer.lineRange(line + 1)).startByteOffset : range.endByteOffset,
    });
    updated.set(bookmark.id, { ...bookmark, line, column: offset - range.startByteOffset, text });
    const command: ContributionCommand = { name: REMOVE, arguments: { id: bookmark.id } };
    items.push({
      range: { startByteOffset: offset, endByteOffset: offset },
      gutter: {
        color: MARKER_COLOR,
        style: "dot",
        ...(bookmark.name === undefined ? {} : { hover: bookmark.name }),
      },
      command,
    });
  }
  document.spans = spans;
  for (const [id, replacement] of updated) if (replacement === null) await dropMark(document, id);
  bookmarks = bookmarks.flatMap((bookmark) => {
    const replacement = updated.get(bookmark.id);
    return replacement === undefined ? [bookmark] : replacement === null ? [] : [replacement];
  });
  try {
    await buffer.contributions.replace(items, { ifRevision: revision });
  } catch (error) {
    // An edit raced the read; its own change syncs again.
    if (code(error) !== "RevisionConflict") throw error;
  }
}

/** Drops the bookmarks whose whole line `edits` deleted. */
async function dropDeleted(document: Live, edits: readonly TextEdit[]) {
  const gone = [...document.spans].filter(([, span]) => deletesLine(edits, span)).map(([id]) => id);
  if (gone.length === 0) return;
  bookmarks = bookmarks.filter((bookmark) => !gone.includes(bookmark.id));
  for (const id of gone) await dropMark(document, id);
}

async function attach(info: DocumentInfo, uri: string): Promise<Live> {
  const document: Live = { id: info.id, uri, buffer: info.buffer, marks: new Map(), spans: new Map(), synced: -1, turn: Promise.resolve() };
  live.set(info.id, document);
  await exclusive(document, async () => {
    for (const bookmark of bookmarks.filter((candidate) => candidate.uri === uri)) await createMarkFor(document, bookmark);
    await sync(document);
  });
  return document;
}

/** The document of the editor a command was invoked on, or null. */
async function documentOf({ target }: CommandContext): Promise<Live | null> {
  if (target.focusedView === null) return null;
  const info = await windows.get(target.windowTarget);
  const id = info === null ? null : (windows.findView(info, target.focusedView)?.view.document ?? null);
  return id === null ? null : (live.get(id) ?? null);
}

function argumentId({ arguments: argument }: CommandContext): string | null {
  const id = (argument as { id?: unknown } | null)?.id;
  return typeof id === "string" ? id : null;
}

/** Adds the bookmark, or moves the one of the same identity, at `offset`. */
async function setAt(document: Live, offset: number, name?: string) {
  const line = await document.buffer.lineAt(offset);
  const range = await document.buffer.lineRange(line);
  const text = (await document.buffer.snapshot(range)).text;
  const column = name === undefined ? 0 : offset - range.startByteOffset;
  const placement: Placement = { uri: document.uri, line, column, text, ...(name === undefined ? {} : { name }) };
  bookmarks = place(bookmarks, placement, `bookmark-${++counter}`);
  const placed = bookmarks.find((bookmark) => sameIdentity(bookmark, placement))!;
  await dropMark(document, placed.id);
  await createMarkFor(document, placed);
  await sync(document);
}

async function toggle(context: CommandContext) {
  const document = await documentOf(context);
  if (document === null || context.editor === null) return;
  await exclusive(document, async () => {
    await sync(document);
    const { caret } = await context.editor!.selection();
    const line = await document.buffer.lineAt(caret);
    const existing = bookmarks.find((bookmark) => bookmark.uri === document.uri && bookmark.name === undefined && bookmark.line === line);
    if (existing !== undefined) {
      await removeFrom(document, existing.id);
      return;
    }
    const range = await document.buffer.lineRange(line);
    await setAt(document, range.startByteOffset);
  });
}

async function removeFrom(document: Live, id: string) {
  bookmarks = bookmarks.filter((bookmark) => bookmark.id !== id);
  await dropMark(document, id);
  await sync(document);
}

async function remove(context: CommandContext) {
  const id = argumentId(context);
  const bookmark = bookmarks.find((candidate) => candidate.id === id);
  if (bookmark === undefined) return;
  const document = [...live.values()].find((candidate) => candidate.uri === bookmark.uri);
  if (document === undefined) {
    bookmarks = bookmarks.filter((candidate) => candidate.id !== bookmark.id);
    return;
  }
  await exclusive(document, () => removeFrom(document, bookmark.id));
}

function step(direction: "next" | "previous") {
  return async (context: CommandContext) => {
    const document = await documentOf(context);
    if (document === null || context.editor === null) return;
    const editor = context.editor;
    await exclusive(document, async () => {
      await sync(document);
      const { caret } = await editor.selection();
      const line = await document.buffer.lineAt(caret);
      const target = neighbor(inFile(bookmarks, document.uri), line, direction);
      const mark = target === null ? undefined : document.marks.get(target.id);
      const offset = mark === undefined ? null : await mark.position();
      if (offset !== null) await editor.setSelection({ anchor: offset, caret: offset }, { reveal: "center" });
    });
  };
}

async function open(context: CommandContext) {
  const bookmark = bookmarks.find((candidate) => candidate.id === argumentId(context));
  if (bookmark === undefined) return;
  const opened = await documents.open(bookmark.uri);
  const { buffer } = opened.presentation;
  if (buffer === null) return;
  const offset = await offsetAt(buffer, bookmark.line, bookmark.column);
  const editor = await workbench.editor(opened.presentation.root.target);
  await editor.setSelection({ anchor: offset, caret: offset }, { reveal: "center" });
}

export async function start() {
  await defineColors();
  await commands.register(TOGGLE, toggle, { title: "Toggle Bookmark" });
  await commands.register(NEXT, step("next"), { title: "Next Bookmark" });
  await commands.register(PREVIOUS, step("previous"), { title: "Previous Bookmark" });
  await commands.register(REMOVE, remove, { title: "Remove Bookmark", palette: false });
  await commands.register(OPEN, open, { title: "Open Bookmark", palette: false });
  keymaps.bind("cmd-alt-k", TOGGLE, { view: "editor" });
  keymaps.bind("cmd-alt-l", NEXT, { view: "editor" });
  keymaps.bind("cmd-alt-j", PREVIOUS, { view: "editor" });

  await documents.track(async (info, tracked) => {
    if (info.resourceUri === null) return;
    const document = await attach(info, info.resourceUri);
    const change = await info.buffer.onDidChange((change) =>
      exclusive(document, async () => {
        if (change.beforeRevision === document.synced) await dropDeleted(document, change.edits);
        await sync(document);
      }).catch((error) => {
        if (!isGone(error)) throw error;
      }),
    );
    tracked.onDidClose(async () => {
      await change[Symbol.asyncDispose]();
      live.delete(info.id);
    });
  });
}
