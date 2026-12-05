// The bookmark list and the rules that need no editor: what makes two
// bookmarks the same one, which neighbors a line has, and how bookmarks fall
// into the categories a window lists.

/** A bookmarked position. `text` is the line's text when last seen. `name` is
 * set only for Vim's letter marks. */
export type Bookmark = {
  readonly id: string;
  readonly uri: string;
  readonly line: number;
  readonly column: number;
  readonly text: string;
  readonly name?: string;
};

export type Placement = Omit<Bookmark, "id">;

/** Whether two bookmarks are one: an unnamed bookmark is a line of a file, a
 * lowercase name is unique per file, and an uppercase name is unique across
 * all files. */
export function sameIdentity(a: Placement, b: Placement): boolean {
  if (a.name === undefined || b.name === undefined) {
    return a.name === b.name && a.uri === b.uri && a.line === b.line;
  }
  if (isGlobalName(a.name) || isGlobalName(b.name)) return a.name === b.name;
  return a.name === b.name && a.uri === b.uri;
}

export function isGlobalName(name: string): boolean {
  return name >= "A" && name <= "Z";
}

/** The list with `placement` in it: an existing bookmark of the same identity
 * moves there and keeps its ID, otherwise `id` is added at the end. */
export function place(list: readonly Bookmark[], placement: Placement, id: string): Bookmark[] {
  const at = list.findIndex((bookmark) => sameIdentity(bookmark, placement));
  if (at < 0) return [...list, { ...placement, id }];
  return list.map((bookmark, index) => (index === at ? { ...placement, id: bookmark.id } : bookmark));
}

/** The bookmarks of `uri` in line order. */
export function inFile(list: readonly Bookmark[], uri: string): Bookmark[] {
  return list
    .filter((bookmark) => bookmark.uri === uri)
    .sort((a, b) => a.line - b.line || a.column - b.column);
}

/** The bookmarks after unsaved edits to `uri` are discarded: those `saved`
 * lists return to where they were in the saved text. */
export function restoreSaved(list: readonly Bookmark[], uri: string, saved: readonly Bookmark[]): Bookmark[] {
  const before = new Map(saved.map((bookmark) => [bookmark.id, bookmark]));
  return list.map((bookmark) => {
    const old = bookmark.uri === uri ? before.get(bookmark.id) : undefined;
    return old === undefined ? bookmark : { ...bookmark, line: old.line, column: old.column, text: old.text };
  });
}

/** The bookmarks after the file at `from` becomes `to`. Those `to` had marked
 * its replaced content, so they go. */
export function moveFile(list: readonly Bookmark[], from: string, to: string): Bookmark[] {
  return list.flatMap((bookmark) => (bookmark.uri === to ? [] : bookmark.uri === from ? [{ ...bookmark, uri: to }] : [bookmark]));
}

/** Where a bookmark was read in its file; null when its text was deleted. */
export type Read = Pick<Bookmark, "line" | "column" | "text"> | null;

/** The list with the positions read from `uri` applied. A bookmark that left
 * the file while it was read keeps its new place. */
export function applyRead(list: readonly Bookmark[], uri: string, read: ReadonlyMap<string, Read>): Bookmark[] {
  return list.flatMap((bookmark) => {
    const position = bookmark.uri === uri ? read.get(bookmark.id) : undefined;
    if (position === undefined) return [bookmark];
    return position === null ? [] : [{ ...bookmark, ...position }];
  });
}

/** The bookmark after (or before) `line` among those of one file, wrapping
 * around; null when the file has none. A bookmark on `line` itself is skipped
 * unless it is the only one. */
export function neighbor(inOrder: readonly Bookmark[], line: number, direction: "next" | "previous"): Bookmark | null {
  if (inOrder.length === 0) return null;
  if (direction === "next") {
    return inOrder.find((bookmark) => bookmark.line > line) ?? inOrder[0]!;
  }
  return [...inOrder].reverse().find((bookmark) => bookmark.line < line) ?? inOrder[inOrder.length - 1]!;
}

export type Category = "current" | "workspace" | "other";

export const CATEGORIES: readonly Category[] = ["current", "workspace", "other"];

/** Whether `uri` lies under `root`. */
function under(uri: string, root: string): boolean {
  const base = root.endsWith("/") ? root : `${root}/`;
  return uri.startsWith(base);
}

/** The category of a bookmark for a window showing `currentUri` with `roots`. */
export function categoryOf(bookmark: Bookmark, currentUri: string | null, roots: readonly string[]): Category {
  if (bookmark.uri === currentUri) return "current";
  return roots.some((root) => under(bookmark.uri, root)) ? "workspace" : "other";
}

/** The bookmarks by category, each in file then line order; empty categories
 * are present and empty. */
export function categorize(
  list: readonly Bookmark[],
  currentUri: string | null,
  roots: readonly string[],
): Record<Category, Bookmark[]> {
  const result: Record<Category, Bookmark[]> = { current: [], workspace: [], other: [] };
  const sorted = [...list].sort((a, b) => (a.uri < b.uri ? -1 : a.uri > b.uri ? 1 : a.line - b.line || a.column - b.column));
  for (const bookmark of sorted) result[categoryOf(bookmark, currentUri, roots)].push(bookmark);
  return result;
}

/** The offsets a bookmarked line covers, its line break included. */
export type Span = { readonly start: number; readonly end: number };

/** Whether one of `edits` (in the coordinates `span` is in) replaces the whole
 * of the line, as deleting it does. A mark does not vanish when a deletion
 * starts at it, so a bookmark at the start of a deleted line needs this. */
export function deletesLine(edits: readonly { readonly range: { readonly startByteOffset: number; readonly endByteOffset: number } }[], span: Span): boolean {
  return span.end > span.start && edits.some(({ range }) => range.startByteOffset <= span.start && range.endByteOffset >= span.end);
}

type Edit = { readonly range: { readonly startByteOffset: number; readonly endByteOffset: number }; readonly text: string };

/** Where `offset` lands after `edits`. An offset inside a replaced range
 * moves to its start, and with `after` to the end of its replacement, as does
 * an offset where text is inserted. */
function mapOffset(edits: readonly Edit[], offset: number, after: boolean): number {
  let mapped = offset;
  for (const { range, text } of edits) {
    const { startByteOffset: start, endByteOffset: end } = range;
    const length = byteLength(text);
    if (end < offset || (end === offset && (start < end || after))) mapped += length - (end - start);
    else if (start < offset) mapped += start - offset + (after ? length : 0);
  }
  return mapped;
}

/** The bookmarked lines of a document, in the coordinates of revision `at`;
 * -1 when unknown. */
export type Lines = { readonly at: number; readonly spans: ReadonlyMap<string, Span> };

export const UNKNOWN_LINES: Lines = { at: -1, spans: new Map() };

/** Follows one change of the document: the bookmarks whose line it deleted,
 * and the lines of the rest after it. Changes arrive in order, so the lines
 * stay current while reading them back from the buffer would race later
 * edits. */
export function follow(
  lines: Lines,
  change: { readonly beforeRevision: number; readonly revision: number; readonly edits: readonly Edit[] },
): { gone: string[]; lines: Lines } {
  if (change.revision <= lines.at) return { gone: [], lines };
  if (change.beforeRevision !== lines.at) return { gone: [], lines: UNKNOWN_LINES };
  const gone: string[] = [];
  const spans = new Map<string, Span>();
  for (const [id, span] of lines.spans) {
    if (deletesLine(change.edits, span)) gone.push(id);
    else {
      // Text inserted at either edge stays out, so the span never takes in
      // a new line: deleting the bookmarked line alone still covers it.
      const start = mapOffset(change.edits, span.start, true);
      spans.set(id, { start, end: Math.max(start, mapOffset(change.edits, span.end, false)) });
    }
  }
  return { gone, lines: { at: change.revision, spans } };
}

/** The lines after reading them from the buffer at one revision: they replace
 * the followed ones when both are at that revision, or nothing is followed yet.
 * Lines read ahead of a change still to arrive would hide what it deletes. */
export function reread(lines: Lines, read: Lines): Lines {
  return lines.at === -1 || lines.at === read.at ? read : lines;
}

/** The line a bookmark lands on in a file of `lineCount` lines: a line past
 * the end clamps to the last one. */
export function clampLine(line: number, lineCount: number): number {
  return Math.max(0, Math.min(line, lineCount - 1));
}

/** The column a bookmark lands on in a line of `length` bytes: a column past
 * the end falls back to the line's start. */
export function clampColumn(column: number, length: number): number {
  return column <= length ? column : 0;
}

function byteLength(text: string): number {
  let length = 0;
  for (const character of text) {
    const point = character.codePointAt(0)!;
    length += point < 0x80 ? 1 : point < 0x800 ? 2 : point < 0x10000 ? 3 : 4;
  }
  return length;
}

/** The byte offset of a line and column in `text`, clamped as a bookmark
 * landing in an open file is: a line past the end gives the last line's start. */
export function offsetInText(text: string, line: number, column: number): number {
  const lines = text.split("\n");
  const at = clampLine(line, lines.length);
  let start = 0;
  for (let index = 0; index < at; index++) start += byteLength(lines[index]!) + 1;
  return at !== line ? start : start + clampColumn(column, byteLength(lines[at]!));
}

export const RECORD_KEY = "bookmarks";
export const SCHEMA = 1;

/** The storage record for `list`. */
export function toRecord(list: readonly Bookmark[]) {
  return {
    schema: SCHEMA,
    bookmarks: list.map(({ uri, line, column, text, name }) => ({ uri, line, column, text, ...(name === undefined ? {} : { name }) })),
  };
}

function isOffset(value: unknown): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 0;
}

/** The bookmarks of a stored record, without IDs. A record of another schema
 * holds none, and an invalid entry is skipped. */
export function fromRecord(value: unknown): Placement[] {
  const record = value as { schema?: unknown; bookmarks?: unknown } | null;
  if (record === null || typeof record !== "object" || record.schema !== SCHEMA || !Array.isArray(record.bookmarks)) return [];
  const result: Placement[] = [];
  for (const entry of record.bookmarks as Record<string, unknown>[]) {
    if (entry === null || typeof entry !== "object") continue;
    const { uri, line, column, text, name } = entry;
    if (typeof uri !== "string" || !isOffset(line) || !isOffset(column) || typeof text !== "string") continue;
    if (name !== undefined && (typeof name !== "string" || name.length === 0)) continue;
    result.push({ uri, line, column, text, ...(name === undefined ? {} : { name }) });
  }
  return result;
}
