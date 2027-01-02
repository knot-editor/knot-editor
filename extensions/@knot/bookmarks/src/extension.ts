// The bundled bookmarks. A bookmark of an open file is a native mark that
// follows edits, painted as a dot in the gutter; a deletion of its text drops
// it. Commands toggle, remove, open, and step between bookmarks.
import {
  commands,
  documents,
  errorCode,
  files,
  icons,
  isGone,
  keymaps,
  platform,
  storage,
  windows,
  workbench,
  workspaces,
} from "knot";
import type { Buffer, BufferChange, CommandContext, ContributionCommand, DocumentId, DocumentInfo, EditorContribution, EditorViewState, Mark, ViewRegistration, ViewTarget, WindowTarget } from "knot";
import { defineColors, MARKER_COLOR } from "./colors.js";
import { bookmarks as contract } from "./contract.js";
import { applyRead, categorize, clampColumn, clampLine, follow, fromRecord, inFile, isGlobalName, moveFile, neighbor, offsetInText, place, RECORD_KEY, reread, restoreSaved, sameIdentity, toRecord, UNKNOWN_LINES, type Bookmark, type Category, type Lines, type Placement, type Read, type Span } from "./model.js";
import { bookmarkIds, childRows, parentIds, PICKER_REMOVE, PICKER_SECTIONS, pickerRows, REMOVE_ICON, VIEW_ID, type Badges } from "./rows.js";

export const TOGGLE = "bookmarks.toggle";
export const NEXT = "bookmarks.next";
export const PREVIOUS = "bookmarks.previous";
export const REMOVE = "bookmarks.remove";
export const OPEN = "bookmarks.open";
export const REMOVE_ALL = "bookmarks.remove-all";
export const SHOW = "bookmarks.show";

/** An open document with a file, and the marks of its bookmarks. */
type Live = {
  readonly id: DocumentId;
  uri: string;
  readonly buffer: Buffer;
  readonly marks: Map<string, Mark>;
  /** The lines the bookmarks are on. */
  lines: Lines;
  dirty: boolean;
  /** The revision of the saved text, or -1 when unknown. */
  savedRevision: number;
  /** The file's bookmarks as of the saved text, which closing without saving
   * returns to. */
  saved: Bookmark[];
  /** Operations on one document take turns. */
  turn: Promise<void>;
  /** Stops following the buffer's edits. */
  stop: AsyncDisposable | null;
};

let bookmarks: Bookmark[] = [];
let counter = 0;
const live = new Map<DocumentId, Live>();

const WRITE_DELAY_MS = 2000;
let written = "";

let refresh: () => Promise<void> = async () => undefined;
let refreshing = false;
let listed = "";

/** Loads the tool window's tree again, once at a time, when the bookmarks it
 * lists changed. */
function changed() {
  const now = JSON.stringify(bookmarks);
  if (now === listed) return;
  listed = now;
  if (refreshing) return;
  refreshing = true;
  void (async () => {
    try {
      let seen = "";
      while (seen !== listed) {
        seen = listed;
        await refresh();
      }
    } catch (error) {
      if (!isGone(error)) throw error;
    } finally {
      refreshing = false;
    }
  })();
}
let writeTimer: ReturnType<typeof setTimeout> | null = null;

/** Writes the bookmarks to storage if they changed since the last write. */
async function flush() {
  if (writeTimer !== null) clearTimeout(writeTimer);
  writeTimer = null;
  const record = toRecord(bookmarks);
  const json = JSON.stringify(record);
  if (json === written) return;
  const previous = written;
  written = json;
  try {
    await storage.write(RECORD_KEY, record);
  } catch (error) {
    // The next flush writes it again.
    if (written === json) written = previous;
    throw error;
  }
}

/** Writes the bookmarks soon, once edits stop for a moment. */
function scheduleWrite() {
  if (writeTimer !== null) clearTimeout(writeTimer);
  writeTimer = setTimeout(() => void flush().catch(() => undefined), WRITE_DELAY_MS);
}

/** Runs `work` after the document's earlier operations. */
function exclusive<T>(document: Live, work: () => Promise<T>): Promise<T> {
  const result = document.turn.then(work);
  document.turn = result.then(() => undefined, () => undefined);
  return result;
}

/** The byte offset of a line and column, clamped to the buffer as it is now. */
export async function offsetAt(buffer: Buffer, line: number, column: number): Promise<number> {
  const clamped = clampLine(line, await buffer.lineCount());
  const range = await buffer.lineRange(clamped);
  if (clamped !== line) return range.startByteOffset;
  return range.startByteOffset + clampColumn(column, range.endByteOffset - range.startByteOffset);
}

async function createMarkFor(document: Live, bookmark: Bookmark) {
  try {
    const mark = await document.buffer.createMark(await offsetAt(document.buffer, bookmark.line, bookmark.column));
    document.marks.set(bookmark.id, mark);
  } catch (error) {
    // An empty buffer has no position to mark; the bookmark keeps its place.
    if (errorCode(error) !== "InvalidRange") throw error;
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
  const spans = new Map<string, Span>();
  const lineCount = await buffer.lineCount();
  const updated = new Map<string, Read>();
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
    updated.set(bookmark.id, { line, column: offset - range.startByteOffset, text });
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
  // Lines read while an edit landed mix two revisions.
  const after = await buffer.snapshot({ startByteOffset: 0, endByteOffset: 0 });
  if (after.revision === revision) document.lines = reread(document.lines, { at: revision, spans });
  for (const [id, position] of updated) if (position === null) await dropMark(document, id);
  bookmarks = applyRead(bookmarks, document.uri, updated);
  if (after.revision === revision && revision === document.savedRevision) document.saved = inFile(bookmarks, document.uri);
  try {
    await buffer.contributions.replace(items, { ifRevision: revision });
  } catch (error) {
    // An edit raced the read; its own change syncs again.
    if (errorCode(error) !== "RevisionConflict") throw error;
  }
  scheduleWrite();
  changed();
}

/** Drops the bookmarks whose whole line `change` deleted. */
async function dropDeleted(document: Live, change: BufferChange) {
  const { gone, lines } = follow(document.lines, change);
  document.lines = lines;
  if (gone.length === 0) return;
  bookmarks = bookmarks.filter((bookmark) => !gone.includes(bookmark.id));
  for (const id of gone) await dropMark(document, id);
}

async function attach(info: DocumentInfo, uri: string): Promise<Live> {
  const document: Live = { id: info.id, uri, buffer: info.buffer, marks: new Map(), lines: UNKNOWN_LINES, dirty: info.dirty, savedRevision: info.dirty ? -1 : info.revision, saved: [], turn: Promise.resolve(), stop: null };
  live.set(info.id, document);
  document.stop = await info.buffer.onDidChange((change) =>
    exclusive(document, async () => {
      await dropDeleted(document, change);
      await sync(document);
    }).catch((error) => {
      if (!isGone(error)) throw error;
    }),
  );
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

/** The bookmark ID of a command's arguments: the gutter and the picker pass it
 * directly, and a row's activation wraps it with the gesture. */
function argumentId({ arguments: argument }: CommandContext): string | null {
  const given = argument as { id?: unknown; arguments?: { id?: unknown } } | null;
  const id = given?.id ?? given?.arguments?.id;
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
  // An uppercase bookmark moving here leaves its old file.
  for (const other of live.values()) {
    if (other === document || !other.marks.has(placed.id)) continue;
    void exclusive(other, async () => {
      await dropMark(other, placed.id);
      await sync(other);
    }).catch((error) => {
      if (!isGone(error)) throw error;
    });
  }
  await dropMark(document, placed.id);
  await createMarkFor(document, placed);
  await sync(document);
}

const LETTER = /^[a-zA-Z]$/;

/** `set` of the contract: a Vim mark at `offset` of an open file. */
async function setNamed({ name, uri, offset }: { name: string; uri: string; offset: number }) {
  const document = [...live.values()].find((candidate) => candidate.uri === uri);
  if (document === undefined || !LETTER.test(name)) return;
  await exclusive(document, async () => {
    await sync(document);
    await setAt(document, offset, name);
  });
  // A mark is set on purpose, so it is kept at once.
  await flush();
}

/** Where a named bookmark is, read from its mark in an open file and from
 * the file's text in a closed one; null when its text is gone. */
async function locate(bookmark: Bookmark) {
  const document = [...live.values()].find((candidate) => candidate.uri === bookmark.uri);
  if (document !== undefined) {
    const mark = document.marks.get(bookmark.id);
    const offset = mark === undefined ? await offsetAt(document.buffer, bookmark.line, bookmark.column) : await mark.position();
    if (offset === null) return null;
    const line = await document.buffer.lineAt(offset);
    const column = offset - (await document.buffer.lineRange(line)).startByteOffset;
    return { uri: bookmark.uri, offset, line, column };
  }
  try {
    const offset = offsetInText(await files.readText(bookmark.uri), bookmark.line, bookmark.column);
    return { uri: bookmark.uri, offset, line: bookmark.line, column: bookmark.column };
  } catch {
    return null;
  }
}

/** `get` of the contract. */
async function getNamed({ name, uri }: { name: string; uri: string }) {
  const bookmark = bookmarks.find((candidate) => candidate.name === name && (isGlobalName(name) || candidate.uri === uri));
  const found = bookmark === undefined ? null : await locate(bookmark);
  return found === null ? null : { uri: found.uri, offset: found.offset };
}

/** `remove` of the contract: the named bookmarks of the file `uri`, and the
 * uppercase ones wherever they are. */
async function removeNamed({ names, uri }: { names: readonly string[]; uri: string }) {
  const doomed = bookmarks.filter((bookmark) => bookmark.name !== undefined && names.includes(bookmark.name) && (isGlobalName(bookmark.name) || bookmark.uri === uri));
  for (const bookmark of doomed) await removeId(bookmark.id);
}

/** `list` of the contract: every named bookmark. */
async function listNamed() {
  const listed = [];
  for (const bookmark of bookmarks) {
    if (bookmark.name === undefined) continue;
    const found = await locate(bookmark);
    if (found !== null) listed.push({ name: bookmark.name, ...found });
  }
  return listed;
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

/** Remove on a click in the gutter. */
async function remove(context: CommandContext) {
  await removeId(argumentId(context));
}

/** Remove in the tool window: the action passes the `{ id }` of each row, and
 * a key passes nothing and means the selected bookmarks. */
async function removeInView({ arguments: args, target }: CommandContext) {
  const ids = Array.isArray(args)
    ? (args as { id: string }[]).map(({ id }) => id)
    : bookmarkIds((await workbench.treeSelection(target)).ids);
  if (ids.length === 0) return commands.unavailable();
  for (const id of ids) await removeId(id);
}

async function removeId(id: string | null) {
  const bookmark = bookmarks.find((candidate) => candidate.id === id);
  if (bookmark === undefined) return;
  const document = [...live.values()].find((candidate) => candidate.uri === bookmark.uri);
  if (document === undefined) {
    bookmarks = bookmarks.filter((candidate) => candidate.id !== bookmark.id);
    await flush();
    changed();
    return;
  }
  await exclusive(document, () => removeFrom(document, bookmark.id));
}

/** The badges of the projects owning the files of the bookmarks the window
 * lists under Other bookmarks; none without `@knot/projects`. */
async function badgesOf(currentUri: string | null, roots: readonly string[]): Promise<Badges> {
  const uris = [...new Set(categorize(bookmarks, currentUri, roots).other.map((bookmark) => bookmark.uri))];
  if (uris.length === 0) return new Map();
  try {
    const { projects } = await import("@knot/projects");
    const owners = await (await projects.client()).owners(uris);
    return new Map(uris.flatMap((uri, index) => (owners[index] === null || owners[index] === undefined ? [] : [[uri, owners[index]!.badge] as const])));
  } catch (error) {
    if (errorCode(error) === "ContractNotFound" || errorCode(error) === "PackageNotInstalled") return new Map();
    throw error;
  }
}

/** What a window lists: the file of its status editor (the focused editor,
 * else the last focused one while its tab is shown) and its roots. */
async function viewOf(window: WindowTarget) {
  const info = await windows.get(window);
  const view = info?.statusView ?? null;
  const id = info === null || view === null ? null : (windows.findView(info, view)?.view.document ?? null);
  const currentUri = id === null ? null : ([...live.values()].find((document) => document.id === id)?.uri ?? null);
  const workspace = await workspaces.get(window);
  return { currentUri, roots: (workspace?.roots ?? []).map((root) => root.uri) };
}

async function removeAll(context: CommandContext) {
  const category = (context.arguments as { category?: unknown } | null)?.category;
  if (category !== "current" && category !== "workspace" && category !== "other") return;
  const { currentUri, roots } = await viewOf(context.target.windowTarget);
  const doomed = categorize(bookmarks, currentUri, roots)[category as Category];
  for (const bookmark of doomed) await removeId(bookmark.id);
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
      if (offset !== null) await editor.setSelection({ anchor: offset, caret: offset }, { reveal: "center", jump: true });
    });
  };
}

async function open(context: CommandContext) {
  const bookmark = bookmarks.find((candidate) => candidate.id === argumentId(context));
  if (bookmark === undefined) return;
  const gesture = (context.arguments as { gesture?: unknown } | null)?.gesture;
  const { buffer } = await documents.load(bookmark.uri);
  const offset = await offsetAt(buffer, bookmark.line, bookmark.column);
  const opened = await documents.open(bookmark.uri, { selection: { anchor: offset, caret: offset }, reveal: "center" });
  const editor = await workbench.editor(opened.presentation.root.target);
  if (gesture === "enter" || gesture === "doubleClick") await editor.focus();
}

/** What the picker's previews replaced: the editor the picker opened over, and
 * the documents a preview opened that were not open before. */
type Origin = {
  readonly document: DocumentId;
  readonly uri: string | null;
  readonly state: EditorViewState;
  readonly before: ReadonlySet<DocumentId>;
  readonly opened: Map<DocumentId, ViewTarget>;
};

async function originOf(window: WindowTarget): Promise<Origin | null> {
  const info = await windows.get(window);
  const view = info?.statusView ?? null;
  const found = info === null || view === null ? null : windows.findView(info, view);
  if (found === null || found.view.document === null) return null;
  const editor = await workbench.editor(found.view.target);
  const uri = (await documents.get(found.view.document))?.resourceUri ?? null;
  const before = new Set((await documents.list()).map((document) => document.id));
  return { document: found.view.document, uri, state: await editor.viewState(), before, opened: new Map() };
}

/** Opens the bookmark in a preview tab with the caret on it, leaving the
 * picker's field focused. */
async function preview(window: WindowTarget, id: string, origin: Origin | null) {
  const bookmark = bookmarks.find((candidate) => candidate.id === id);
  if (bookmark === undefined) return;
  const opened = await documents.open(bookmark.uri, { target: window, preview: true, focus: false });
  if (origin !== null && !origin.before.has(opened.document.id)) origin.opened.set(opened.document.id, opened.presentation.target);
  const { buffer } = opened.presentation;
  if (buffer === null) return;
  const offset = await offsetAt(buffer, bookmark.line, bookmark.column);
  const editor = await workbench.editor(opened.presentation.root.target);
  await editor.setSelection({ anchor: offset, caret: offset }, { reveal: "center" });
}

/** Shows the original editor as it was and closes the tabs the previews
 * opened. A preview tab may have replaced the original's tab and closed its
 * document; the original then takes the preview's place. */
async function undoPreviews(window: WindowTarget, origin: Origin) {
  for (const target of origin.opened.values()) {
    try {
      await workbench.close(target);
    } catch (error) {
      // A later preview replaced the tab.
      if (errorCode(error) !== "InvalidTarget") throw error;
    }
  }
  origin.opened.clear();
  const alive = (await documents.get(origin.document)) !== null;
  const shown = alive
    ? await documents.present(origin.document, { target: window })
    : origin.uri === null
      ? null
      : await documents.open(origin.uri, { target: window, preview: true });
  if (shown === null) return;
  const editor = await workbench.editor(shown.presentation.root.target);
  await editor.restoreViewState(origin.state);
}

/** Lists the bookmarks in a picker. Remove reopens it with the same query. */
async function show(context: CommandContext) {
  const window = context.target.windowTarget;
  const origin = await originOf(window);
  let query = "";
  for (;;) {
    const { currentUri, roots } = await viewOf(window);
    const result = await workbench.showPicker({
      title: "Bookmarks",
      query,
      sections: PICKER_SECTIONS,
      badgeSide: "end",
      items: pickerRows(bookmarks, currentUri, roots, await badgesOf(currentUri, roots)),
      actions: [{ id: PICKER_REMOVE, label: "Remove" }],
      onHighlight: async (id) => {
        if (id !== null) await preview(window, id, origin);
      },
    });
    if (result.kind === "selected") {
      await open({ ...context, arguments: { id: result.id, gesture: "enter" } });
    } else if (result.kind === "action" && result.action === PICKER_REMOVE) {
      await removeId(result.id);
      query = result.query;
      continue;
    } else if (origin !== null) {
      await undoPreviews(window, origin);
    }
    return;
  }
}

/** Shows the bookmarks in a tool window that follows each window's editor and
 * roots. */
async function registerView(): Promise<ViewRegistration> {
  await icons.define("tool.builtin.bookmarks", { lucide: "bookmark" });
  await icons.define(REMOVE_ICON, { lucide: "x" });
  const view = await workbench.registerView({
    id: VIEW_ID,
    title: "Bookmarks",
    content: {
      kind: "tree",
      provider: {
        async getChildren(parentId, context) {
          const { currentUri, roots } = await viewOf(context.window);
          return childRows(bookmarks, currentUri, roots, parentId, await badgesOf(currentUri, roots));
        },
      },
    },
    placement: { location: "rightBottom", visible: false },
  });
  const shown = new Map<WindowTarget, string>();
  // Loads a window's tree again when what it categorizes by moved.
  const follow = async (window: WindowTarget) => {
    const { currentUri, roots } = await viewOf(window);
    const key = JSON.stringify([currentUri, roots]);
    if (shown.get(window) === key) return;
    shown.set(window, key);
    await view.invalidate(null, window);
    // Rows already loaded keep their children, so reload those too.
    for (const id of parentIds(bookmarks)) await view.invalidate(id, window).catch(() => undefined);
  };
  refresh = async () => {
    shown.clear();
    for (const window of [...windowTargets]) await follow(window).catch((error) => {
      if (!isGone(error)) throw error;
    });
  };
  const observation = await workbench.observe(async (event) => {
    try {
      switch (event.type) {
        case "windowOpened":
        case "presentationsChanged":
          windowTargets.add(event.window.target);
          await follow(event.window.target);
          break;
        case "workspaceChanged":
          await follow(event.workspace.window);
          break;
        case "windowClosed":
          windowTargets.delete(event.window);
          shown.delete(event.window);
          break;
      }
    } catch (error) {
      if (!isGone(error)) throw error;
    }
  });
  for (const window of observation.snapshot.windows) windowTargets.add(window.target);
  return view;
}

const windowTargets = new Set<WindowTarget>();

export async function start() {
  await defineColors();
  await commands.register(TOGGLE, toggle, { title: "Toggle Bookmark" });
  await commands.register(NEXT, step("next"), { title: "Next Bookmark" });
  await commands.register(PREVIOUS, step("previous"), { title: "Previous Bookmark" });
  await commands.register(REMOVE, remove, { title: "Remove Bookmark", palette: false });
  await commands.register(SHOW, show, { title: "Show Bookmarks" });
  await commands.register(OPEN, open, { title: "Open Bookmark", palette: false });
  await commands.register(REMOVE_ALL, removeAll, { title: "Remove All Bookmarks", palette: false });
  const mod = platform === "macos" ? "cmd" : "ctrl";
  keymaps.bind(`${mod}-alt-k`, TOGGLE, { view: "editor" });
  keymaps.bind(`${mod}-alt-l`, NEXT, { view: "editor" });
  keymaps.bind(`${mod}-alt-j`, PREVIOUS, { view: "editor" });
  keymaps.bind(`${mod}-f3`, SHOW, { view: "editor" });

  const stored = await storage.read(RECORD_KEY);
  if (stored.found) {
    written = JSON.stringify(stored.value);
    bookmarks = fromRecord(stored.value).map((placement) => ({ ...placement, id: `bookmark-${++counter}` }));
  }

  await registerView();
  await commands.registerForView(VIEW_ID, REMOVE, removeInView);
  keymaps.bind("delete", REMOVE, { view: VIEW_ID });
  if (platform === "macos") keymaps.bind("cmd-backspace", REMOVE, { view: VIEW_ID });
  await documents.track(async (info, tracked) => {
    let document: Live | null = null;
    const attachOnce = async (now: DocumentInfo) => {
      if (now.resourceUri !== null && document === null) document = await attach(now, now.resourceUri);
    };
    await attachOnce(info);
    tracked.onDidChange((now, before) => {
      const current = document;
      if (current === null) return attachOnce(now);
      return exclusive(current, async () => {
        if (now.resourceUri !== null && now.resourceUri !== before.resourceUri) {
          bookmarks = moveFile(bookmarks, current.uri, now.resourceUri);
          current.uri = now.resourceUri;
          await sync(current);
        }
        current.dirty = now.dirty;
        if (!now.dirty) {
          current.savedRevision = now.revision;
          current.saved = inFile(bookmarks, current.uri);
        }
        // A save or a revert settles the stored positions.
        await flush();
      }).catch((error) => {
        if (!isGone(error)) throw error;
      });
    });
    tracked.onDidClose(async () => {
      const current = document;
      if (current === null) return;
      try {
        await current.stop?.[Symbol.asyncDispose]();
      } catch (error) {
        if (!isGone(error)) throw error;
      }
      live.delete(info.id);
      // Closing a dirty document discards its unsaved edits.
      await exclusive(current, async () => {
        if (current.dirty) bookmarks = restoreSaved(bookmarks, current.uri, current.saved);
      });
      changed();
      await flush();
    });
  });
  await contract.serve({ set: setNamed, get: getNamed, remove: removeNamed, list: listNamed });
}
