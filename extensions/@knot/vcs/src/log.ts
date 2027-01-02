// The Log tool window: the commits of one repository per window, newest
// first, with the graph of their parents and the refs naming them. A page of
// commits loads at a time. The list is read again only when the backend's
// refs answer something new, and a window that hides the log asks the
// backend nothing until it shows it again. A pane beside the list shows the
// files and the message of the selected commit, and a file opens its diff
// (commitdiff.ts). A filter limits the list to the commits matching a text or
// an author. The history of a file is a tab of its own beside the log, which
// asks the backend nothing while another tab shows, and whose commits open
// the file's diff.
import { commands, icons, menus, settings, uris, windows, workbench } from "knot";
import type {
  CommandContext,
  CompositeControls,
  CompositeDropdownOption,
  CompositeGroup,
  CompositeLayout,
  Disposable,
  JsonValue,
  PickerBadge,
  TreeChildrenContext,
  TreeGraph,
  TreeItem,
  TreePage,
  TreeSelectionChange,
  ViewRegistration,
  WindowTarget,
} from "knot";
import { relativeDate } from "./blame.js";
import { compact, COMPACT_FOLDERS, layout, LAYOUT, openingOf } from "./changes.js";
import { createCommitDiffs, groupOf, shortHash, STEP_COMMIT_CHANGES, type CommitDiffRequest } from "./commitdiff.js";
import type { Backend } from "./contract.js";
import { layOut, NO_LANES, type Lanes } from "./lanes.js";
import { splitMessage } from "./message.js";
import { isContractNotFound, keyOf, type Repository } from "./repositories.js";
import { childrenOf, filesBeyond, parseId, pathToFile, relative, SHOW_COMMIT_CHANGES, type FileGroup } from "./rows.js";

export const LOG_VIEW = "vcs.log";
export const LOG_TREE = "vcs.log.tree";
export const LOG_FILES = "vcs.log.files";
export const SHOW_LOG = "vcs.showLog";
export const CHOOSE_BRANCH = "vcs.log.chooseBranch";
export const CHOOSE_LOG_REPOSITORY = "vcs.log.chooseRepository";
export const FILTER_LOG = "vcs.log.filter";
export const CLEAR_FILTER = "vcs.log.clearFilter";
export const SHOW_FILE_HISTORY = "vcs.showFileHistory";
export const SHOW_TAB = "vcs.log.showTab";
export const CLOSE_TAB = "vcs.log.closeTab";
export const COPY_HASH = "vcs.log.copyHash";

/** How many commits load at a time. */
export const PAGE = 200;
/** Milliseconds the selection rests on a commit before its details load. */
export const REST = 150;
/** The most refs a row shows; the tooltip has them all. */
const PILLS = 3;
/** The branch dropdown's choice for every ref. */
const ALL = "all";

type Refs = Awaited<ReturnType<Backend["refs"]>>;
type Commit = Awaited<ReturnType<Backend["log"]>>["commits"][number];
type NamedRef = Refs["refs"][number];

/** What limits the commits listed: a text in the message, an author, or a file, by its URI. */
type Filter = { readonly kind: "message" | "author" | "file"; readonly value: string };

/** The commits loaded of one repository, branch, and filter. */
type List = {
  /** What it lists, as `keyOfList` gives it. */
  readonly key: string;
  readonly repository: Repository;
  readonly ref: string | null;
  readonly filter: Filter | null;
  /** Without a graph when filtered, which leaves gaps between the commits. */
  readonly rows: { readonly commit: Commit; readonly graph: TreeGraph | null }[];
  /** The position in `rows` of each commit. */
  readonly positions: Map<string, number>;
  lanes: Lanes;
  /** Undefined before the first page, null at the end. */
  cursor: string | null | undefined;
  /** The page being loaded. */
  loading: Promise<void> | null;
};

/** The commit the details pane shows. */
type Details = {
  /** The ID of its row in the list. */
  readonly row: string;
  readonly repository: Repository;
  readonly group: FileGroup;
  /** The folder rows whose children were requested, which a change of layout asks again. */
  readonly folders: Set<string>;
};

/** The part of the details pane under the files. A new `key` starts it at its top. */
type Message = { readonly key: string; readonly row: CompositeControls };

/** A list of commits with its details: the log, or the history of a file. */
type Tab = {
  /** `LOG_TAB`, or the URI of the file. */
  readonly key: string;
  /** Laid out: a history is once its repository and refs are known, and the log with the first tab. */
  ready: boolean;
  /** Something may have changed since the tab was last brought up to date. */
  stale: boolean;
  /** The repository picked in the dropdown, else the first is shown. */
  chosen: Repository | null;
  /** Undefined until the tab first shows. */
  repository: Repository | null | undefined;
  /** The ID of the branch listed, null for all. A history is of one branch, or of a detached HEAD's commit. */
  ref: string | null;
  /** In the history of a file, always the file. */
  filter: Filter | null;
  refs: Refs;
  /** The controls over the list, or null without a repository. */
  controls: CompositeLayout | null;
  /** The list and refs last shown, to load only what changed. */
  signature: string | null;
  list: List | null;
  syncing: boolean;
  /** The row whose details are shown or loading, null for none, undefined after a failure. */
  followed: string | null | undefined;
  rest: ReturnType<typeof setTimeout> | undefined;
  details: Details | null;
  message: Message;
};

/** What one window's tool window shows. */
type WindowLog = {
  shown: boolean;
  /** The log first, then the histories in the order they were opened. */
  readonly tabs: [Tab, ...Tab[]];
  active: Tab;
  /** The next layout is to show the active tab, which the user did not pick. */
  select: boolean;
  /** The layout last sent, to send only what changed. */
  layout: string | null;
};

/** The key of the tab with every commit. */
const LOG_TAB = "log";
/** The keys of a tab's trees in the layout. */
const commitsKey = (tab: Tab) => `commits:${tab.key}`;
const filesKey = (tab: Tab) => `files:${tab.key}`;

const newTab = (key: string, filter: Filter | null): Tab => ({
  key,
  ready: false,
  stale: true,
  chosen: null,
  repository: undefined,
  ref: null,
  filter,
  refs: NO_REFS,
  controls: null,
  signature: null,
  list: null,
  syncing: false,
  followed: null,
  rest: undefined,
  details: null,
  message: NO_COMMIT,
});

export type LogDeps = {
  /** The repositories covering the roots of a window. */
  covering(roots: readonly string[]): Promise<Repository[]>;
  /** The repository of a file in a window with these roots, or null. */
  find(file: string, roots: readonly string[]): Promise<Repository | null>;
  /** The registered backend `id`; throws `BackendGone` without one. */
  backend(id: string): Backend;
};

export type Log = Disposable & {
  /** The refs of a repository may have changed. */
  changed(repository: Repository): void;
  /** The repositories or the roots of the windows may have changed. */
  refresh(): void;
  closed(window: WindowTarget): void;
};

const NO_REFS: Refs = { head: null, refs: [] };

const keyOfList = (repository: Repository, ref: string | null, filter: Filter | null) => JSON.stringify([keyOf(repository), ref, filter]);

const AUTHOR = /^author:/i;

/** The filter typed as `text`: `author:name`, or a text in the message; null when it names nothing. */
export function parseFilter(text: string): Filter | null {
  const typed = text.trim();
  const kind = AUTHOR.test(typed) ? "author" : "message";
  const value = kind === "author" ? typed.replace(AUTHOR, "").trim() : typed;
  return value === "" ? null : { kind, value };
}

/** The ID of a commit's row. */
export const rowId = (repository: Repository, commit: string) => JSON.stringify(["commit", repository.backend, repository.root, commit]);

function commitOfRow(id: string): string | null {
  const parsed: unknown = JSON.parse(id);
  return Array.isArray(parsed) && parsed[0] === "commit" ? parsed[3] : null;
}

const reasonOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

const note = (id: string, label: string): TreeItem => ({ id, label, collapsibleState: "none", muted: true, selectable: false });

/** The refs of each commit, the checked out branch first; a detached HEAD counts as one. */
function pillsOf({ head, refs }: Refs): Map<string, PickerBadge[]> {
  const colors = { branch: "text.accent", remote: "text.muted", tag: "warning" } as const;
  const pills = new Map<string, PickerBadge[]>();
  const add = (commit: string, pill: PickerBadge) => {
    const known = pills.get(commit);
    if (known === undefined) pills.set(commit, [pill]);
    else known.push(pill);
  };
  const current = refs.find((ref) => ref.id === head?.ref);
  if (head !== null) add(head.commit, { text: current?.name ?? "HEAD", color: "success" });
  for (const ref of refs) if (ref !== current) add(ref.commit, { text: ref.name, color: colors[ref.kind] });
  return pills;
}

/** A commit's row. In the history of a file it opens what the commit did to the file. */
function commitItem(repository: Repository, { commit, graph }: List["rows"][number], pills: readonly PickerBadge[], now: number): TreeItem {
  const shown = pills.length > PILLS ? [...pills.slice(0, PILLS), { text: `+${pills.length - PILLS}`, color: "text.muted" }] : pills;
  return {
    id: rowId(repository, commit.id),
    label: commit.summary === "" ? "(no message)" : commit.summary,
    collapsibleState: "none",
    ...(graph === null ? {} : { graph }),
    pills: shown,
    cells: [commit.author, relativeDate(commit.date, now)],
    tooltip: [
      commit.summary,
      `${commit.author} <${commit.email}>`,
      new Date(commit.date).toLocaleString(),
      ...(pills.length > PILLS ? [pills.map((pill) => pill.text).join(", ")] : []),
    ].join("\n"),
    actions: [{ label: "Copy Commit Hash", command: COPY_HASH, arguments: { commit: commit.id }, menuOnly: true }],
    ...(commit.file === undefined
      ? {}
      : {
          command: SHOW_COMMIT_CHANGES,
          arguments: { backend: repository.backend, repository: repository.root, commit: commit.id, file: commit.file },
        }),
  };
}

const notice = (text: string): Message => ({ key: "message", row: { type: "controls", wrap: false, items: [{ type: "label", text, color: "text.muted" }] } });

const NO_COMMIT = notice("Select a commit");

/** The subject of a commit, its author, date, and hash, and the rest of its message. */
function messageOf(row: string, commit: Commit, message: string): Message {
  const { subject, body } = splitMessage(message);
  const date = new Date(commit.date).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
  return {
    key: `message:${row}`,
    row: {
      type: "controls",
      wrap: false,
      items: [
        {
          type: "label",
          color: "text",
          selectable: true,
          text: [
            { text: subject === "" ? "(no message)" : subject, fontWeight: 700 },
            { text: `\n${commit.author} · ${date} · ${shortHash(commit.id)}`, color: "text.muted" },
            ...(body === "" ? [] : [{ text: `\n\n${body}` }]),
          ],
        },
        { type: "button", label: "Copy Commit Hash", icon: "edit.copy", command: COPY_HASH, arguments: { commit: commit.id } },
      ],
    },
  };
}

export async function createLog(deps: LogDeps): Promise<Log> {
  const logs = new Map<WindowTarget, WindowLog>();
  const commitDiffs = createCommitDiffs(deps.backend, layout);

  function logOf(window: WindowTarget): WindowLog {
    let log = logs.get(window);
    if (log === undefined) {
      const tab = newTab(LOG_TAB, null);
      log = { shown: false, tabs: [tab], active: tab, select: false, layout: null };
      logs.set(window, log);
    }
    return log;
  }

  /** The tab of a window whose tree, keyed by `keyOfTree`, has the key `key`. */
  const tabOf = (window: WindowTarget, keyOfTree: (tab: Tab) => string, key: string | null): Tab | undefined =>
    logs.get(window)?.tabs.find((tab) => keyOfTree(tab) === key);

  const isOpen = (window: WindowTarget, tab: Tab) => logs.get(window)?.tabs.includes(tab) === true;

  /** Loads the next page of `list`, with `count` commits; callers meanwhile share it. */
  function loadPage(list: List, count: number): Promise<void> {
    if (list.loading !== null) return list.loading;
    const load = async () => {
      const { commits, cursor } = await deps.backend(list.repository.backend).log({
        repository: list.repository.root,
        count,
        ...(list.ref === null ? {} : { ref: list.ref }),
        ...(list.filter === null ? {} : { [list.filter.kind]: list.filter.value }),
        ...(typeof list.cursor === "string" ? { cursor: list.cursor } : {}),
      });
      let rows: List["rows"];
      if (list.filter === null) ({ lanes: list.lanes, rows } = layOut(list.lanes, commits));
      else rows = commits.map((commit) => ({ commit, graph: null }));
      for (const row of rows) list.positions.set(row.commit.id, list.rows.push(row) - 1);
      list.cursor = cursor;
    };
    list.loading = load().finally(() => {
      list.loading = null;
    });
    return list.loading;
  }

  /** Loads pages until `list` has `count` rows or ends. */
  async function loadTo(list: List, count: number) {
    while (list.rows.length < count && list.cursor !== null) {
      await loadPage(list, Math.max(PAGE, count - list.rows.length));
    }
  }

  async function children(parent: string | null, { window, key: member, after, count }: TreeChildrenContext): Promise<TreePage> {
    const tab = tabOf(window, commitsKey, member);
    if (parent !== null || tab === undefined) return { items: [], more: false };
    const { repository, ref, filter } = tab;
    if (repository === undefined) return { items: [], more: false };
    if (repository === null) return { items: [note("vcs.log.none", "No repository")], more: false };
    let list = tab.list;
    let start = 0;
    if (after === null) {
      const key = keyOfList(repository, ref, filter);
      // `count` is of the rows on screen, which another list does not keep.
      const wanted = list?.key === key ? Math.max(PAGE, count) : PAGE;
      list = { key, repository, ref, filter, rows: [], positions: new Map(), lanes: NO_LANES, cursor: undefined, loading: null };
      await loadTo(list, wanted);
      tab.list = list;
    } else {
      const last = commitOfRow(after);
      const position = last === null ? undefined : list?.positions.get(last);
      // The list was replaced meanwhile, and the tree drops this answer.
      if (list === null || position === undefined) return { items: [], more: false };
      start = position + 1;
      await loadTo(list, start + 1);
    }
    if (list.rows.length === 0) return { items: [note("vcs.log.empty", list.filter === null ? "No commits" : "No matching commits")], more: false };
    const pills = pillsOf(tab.refs);
    const now = Date.now();
    const of = list.repository;
    return {
      items: list.rows.slice(start).map((row) => commitItem(of, row, pills.get(row.commit.id) ?? [], now)),
      more: list.cursor !== null,
    };
  }

  /** "Commits in name on branch", as the Changes header, and the filter: a
   * click on the branch, or on the name when the window has several
   * repositories, lists the others, as the dropdowns do. */
  function controlsOf(tab: Tab, repository: Repository, repositories: readonly Repository[]) {
    const { refs, head } = tab.refs;
    const branches = refs.filter((ref) => ref.kind !== "tag");
    const rank = (ref: NamedRef) => (ref.id === head?.ref ? 0 : ref.kind === "branch" ? 1 : 2);
    // A backend follows a file's renames from one commit, not from several branches at once.
    const detached = head !== null && head.ref === null ? head.commit : null;
    const first: CompositeDropdownOption[] =
      tab.filter?.kind !== "file"
        ? [{ id: ALL, label: "All branches", ...(tab.ref === null ? { selected: true } : {}) }]
        : detached === null
          ? []
          : [{ id: `ref:${detached}`, label: shortHash(detached), description: "current", ...(tab.ref === detached ? { selected: true } : {}) }];
    const options: CompositeDropdownOption[] = [
      ...first,
      ...branches
        .sort((left, right) => rank(left) - rank(right))
        .map((ref) => ({
          id: `ref:${ref.id}`,
          label: ref.name,
          ...(ref.id === head?.ref ? { description: "current" } : {}),
          ...(ref.id === tab.ref ? { selected: true } : {}),
        })),
    ];
    const branch = refs.find((ref) => ref.id === tab.ref)?.name ?? (tab.ref === null ? "all branches" : shortHash(tab.ref));
    const several = repositories.length > 1;
    const repositoryOptions = repositories.map((one) => ({
      id: keyOf(one),
      label: uris.name(one.root),
      ...(keyOf(one) === keyOf(repository) ? { selected: true } : {}),
    }));
    const strong = { color: "text", fontWeight: 700 } as const;
    const { filter } = tab;
    const filtered = (kind: Filter["kind"], value: string) =>
      kind === "file"
        ? [{ text: " that changed " }, { text: relative(repository.root, value), ...strong }]
        : [{ text: kind === "author" ? " by " : " matching " }, { text: value, ...strong }];
    return {
      type: "controls",
      items: [
        {
          type: "label" as const,
          text: [
            { text: "Commits in " },
            {
              text: uris.name(repository.root),
              ...strong,
              ...(several ? { command: CHOOSE_LOG_REPOSITORY, options: repositoryOptions } : {}),
            },
            { text: " on " },
            { text: branch, ...strong, command: CHOOSE_BRANCH, options },
            ...(filter === null ? [] : filtered(filter.kind, filter.value)),
          ],
        },
        ...(filter?.kind === "file" ? [] : [{ type: "button" as const, label: "Filter Commits", icon: FILTER_LOG, command: FILTER_LOG }]),
        ...(filter === null || filter.kind === "file" ? [] : [{ type: "button" as const, label: "Clear Filter", icon: CLEAR_FILTER, command: CLEAR_FILTER }]),
        { type: "dropdown" as const, label: "Choose Branch", icon: "vcs.branch", command: CHOOSE_BRANCH, options },
        ...(several
          ? [
              {
                type: "dropdown" as const,
                label: "Choose Repository",
                icon: "vcs.commit.repository",
                command: CHOOSE_LOG_REPOSITORY,
                options: repositoryOptions,
              },
            ]
          : []),
      ],
    } as const;
  }

  /** A tab's list under its controls, beside the details. */
  function contentOf(tab: Tab): CompositeGroup {
    const { controls, message } = tab;
    const tree = { type: "tree", key: commitsKey(tab), view: commitTree } as const;
    if (controls === null) return { type: "column", children: [tree] };
    const pane: CompositeGroup = {
      type: "column",
      size: { pixels: 360 },
      resize: "vcs.log.details",
      children: [
        { type: "tree", key: filesKey(tab), view: fileTree },
        {
          // Without a weighted member it scrolls when its row does not fit.
          type: "column",
          key: `${message.key}:${tab.key}`,
          size: { pixels: 180 },
          resize: "vcs.log.message",
          children: [message.row],
        },
      ],
    };
    return { type: "row", children: [{ type: "column", children: [controls, tree] }, pane] };
  }

  /** The log alone, or tabs of it and the histories. */
  function layoutOf(tabs: readonly Tab[], selected: string | null): CompositeGroup {
    if (tabs.length === 1) return contentOf(tabs[0]!);
    return {
      type: "column",
      children: [
        {
          type: "tabs",
          key: "tabs",
          change: { command: SHOW_TAB },
          ...(selected === null ? {} : { selected }),
          children: tabs.map((tab) => ({
            ...contentOf(tab),
            key: tab.key,
            ...(tab.key === LOG_TAB ? { title: "Log" } : { title: uris.name(tab.key), close: { command: CLOSE_TAB, arguments: tab.key } }),
          })),
        },
      ],
    };
  }

  /** Lays the window's tabs out when their controls or messages changed, or another is to show. */
  async function render(window: WindowTarget, log: WindowLog) {
    if (!log.tabs.some((tab) => tab.ready)) return;
    log.tabs[0].ready = true;
    const tabs = log.tabs.filter((tab) => tab.ready);
    const sent = JSON.stringify(tabs.map(({ key, controls, message }) => [key, controls, message]));
    const select = log.select && log.active.ready;
    if (sent === log.layout && !select) return;
    log.layout = sent;
    if (select) log.select = false;
    try {
      await view.update({ layout: layoutOf(tabs, select ? log.active.key : null) }, { window });
    } catch (error) {
      log.layout = null;
      throw error;
    }
  }

  /** Shows the commit of the row `id`, or nothing. An answer that comes after another row was followed is dropped. */
  async function showDetails(window: WindowTarget, log: WindowLog, tab: Tab, id: string | null) {
    tab.followed = id;
    const commitId = id === null ? null : commitOfRow(id);
    const { list } = tab;
    const position = commitId === null ? undefined : list?.positions.get(commitId);
    let details: Details | null = null;
    let shown = NO_COMMIT;
    if (id !== null && list !== null && position !== undefined) {
      const { repository } = list;
      const { commit } = list.rows[position]!;
      try {
        const { message, files } = await deps.backend(repository.backend).commitDetails({ repository: repository.root, commit: commit.id });
        details = {
          row: id,
          repository,
          group: groupOf(commit.id, files),
          folders: new Set(),
        };
        shown = messageOf(id, commit, message);
      } catch (error) {
        shown = notice(`Could not load the commit: ${reasonOf(error)}`);
      }
      if (tab.followed !== id || !isOpen(window, tab)) return;
      if (details === null) tab.followed = undefined;
    }
    tab.details = details;
    tab.message = shown;
    await render(window, log);
    await fileTree.invalidate(null, window, filesKey(tab));
  }

  /** Opens the diff `request` asks for, or says why there is none. */
  async function openDiff(request: CommitDiffRequest) {
    if (!(await commitDiffs.show(request))) await workbench.showMessage("This file is binary, so its changes cannot be shown.");
  }

  /** Previews what the commit of the row `id` did to the file whose history is listed, if one is. */
  async function previewFile({ list }: Tab, id: string | null) {
    const commit = id === null ? null : commitOfRow(id);
    const position = commit === null ? undefined : list?.positions.get(commit);
    if (list == null || position === undefined) return;
    const { id: listed, file } = list.rows[position]!.commit;
    if (file !== undefined) await openDiff({ repository: list.repository, commit: listed, file, preview: true, keepFocus: true });
  }

  /** Follows the selected row of a tab's list once it rests; several show no details. */
  function follow({ window, key, ids }: TreeSelectionChange) {
    const id = ids.length === 1 ? ids[0]! : null;
    const log = logs.get(window);
    const tab = tabOf(window, commitsKey, key);
    if (log === undefined || tab === undefined) return;
    clearTimeout(tab.rest);
    if (id === tab.followed) return;
    tab.rest = setTimeout(() => {
      // It fails only when the window or the tab is gone, or shows no details for want of a repository.
      void showDetails(window, log, tab, id).catch(() => {});
      // The details say why a commit cannot be read.
      void previewFile(tab, id).catch(() => {});
    }, REST);
  }

  async function files(parent: string | null, { window, key }: TreeChildrenContext): Promise<TreeItem[]> {
    const details = tabOf(window, filesKey, key)?.details;
    if (details == null) return [];
    const { repository, group, folders } = details;
    const id = parent === null ? (["group", repository.backend, repository.root, group.id] as const) : parseId(parent);
    // A row of the commit shown before.
    if (id === null || id[3] !== group.id) return [];
    if (parent === null && group.files.length === 0) return [note("vcs.log.unchanged", "No changed files")];
    if (parent !== null) folders.add(parent);
    const deleted = new Set([...group.changes!.values()].filter(({ status }) => status === "deleted").map(({ file }) => file));
    return (await childrenOf(id, group, await layout(), await compact(), deleted)) ?? [];
  }

  /** Lists the files of every tab again, and orders the steps of their diffs, after a change of their layout. */
  async function relist() {
    for (const [window, { tabs }] of logs) {
      for (const tab of [...tabs]) {
        const { details } = tab;
        if (details === null) continue;
        for (const id of [null, ...details.folders]) {
          await fileTree.invalidate(id, window, filesKey(tab)).catch(() => id !== null && details.folders.delete(id));
        }
      }
    }
    await commitDiffs.reorder();
  }

  /** Brings the shown tab of a window up to date with its repositories and their refs. */
  async function syncNow(window: WindowTarget, log: WindowLog, tab: Tab) {
    const info = await windows.get(window);
    if (info === null) return;
    const roots = info.workspace.roots.map((root) => root.uri);
    let repositories: Repository[];
    if (tab.filter?.kind === "file") {
      // Its repository may cover none of the roots.
      const owner = await deps.find(tab.filter.value, roots);
      repositories = owner === null ? [] : [owner];
    } else {
      repositories = await deps.covering(roots);
    }
    const { chosen } = tab;
    const repository = repositories.find((one) => chosen !== null && keyOf(one) === keyOf(chosen)) ?? repositories[0] ?? null;
    if (repository !== null && tab.repository != null && keyOf(repository) !== keyOf(tab.repository)) tab.ref = null;
    let refs = NO_REFS;
    if (repository !== null) {
      try {
        refs = await deps.backend(repository.backend).refs(repository.root);
        const { head } = refs;
        const history = tab.filter?.kind === "file";
        const listed = refs.refs.some((ref) => ref.id === tab.ref) || (history && head?.ref === null && tab.ref === head.commit);
        if (!listed) tab.ref = history && head !== null ? (head.ref ?? head.commit) : null;
      } catch (error) {
        // Without its refs a repository still has commits, or the tree shows why it does not.
        if (isContractNotFound(error)) return;
      }
    }
    tab.repository = repository;
    tab.refs = refs;
    const signature = JSON.stringify([repository === null ? null : keyOfList(repository, tab.ref, tab.filter), refs]);
    tab.controls = repository === null ? null : controlsOf(tab, repository, repositories);
    // The tree asks for its rows by itself once it is laid out.
    const attached = tab.ready;
    tab.ready = true;
    await render(window, log);
    if (signature !== tab.signature) {
      tab.signature = signature;
      if (attached) await commitTree.invalidate(null, window, commitsKey(tab));
    }
  }

  /** Brings the shown tab up to date, until no request came meanwhile. */
  async function run(window: WindowTarget, log: WindowLog, tab: Tab) {
    tab.syncing = true;
    try {
      while (log.shown && log.active === tab && tab.stale) {
        tab.stale = false;
        await syncNow(window, log, tab);
      }
    } catch {
      // The window, the tab, or the backend is gone, or the tab stays as it was until the next change.
    } finally {
      tab.syncing = false;
    }
  }

  /** Brings the active tab up to date if something changed and the window shows it. */
  function update(window: WindowTarget, log: WindowLog) {
    const { active } = log;
    if (active.stale && !active.syncing) void run(window, log, active);
  }

  /** Brings `tabs` up to date, each once it is shown. */
  function sync(window: WindowTarget, log: WindowLog, tabs: readonly Tab[]) {
    for (const tab of tabs) tab.stale = true;
    update(window, log);
  }

  const choiceOf = ({ arguments: args }: CommandContext): string => {
    const choice = (args as { choice?: unknown } | null)?.choice;
    return typeof choice === "string" ? choice : commands.unavailable();
  };

  function chooseBranch(context: CommandContext) {
    const choice = choiceOf(context);
    const window = context.target.windowTarget;
    const log = logOf(window);
    log.active.ref = choice === ALL ? null : choice.slice("ref:".length);
    sync(window, log, [log.active]);
  }

  async function chooseRepository(context: CommandContext) {
    const choice = choiceOf(context);
    const window = context.target.windowTarget;
    const roots = (await windows.get(window))?.workspace.roots ?? [];
    const repository = (await deps.covering(roots.map((root) => root.uri))).find((one) => keyOf(one) === choice);
    if (repository === undefined) commands.unavailable();
    const log = logOf(window);
    const [tab] = log.tabs;
    tab.chosen = repository;
    sync(window, log, [tab]);
  }

  /** Asks for a text or an author to list the commits of; an empty answer clears the filter. */
  async function chooseFilter({ target }: CommandContext) {
    const window = target.windowTarget;
    const log = logOf(window);
    const [tab] = log.tabs;
    const { filter } = tab;
    const answer = await workbench.showInput({
      title: "Filter Commits",
      placeholder: "Text in the message, or author:name",
      value: filter === null ? "" : filter.kind === "author" ? `author:${filter.value}` : filter.value,
      target: window,
    });
    if (answer.kind !== "accepted") return;
    tab.filter = parseFilter(answer.value);
    sync(window, log, [tab]);
  }

  function clearFilter({ target }: CommandContext) {
    const log = logOf(target.windowTarget);
    const [tab] = log.tabs;
    tab.filter = null;
    sync(target.windowTarget, log, [tab]);
  }

  /** Shows the commits that changed the file the command acts on, in the tab open for it or a new one. */
  async function showFileHistory({ resource, target }: CommandContext) {
    if (resource?.kind !== "file") commands.unavailable();
    const window = target.windowTarget;
    const { uri } = resource;
    const roots = (await windows.get(window))?.workspace.roots ?? [];
    if ((await deps.find(uri, roots.map((root) => root.uri))) === null) {
      await workbench.showMessage("This file is not in a repository, so it has no history.");
      return;
    }
    const log = logOf(window);
    let tab = log.tabs.find(({ key }) => key === uri);
    if (tab === undefined) log.tabs.push((tab = newTab(uri, { kind: "file", value: uri })));
    await activate(window, log, tab);
    await view.focus(window);
  }

  /** Shows `tab`, which a new one does once it knows its refs. */
  async function activate(window: WindowTarget, log: WindowLog, tab: Tab) {
    log.active = tab;
    log.select = true;
    update(window, log);
    await render(window, log);
  }

  /** The user shows another tab. */
  function showTab(context: CommandContext) {
    const window = context.target.windowTarget;
    const log = logOf(window);
    const tab = log.tabs.find(({ key }) => key === choiceOf(context));
    if (tab === undefined) return;
    log.active = tab;
    log.select = false;
    update(window, log);
  }

  /** Closes the history whose file the arguments name; the tab that takes its place shows if it did. */
  async function closeTab({ target, arguments: key }: CommandContext) {
    const window = target.windowTarget;
    const log = logOf(window);
    const index = log.tabs.findIndex((tab) => tab.key === key);
    if (index < 1) return;
    const [closed] = log.tabs.splice(index, 1);
    clearTimeout(closed!.rest);
    if (log.active === closed) await activate(window, log, log.tabs[index] ?? log.tabs[index - 1]!);
    else await render(window, log);
  }

  /** The file of a commit that a command's arguments name. */
  function fileOf({ backend, repository, commit, file }: Record<string, JsonValue>) {
    if (typeof backend !== "string" || typeof repository !== "string" || typeof commit !== "string" || typeof file !== "string") commands.unavailable();
    return { repository: { backend, root: repository }, commit, file };
  }

  /** Opens the diff of a file of a commit, or shows the one open for it. */
  async function showCommitChanges({ arguments: args }: CommandContext) {
    const opening = openingOf(args);
    if (opening === null) return;
    const { given, preview } = opening;
    // A click previews and leaves the focus in the list.
    await openDiff({ ...fileOf(given), preview, keepFocus: preview, steps: given.steps === true });
  }

  /** Selects the row of a commit's file in the tabs of `window` whose details show the commit. */
  async function selectFile(window: WindowTarget, repository: Repository, commit: string, file: string) {
    for (const tab of logs.get(window)?.tabs ?? []) {
      const { details } = tab;
      if (details === null || details.group.id !== commit || keyOf(details.repository) !== keyOf(repository)) continue;
      // The files are root rows, without one for their commit.
      const [, ...path] = await pathToFile(repository, details.group, file, await layout(), await compact());
      // A window that does not show the log has nothing to select in.
      await fileTree.reveal(path, window, filesKey(tab)).catch(() => {});
    }
  }

  /** Opens the next or previous file of the commit that has a diff, at its first or last hunk. */
  async function stepCommitChanges({ target, arguments: args }: CommandContext) {
    const given = (args ?? {}) as Record<string, JsonValue>;
    const { repository, commit, file } = fileOf(given);
    const { direction } = given;
    if (direction !== "next" && direction !== "previous") commands.unavailable();
    const { files } = await deps.backend(repository.backend).commitDetails({ repository: repository.root, commit });
    const start = direction === "next" ? "firstHunk" : "lastHunk";
    for (const beyond of filesBeyond(repository, groupOf(commit, files), file, await layout(), direction)) {
      if (!(await commitDiffs.show({ repository, commit, file: beyond, preview: true, steps: true, start }))) continue;
      await selectFile(target.windowTarget, repository, commit, beyond);
      return;
    }
    await workbench.showMessage(direction === "next" ? "Last difference in the last file" : "First difference in the first file");
  }

  await icons.define(`tool.${LOG_VIEW}`, { lucide: "git-graph" });
  await icons.define(FILTER_LOG, { lucide: "funnel" });
  await icons.define(CLEAR_FILTER, { lucide: "funnel-x" });
  await icons.define(SHOW_FILE_HISTORY, { lucide: "rotate-ccw-clock" });
  const commitTree: ViewRegistration = await workbench.registerView({
    id: LOG_TREE,
    title: "Log",
    embedded: true,
    content: { kind: "tree", provider: { getChildren: children }, columns: [{ width: 140 }, { width: 110 }] },
  });
  const fileTree: ViewRegistration = await workbench.registerView({
    id: LOG_FILES,
    title: "Commit Files",
    embedded: true,
    content: { kind: "tree", provider: { getChildren: files } },
  });
  const view: ViewRegistration = await workbench.registerView({
    id: LOG_VIEW,
    title: "Log",
    content: { kind: "layout" },
    placement: { location: "bottomLeft", order: 1, visible: false },
  });
  const registrations: Disposable[] = [
    commitTree,
    fileTree,
    view,
    await commitTree.onDidChangeSelection(follow),
    await settings.observe(LAYOUT, relist),
    await settings.observe(COMPACT_FOLDERS, relist),
    await view.onDidChangeShown(({ window, shown }) => {
      const log = logOf(window);
      log.shown = shown;
      update(window, log);
    }),
    await commands.register(SHOW_LOG, ({ target }) => view.focus(target.windowTarget), {
      title: "VCS: Show Log",
      keywords: ["git log", "version control log", "commit history", "branch graph"],
      description: "Show the commits of the repository and their branches.",
    }),
    await commands.register(CHOOSE_BRANCH, chooseBranch, { palette: false }),
    await commands.register(CHOOSE_LOG_REPOSITORY, chooseRepository, { palette: false }),
    await commands.register(FILTER_LOG, chooseFilter, { palette: false }),
    await commands.register(CLEAR_FILTER, clearFilter, { palette: false }),
    await commands.register(SHOW_TAB, showTab, { palette: false }),
    await commands.register(CLOSE_TAB, closeTab, { palette: false }),
    await commands.register(SHOW_FILE_HISTORY, showFileHistory, {
      title: "Show File History",
      icon: SHOW_FILE_HISTORY,
      when: ["resource:file"],
      keywords: ["git log file", "file log"],
      description: "Show the commits that changed the file, across its renames.",
    }),
    await menus.add("content", { command: SHOW_FILE_HISTORY, view: "editor", when: ["resource:file"], group: "5_vcs", order: 1 }),
    await menus.add("resource", { command: SHOW_FILE_HISTORY, when: ["resource:file"], group: "5_vcs" }),
    await commands.register(SHOW_COMMIT_CHANGES, showCommitChanges, { title: "Show File Changes", icon: "diff.tab", palette: false }),
    await commands.register(STEP_COMMIT_CHANGES, stepCommitChanges, { palette: false }),
    await commands.register(
      COPY_HASH,
      async ({ arguments: args }) => {
        const commit = (args as { commit?: unknown } | null)?.commit;
        if (typeof commit !== "string") commands.unavailable();
        await workbench.writeClipboardText(commit);
      },
      { palette: false },
    ),
  ];

  return {
    changed(repository) {
      for (const [window, log] of logs) {
        sync(window, log, log.tabs.filter((tab) => tab.repository != null && keyOf(tab.repository) === keyOf(repository)));
      }
    },
    refresh() {
      for (const [window, log] of logs) sync(window, log, log.tabs);
    },
    closed(window) {
      const log = logs.get(window);
      logs.delete(window);
      for (const tab of log?.tabs ?? []) clearTimeout(tab.rest);
    },
    async [Symbol.asyncDispose]() {
      await commitDiffs[Symbol.asyncDispose]();
      for (const registration of registrations.reverse()) await registration[Symbol.asyncDispose]().catch(() => {});
      for (const { tabs } of logs.values()) for (const tab of tabs) clearTimeout(tab.rest);
    },
  };
}
