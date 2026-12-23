// The Log tool window: the commits of one repository per window, newest
// first, with the graph of their parents and the refs naming them. A page of
// commits loads at a time. The list is read again only when the backend's
// refs answer something new, and a window that hides the log asks the
// backend nothing until it shows it again. A pane beside the list shows the
// files and the message of the selected commit, and a file opens its diff
// (commitdiff.ts). A filter limits the list to the commits matching a text or
// an author, or to the history of one file, whose commits open its diff.
import { commands, icons, menus, settings, windows, workbench } from "knot";
import type {
  CommandContext,
  CompositeControls,
  CompositeDropdownOption,
  CompositeGroup,
  CompositeLayout,
  Disposable,
  PickerBadge,
  TreeChildrenContext,
  TreeGraph,
  TreeItem,
  TreePage,
  ViewRegistration,
  WindowTarget,
} from "knot";
import { relativeDate } from "./blame.js";
import { compact, COMPACT_FOLDERS, layout, LAYOUT, openingOf } from "./changes.js";
import { createCommitDiffs, shortHash, type CommitDiffRequest } from "./commitdiff.js";
import type { Backend } from "./contract.js";
import { layOut, NO_LANES, type Lanes } from "./lanes.js";
import { splitMessage } from "./message.js";
import { repositoryName } from "./ref.js";
import { isGone, type Repository } from "./repositories.js";
import { childrenOf, parseId, relative, SHOW_COMMIT_CHANGES, type FileGroup } from "./rows.js";
import { keyOf } from "./status.js";

export const LOG_VIEW = "vcs.log";
export const LOG_TREE = "vcs.log.tree";
export const LOG_FILES = "vcs.log.files";
export const SHOW_LOG = "vcs.showLog";
export const CHOOSE_BRANCH = "vcs.log.chooseBranch";
export const CHOOSE_LOG_REPOSITORY = "vcs.log.chooseRepository";
export const FILTER_LOG = "vcs.log.filter";
export const CLEAR_FILTER = "vcs.log.clearFilter";
export const SHOW_FILE_HISTORY = "vcs.showFileHistory";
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

/** What one window's log shows. */
type WindowLog = {
  shown: boolean;
  /** Something may have changed since the log was last brought up to date. */
  stale: boolean;
  /** The repository picked in the dropdown, else the first is shown. */
  chosen: Repository | null;
  repository: Repository | null;
  /** The ID of the branch listed, null for all. */
  ref: string | null;
  filter: Filter | null;
  refs: Refs;
  /** The controls over the list, or null without a repository. */
  controls: CompositeLayout | null;
  /** The layout and the rows last sent, to send only what changed. */
  layout: string | null;
  signature: string | null;
  list: List | null;
  syncing: boolean;
  /** The row whose details are shown or loading, null for none, undefined after a failure. */
  followed: string | null | undefined;
  rest: ReturnType<typeof setTimeout> | undefined;
  details: Details | null;
  message: Message;
};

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
  const commitDiffs = createCommitDiffs(deps.backend);

  function logOf(window: WindowTarget): WindowLog {
    let log = logs.get(window);
    if (log === undefined) {
      log = {
        shown: false,
        stale: true,
        chosen: null,
        repository: null,
        ref: null,
        filter: null,
        refs: NO_REFS,
        controls: null,
        layout: null,
        signature: null,
        list: null,
        syncing: false,
        followed: null,
        rest: undefined,
        details: null,
        message: NO_COMMIT,
      };
      logs.set(window, log);
    }
    return log;
  }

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

  async function children(parent: string | null, { window, after, count }: TreeChildrenContext): Promise<TreePage> {
    const log = logOf(window);
    const { repository, ref, filter } = log;
    if (parent !== null) return { items: [], more: false };
    if (repository === null) return { items: [note("vcs.log.none", "No repository")], more: false };
    let list = log.list;
    let start = 0;
    if (after === null) {
      const key = keyOfList(repository, ref, filter);
      // `count` is of the rows on screen, which another list does not keep.
      const wanted = list?.key === key ? Math.max(PAGE, count) : PAGE;
      list = { key, repository, ref, filter, rows: [], positions: new Map(), lanes: NO_LANES, cursor: undefined, loading: null };
      await loadTo(list, wanted);
      log.list = list;
    } else {
      const last = commitOfRow(after);
      const position = last === null ? undefined : list?.positions.get(last);
      // The list was replaced meanwhile, and the tree drops this answer.
      if (list === null || position === undefined) return { items: [], more: false };
      start = position + 1;
      await loadTo(list, start + 1);
    }
    if (list.rows.length === 0) return { items: [note("vcs.log.empty", list.filter === null ? "No commits" : "No matching commits")], more: false };
    const pills = pillsOf(log.refs);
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
  function controlsOf(log: WindowLog, repository: Repository, repositories: readonly Repository[]) {
    const { refs, head } = log.refs;
    const branches = refs.filter((ref) => ref.kind !== "tag");
    const rank = (ref: NamedRef) => (ref.id === head?.ref ? 0 : ref.kind === "branch" ? 1 : 2);
    const options: CompositeDropdownOption[] = [
      { id: ALL, label: "All branches", ...(log.ref === null ? { selected: true } : {}) },
      ...branches
        .sort((left, right) => rank(left) - rank(right))
        .map((ref) => ({
          id: `ref:${ref.id}`,
          label: ref.name,
          ...(ref.id === head?.ref ? { description: "current" } : {}),
          ...(ref.id === log.ref ? { selected: true } : {}),
        })),
    ];
    const branch = refs.find((ref) => ref.id === log.ref)?.name ?? "all branches";
    const several = repositories.length > 1;
    const repositoryOptions = repositories.map((one) => ({
      id: keyOf(one),
      label: repositoryName(one.root),
      ...(keyOf(one) === keyOf(repository) ? { selected: true } : {}),
    }));
    const strong = { color: "text", fontWeight: 700 } as const;
    const { filter } = log;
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
              text: repositoryName(repository.root),
              ...strong,
              ...(several ? { command: CHOOSE_LOG_REPOSITORY, options: repositoryOptions } : {}),
            },
            { text: " on " },
            { text: branch, ...strong, command: CHOOSE_BRANCH, options },
            ...(filter === null ? [] : filtered(filter.kind, filter.value)),
          ],
        },
        { type: "button" as const, label: "Filter Commits", icon: FILTER_LOG, command: FILTER_LOG },
        ...(filter === null ? [] : [{ type: "button" as const, label: "Clear Filter", icon: CLEAR_FILTER, command: CLEAR_FILTER }]),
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

  /** Lays the window's log out when its controls or the message changed. */
  async function render(window: WindowTarget, log: WindowLog) {
    const { controls, message } = log;
    const sent = JSON.stringify([controls, message]);
    if (sent === log.layout) return;
    const tree = { type: "tree", key: "commits", view: commitTree } as const;
    const pane: CompositeGroup = {
      type: "column",
      size: { pixels: 360 },
      resize: "vcs.log.details",
      children: [
        { type: "tree", key: "files", view: fileTree },
        {
          // Without a weighted member it scrolls when its row does not fit.
          type: "column",
          key: message.key,
          size: { pixels: 180 },
          resize: "vcs.log.message",
          children: [message.row],
        },
      ],
    };
    log.layout = sent;
    try {
      await view.update(
        { layout: controls === null ? { type: "column", children: [tree] } : { type: "row", children: [{ type: "column", children: [controls, tree] }, pane] } },
        { window },
      );
    } catch (error) {
      log.layout = null;
      throw error;
    }
  }

  /** Shows the commit of the row `id`, or nothing. An answer that comes after another row was followed is dropped. */
  async function showDetails(window: WindowTarget, log: WindowLog, id: string | null) {
    log.followed = id;
    const commitId = id === null ? null : commitOfRow(id);
    const { list } = log;
    const position = commitId === null ? undefined : list?.positions.get(commitId);
    let details: Details | null = null;
    let shown = NO_COMMIT;
    if (id !== null && list !== null && position !== undefined) {
      const { repository } = list;
      const { commit } = list.rows[position]!;
      try {
        const { message, parent, files } = await deps.backend(repository.backend).commitDetails({ repository: repository.root, commit: commit.id });
        details = {
          row: id,
          repository,
          group: {
            id: commit.id,
            label: "",
            files: files.map(({ file }) => file),
            actions: [],
            parent,
            changes: new Map(files.map((file) => [file.file, file])),
          },
          folders: new Set(),
        };
        shown = messageOf(id, commit, message);
      } catch (error) {
        shown = notice(`Could not load the commit: ${reasonOf(error)}`);
      }
      if (log.followed !== id || logs.get(window) !== log) return;
      if (details === null) log.followed = undefined;
    }
    log.details = details;
    log.message = shown;
    await render(window, log);
    await fileTree.invalidate(null, window);
  }

  /** Opens the diff `request` asks for, or says why there is none. */
  async function openDiff(request: CommitDiffRequest) {
    if (!(await commitDiffs.show(request))) await workbench.showMessage("This file is binary, so its changes cannot be shown.");
  }

  /** Previews what the commit of the row `id` did to the file whose history is listed, if one is. */
  async function previewFile({ list }: WindowLog, id: string | null) {
    const commit = id === null ? null : commitOfRow(id);
    const position = commit === null ? undefined : list?.positions.get(commit);
    if (list == null || position === undefined) return;
    const { id: listed, file } = list.rows[position]!.commit;
    if (file !== undefined) await openDiff({ repository: list.repository, commit: listed, file, preview: true });
  }

  /** Follows the selected row of a window's list once it rests. */
  function follow(window: WindowTarget, id: string | null) {
    const log = logs.get(window);
    if (log === undefined) return;
    clearTimeout(log.rest);
    if (id === log.followed) return;
    log.rest = setTimeout(() => {
      // It fails only when the window is gone, or shows no details for want of a repository.
      void showDetails(window, log, id).catch(() => {});
      // The details say why a commit cannot be read.
      void previewFile(log, id).catch(() => {});
    }, REST);
  }

  async function files(parent: string | null, { window }: TreeChildrenContext): Promise<TreeItem[]> {
    const details = logs.get(window)?.details;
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

  /** Lists the files of every window again, after a change of their layout. */
  async function relist() {
    for (const [window, { details }] of logs) {
      if (details === null) continue;
      for (const id of [null, ...details.folders]) {
        await fileTree.invalidate(id, window).catch(() => id !== null && details.folders.delete(id));
      }
    }
  }

  /** Brings the log of a window that shows it up to date with its repositories and their refs. */
  async function syncNow(window: WindowTarget, log: WindowLog) {
    const info = await windows.get(window);
    if (info === null) return;
    const roots = info.workspace.roots.map((root) => root.uri);
    const repositories = await deps.covering(roots);
    // The repository of a file may cover none of the roots.
    const owner = log.filter?.kind === "file" ? await deps.find(log.filter.value, roots) : null;
    if (owner !== null && !repositories.some((one) => keyOf(one) === keyOf(owner))) repositories.push(owner);
    const wanted = owner ?? log.chosen;
    const repository = repositories.find((one) => wanted !== null && keyOf(one) === keyOf(wanted)) ?? repositories[0] ?? null;
    if (repository !== null && log.repository !== null && keyOf(repository) !== keyOf(log.repository)) log.ref = null;
    let refs = NO_REFS;
    if (repository !== null) {
      try {
        refs = await deps.backend(repository.backend).refs(repository.root);
        if (log.ref !== null && !refs.refs.some((ref) => ref.id === log.ref)) log.ref = null;
      } catch (error) {
        // Without its refs a repository still has commits, or the tree shows why it does not.
        if (isGone(error)) return;
      }
    }
    log.repository = repository;
    log.refs = refs;
    const signature = JSON.stringify([repository === null ? null : keyOfList(repository, log.ref, log.filter), refs]);
    log.controls = repository === null ? null : controlsOf(log, repository, repositories);
    // The tree asks for its rows by itself once it is laid out.
    const attached = log.layout !== null;
    await render(window, log);
    if (signature !== log.signature) {
      log.signature = signature;
      if (attached) await commitTree.invalidate(null, window);
    }
  }

  async function run(window: WindowTarget, log: WindowLog) {
    log.syncing = true;
    try {
      while (log.shown && log.stale) {
        log.stale = false;
        await syncNow(window, log);
      }
    } catch {
      // The window or the backend is gone, or the log stays as it was until the next change.
    } finally {
      log.syncing = false;
    }
  }

  /** Brings a window's log up to date, once it is shown; requests meanwhile are joined into one more run. */
  function sync(window: WindowTarget) {
    const log = logOf(window);
    log.stale = true;
    if (!log.syncing) void run(window, log);
  }

  const choiceOf = ({ arguments: args }: CommandContext): string => {
    const choice = (args as { choice?: unknown } | null)?.choice;
    return typeof choice === "string" ? choice : commands.unavailable();
  };

  function chooseBranch(context: CommandContext) {
    const choice = choiceOf(context);
    const window = context.target.windowTarget;
    logOf(window).ref = choice === ALL ? null : choice.slice("ref:".length);
    sync(window);
  }

  async function chooseRepository(context: CommandContext) {
    const choice = choiceOf(context);
    const window = context.target.windowTarget;
    const roots = (await windows.get(window))?.workspace.roots ?? [];
    const repository = (await deps.covering(roots.map((root) => root.uri))).find((one) => keyOf(one) === choice);
    if (repository === undefined) commands.unavailable();
    const log = logOf(window);
    log.chosen = repository;
    // A file belongs to one repository.
    if (log.filter?.kind === "file") log.filter = null;
    sync(window);
  }

  /** Asks for a text or an author to list the commits of; an empty answer clears the filter. */
  async function chooseFilter({ target }: CommandContext) {
    const window = target.windowTarget;
    const { filter } = logOf(window);
    const answer = await workbench.showInput({
      title: "Filter Commits",
      placeholder: "Text in the message, or author:name",
      value: filter === null || filter.kind === "file" ? "" : filter.kind === "author" ? `author:${filter.value}` : filter.value,
      target: window,
    });
    if (answer.kind !== "accepted") return;
    logOf(window).filter = parseFilter(answer.value);
    sync(window);
  }

  function clearFilter({ target }: CommandContext) {
    logOf(target.windowTarget).filter = null;
    sync(target.windowTarget);
  }

  /** Shows the log with only the commits that changed the file the command acts on. */
  async function showFileHistory({ resource, target }: CommandContext) {
    if (resource?.kind !== "file") commands.unavailable();
    const window = target.windowTarget;
    const roots = (await windows.get(window))?.workspace.roots ?? [];
    const repository = await deps.find(resource.uri, roots.map((root) => root.uri));
    if (repository === null) {
      await workbench.showMessage("This file is not in a repository, so it has no history.");
      return;
    }
    const log = logOf(window);
    log.filter = { kind: "file", value: resource.uri };
    // Clearing the filter leaves the log in the repository it shows.
    log.chosen = repository;
    sync(window);
    await view.focus(window);
  }

  /** Opens the diff of a file of a commit, or shows the one open for it. */
  async function showCommitChanges({ arguments: args }: CommandContext) {
    const opening = openingOf(args);
    if (opening === null) return;
    const { backend, repository, commit, file, known } = opening.given;
    if (typeof backend !== "string" || typeof repository !== "string" || typeof commit !== "string" || typeof file !== "string") commands.unavailable();
    const request = {
      repository: { backend, root: repository },
      commit,
      file,
      preview: opening.preview,
      ...(known === undefined ? {} : { known }),
    } as CommitDiffRequest;
    await openDiff(request);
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
    await commitTree.onDidChangeSelection(({ window, id }) => follow(window, id)),
    await settings.observe(LAYOUT, relist),
    await settings.observe(COMPACT_FOLDERS, relist),
    await view.onDidChangeShown(({ window, shown }) => {
      const log = logOf(window);
      log.shown = shown;
      if (shown && log.stale) sync(window);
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
        if (log.repository !== null && keyOf(log.repository) === keyOf(repository)) sync(window);
      }
    },
    refresh() {
      for (const window of logs.keys()) sync(window);
    },
    closed(window) {
      const log = logs.get(window);
      logs.delete(window);
      clearTimeout(log?.rest);
    },
    async [Symbol.asyncDispose]() {
      await commitDiffs[Symbol.asyncDispose]();
      for (const registration of registrations.reverse()) await registration[Symbol.asyncDispose]().catch(() => {});
      for (const log of logs.values()) clearTimeout(log.rest);
    },
  };
}
