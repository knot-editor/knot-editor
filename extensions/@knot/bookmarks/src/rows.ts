// The Bookmarks tool window's rows: a group per non-empty category, files
// under the groups that span several, and a row per bookmark.
import { uris } from "knot";
import type { PickerRow, PickerSection, TreeItem } from "knot";
import { categorize, type Bookmark, type Category } from "./model.js";

export const VIEW_ID = "builtin.bookmarks";
export const REMOVE_ICON = "bookmark.remove";
const OPEN = "bookmarks.open";
const REMOVE = "bookmarks.remove";
const REMOVE_ALL = "bookmarks.remove-all";
const EMPTY_ID = "empty";
const GROUP = "group:";
const FILE = "file:";
const LINE = "line:";

const TITLES: Record<Category, string> = {
  current: "Current file",
  workspace: "Other files in workspace",
  other: "Other bookmarks",
};

/** Whether a category's bookmarks sit under a row per file. */
const byFile = (category: Category) => category !== "current";

/** The badge of the project owning each file, by file URI; a file with no
 * owner has no entry. */
export type Badges = ReadonlyMap<string, { text: string; color: string }>;

function lineRow(bookmark: Bookmark): TreeItem {
  const text = bookmark.text.trim();
  return {
    id: `${LINE}${bookmark.id}`,
    label: text === "" ? `${bookmark.line + 1}` : `${bookmark.line + 1} · ${text}`,
    ...(bookmark.name === undefined ? {} : { description: bookmark.name }),
    collapsibleState: "none",
    command: OPEN,
    arguments: { id: bookmark.id },
    actions: [{ label: "Remove", icon: REMOVE_ICON, command: REMOVE, arguments: { id: bookmark.id }, showOnHover: true, multiple: true }],
  };
}

/** The IDs of the bookmarks among the rows `ids`. */
export function bookmarkIds(ids: readonly string[]): string[] {
  return ids.filter((id) => id.startsWith(LINE)).map((id) => id.slice(LINE.length));
}

function fileRow(category: Category, uri: string, badges: Badges): TreeItem {
  const name = uris.name(uri);
  const pill = category === "other" ? badges.get(uri) : undefined;
  return {
    id: `${FILE}${category}:${uri}`,
    label: name,
    tooltip: uri,
    icon: { file: name },
    ...(pill === undefined ? {} : { pills: [pill] }),
    collapsibleState: "expanded",
  };
}

function groupRow(category: Category, count: number): TreeItem {
  return {
    id: `${GROUP}${category}`,
    label: TITLES[category],
    kind: "group",
    groupStyle: "bold",
    statusText: String(count),
    collapsibleState: "expanded",
    actions: [{ label: "Remove All", icon: REMOVE_ICON, command: REMOVE_ALL, arguments: { category } }],
  };
}

/** The IDs of every row that has children for `list`: the groups and a file
 * row per file in each file-grouped category. A tree keeps the children of
 * rows it loaded, so each is invalidated when the bookmarks change. */
export function parentIds(list: readonly Bookmark[]): string[] {
  const uris = [...new Set(list.map((bookmark) => bookmark.uri))];
  return (["current", "workspace", "other"] as Category[]).flatMap((category) => [
    `${GROUP}${category}`,
    ...(byFile(category) ? uris.map((uri) => `${FILE}${category}:${uri}`) : []),
  ]);
}

/** The rows below `parentId` (null for the top level) for `list` as a window
 * showing `currentUri` with `roots` sees it. The file rows under Other bookmarks
 * carry their owner's badge. */
export function childRows(
  list: readonly Bookmark[],
  currentUri: string | null,
  roots: readonly string[],
  parentId: string | null,
  badges: Badges = new Map(),
): TreeItem[] {
  const categories = categorize(list, currentUri, roots);
  if (parentId === null) {
    const shown = (Object.keys(categories) as Category[]).filter((category) => categories[category].length > 0);
    if (shown.length === 0) return [{ id: EMPTY_ID, label: "No bookmarks", muted: true, collapsibleState: "none" }];
    return shown.map((category) => groupRow(category, categories[category].length));
  }
  if (parentId.startsWith(GROUP)) {
    const category = parentId.slice(GROUP.length) as Category;
    const members = categories[category] ?? [];
    if (!byFile(category)) return members.map(lineRow);
    const uris = [...new Set(members.map((bookmark) => bookmark.uri))];
    return uris.map((uri) => fileRow(category, uri, badges));
  }
  if (parentId.startsWith(FILE)) {
    const rest = parentId.slice(FILE.length);
    const split = rest.indexOf(":");
    const category = rest.slice(0, split) as Category;
    const uri = rest.slice(split + 1);
    return (categories[category] ?? []).filter((bookmark) => bookmark.uri === uri).map(lineRow);
  }
  return [];
}

/** The picker's sections, in the order of the tool window's groups. */
export const PICKER_SECTIONS: PickerSection[] = (Object.keys(TITLES) as Category[]).map((id) => ({ id, label: TITLES[id] }));

export const PICKER_REMOVE = "remove";

/** The picker's rows: the line's text, the file and line, and the name of a
 * Vim mark, in the section of the bookmark's category. Bookmarks under Other
 * carry their owner's badge. */
export function pickerRows(list: readonly Bookmark[], currentUri: string | null, roots: readonly string[], badges: Badges = new Map()): PickerRow[] {
  const categories = categorize(list, currentUri, roots);
  return (Object.keys(categories) as Category[]).flatMap((category) =>
    categories[category].map((bookmark) => {
      const text = bookmark.text.trim();
      const badge = category === "other" ? badges.get(bookmark.uri) : undefined;
      return {
        id: bookmark.id,
        label: text === "" ? `Line ${bookmark.line + 1}` : text,
        description: `${uris.name(bookmark.uri)}:${bookmark.line + 1}`,
        ...(bookmark.name === undefined ? {} : { hint: bookmark.name }),
        icon: { file: uris.name(bookmark.uri) },
        ...(badge === undefined ? {} : { badge }),
        section: category,
        actions: [PICKER_REMOVE],
      };
    }),
  );
}
