// The Changes tree: the changed files of the window's repositories, grouped
// as each backend reports them, as a tree of folders or a flat list, embedded
// in the Changes tool window (commit.ts). A file
// opens its diff (filediff.ts), the one tab per file whichever group lists it.
import { commands, documents, settings, workbench, workspaces } from "knot";
import type { CommandContext, CommandHandler, Disposable, JsonValue, TreeItem, ViewRegistration, WindowTarget } from "knot";
import { DIFF_BASE, STEP_FILE_CHANGES, TOGGLE_DIFF_BASE, type Base, type FileDiffs } from "./filediff.js";
import type { Repository } from "./repositories.js";
import {
  OPEN_FILE,
  SHOW_FILE_CHANGES,
  TREE_ID,
  childrenOf,
  filesBeyond,
  groupItem,
  idOf,
  loadingItem,
  noChangesItem,
  noRepositoryItem,
  parseId,
  pathToFile,
  repositoryItem,
  type Layout,
} from "./rows.js";
import type { Group, Snapshot } from "./status.js";

declare module "knot" {
  interface Settings {
    /** How the Changes view and the log list files: `tree` of folders or flat `list`. */
    "vcs.changes.layout": string;
    /** Show a chain of folders that each hold only one changed folder as one row. */
    "vcs.changes.compactFolders": boolean;
  }
}

export const LAYOUT = "vcs.changes.layout";
export const COMPACT_FOLDERS = "vcs.changes.compactFolders";
export const TOGGLE_LAYOUT = "vcs.changes.toggleLayout";

export const layout = async (): Promise<Layout> => ((await settings.get(LAYOUT)) === "tree" ? "tree" : "list");

export const compact = async (): Promise<boolean> => (await settings.get(COMPACT_FOLDERS)) ?? true;

export type ChangesDeps = {
  /** The repositories covering the roots of a window. */
  covering(roots: readonly string[]): Promise<Repository[]>;
  /** The ref label of a repository (branch and ahead/behind counts), or null. */
  refLabel(repository: Repository): Promise<string | null>;
  /** What a repository's backend last reported. */
  snapshot(repository: Repository): Snapshot | undefined;
  /** Whether a repository's status is being pulled. */
  loading(repository: Repository): boolean;
  /** The label of the operation a repository's backend is running, if any. */
  busy(repository: Repository): string | undefined;
  /** The per-file diffs the rows open. */
  readonly fileDiffs: FileDiffs;
  /** A file of the repository was chosen in the tree of the window. */
  selected(window: WindowTarget, repository: Repository): void;
};

export type Changes = Disposable & {
  /** The embedded tree, which the tool window lays out. */
  readonly tree: ViewRegistration;
  /** The handler of the staging command on the Changes tree: it acts on the selected rows. */
  readonly stageSelected: (role: "stage" | "unstage") => CommandHandler;
  /** A repository's snapshot was replaced, or the shown repositories changed (null). */
  refresh(repository: Repository | null): Promise<void>;
  /** The repositories being pulled or running an operation changed. */
  refreshStates(): Promise<void>;
  /** The repositories' refs may have changed; the rows update if a label did. */
  refreshRefs(): Promise<void>;
};

type Request = { readonly repository: Repository; readonly file: string; readonly base?: Base; readonly group?: string };

function object(value: JsonValue | undefined): Record<string, JsonValue> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, JsonValue>) : null;
}

/**
 * The arguments of a command that opens a file's diff, from a row or not, or
 * null for a row gesture that does not open it. A click asks for a preview
 * diff, the other requests for a regular one.
 */
export function openingOf(args: JsonValue): { readonly given: Record<string, JsonValue>; readonly preview: boolean } | null {
  const given = object(args) ?? {};
  if (!("gesture" in given)) return { given, preview: false };
  const { gesture } = given;
  if (gesture !== "click" && gesture !== "doubleClick" && gesture !== "enter") return null;
  return { given: object(given.arguments) ?? {}, preview: gesture === "click" };
}

/** What `vcs.showFileChanges` was asked for, or null for a row gesture that does not open it. */
function requestOf(args: JsonValue): (Request & { readonly preview: boolean }) | null {
  const opening = openingOf(args);
  if (opening === null) return null;
  const { given, preview } = opening;
  const { backend, repository, file, base, group } = given;
  if (typeof backend !== "string" || typeof repository !== "string" || typeof file !== "string") {
    commands.unavailable();
  }
  return {
    repository: { backend, root: repository },
    file,
    preview,
    ...(base === "head" || base === "index" ? { base } : {}),
    ...(typeof group === "string" ? { group } : {}),
  };
}

export async function registerChanges(deps: ChangesDeps): Promise<Changes> {
  /** The parents whose children were requested, which a refresh asks again. */
  const loaded = new Set<string>();
  let view: ViewRegistration | null = null;
  /** The ref label each shown repository's row last had. */
  const labelsShown = new Map<string, { repository: Repository; label: string | null }>();

  const labelOf = (repository: Repository): Promise<string | null> => deps.refLabel(repository).catch(() => null);

  const find = (id: { backend: string; root: string; group: string }): Group | undefined =>
    deps.snapshot({ backend: id.backend, root: id.root })?.groups.find((group) => group.id === id.group);

  /** A repository's non-empty groups. */
  const groupsOf = (repository: Repository): TreeItem[] => {
    const groups = (deps.snapshot(repository)?.groups ?? []).filter((group) => group.files.length > 0);
    if (deps.snapshot(repository) === undefined && deps.loading(repository)) return [loadingItem()];
    return groups.length === 0 && deps.snapshot(repository) !== undefined
      ? [noChangesItem()]
      : groups.map((group) => groupItem(repository, group));
  };

  /** The repositories the view lists in `window`. */
  const repositoriesOf = async (window: WindowTarget) =>
    deps.covering(((await workspaces.get(window))?.roots ?? []).map((root) => root.uri));

  async function children(parentId: string | null, window: WindowTarget): Promise<TreeItem[]> {
    if (parentId === null) {
      const repositories = await repositoriesOf(window);
      if (repositories.length === 0) return [noRepositoryItem()];
      labelsShown.clear();
      const labels = await Promise.all(
        repositories.map(async (repository) => {
          const label = await labelOf(repository);
          labelsShown.set(`${repository.backend}\0${repository.root}`, { repository, label });
          return label;
        }),
      );
      // A lone repository's header sits over its groups; several are rows to collapse.
      const row = (repository: Repository, index: number, lone: boolean) =>
        repositoryItem(repository, { lone, loading: !lone && deps.loading(repository), ref: labels[index]!, busy: deps.busy(repository) });
      if (repositories.length === 1) return [row(repositories[0]!, 0, true), ...groupsOf(repositories[0]!)];
      return repositories.map((repository, index) => row(repository, index, false));
    }
    loaded.add(parentId);
    const id = parseId(parentId);
    if (id === null) return [];
    if (id[0] === "repository") return groupsOf({ backend: id[1], root: id[2] });
    if (id[0] === "file") return [];
    const repository = { backend: id[1], root: id[2] };
    const deleted = new Set((deps.snapshot(repository)?.entries ?? []).filter((entry) => entry.status === "deleted").map((entry) => entry.file));
    return (await childrenOf(id, find({ ...repository, group: id[3] }), await layout(), await compact(), deleted)) ?? [];
  }

  /** Asks the rows to be fetched again. */
  async function invalidate() {
    if (view === null) return;
    await view.invalidate(null).catch(() => {});
    for (const id of [...loaded]) {
      await view.invalidate(id).catch(() => loaded.delete(id));
    }
  }

  /** Opens the file's diff, or shows the one open for it. */
  async function showFileChanges({ target, arguments: args }: CommandContext) {
    const request = requestOf(args);
    if (request === null) return;
    deps.selected(target.windowTarget, request.repository);
    // A click previews and leaves the focus in the tree, so typing still searches it.
    if (!(await deps.fileDiffs.show({ ...request, keepFocus: request.preview, target: target.windowTarget }))) {
      await workbench.showMessage("No changes to show for this file.");
    }
  }

  /** Selects the row of the file in the tree of `window`. */
  async function select(window: WindowTarget, repository: Repository, group: Group, file: string) {
    const path = await pathToFile(repository, group, file, await layout(), await compact());
    // A lone repository's groups are root rows.
    const above = (await repositoriesOf(window)).length > 1 ? [idOf(["repository", repository.backend, repository.root])] : [];
    // A window that does not show the view has nothing to select in.
    await view?.reveal([...above, ...path], window).catch(() => {});
  }

  /** Opens the next or previous file of the group that has a diff, at its first or last hunk. */
  async function stepFileChanges({ target, arguments: args }: CommandContext) {
    const request = requestOf(args);
    const direction = object(args)?.direction;
    if (request?.group === undefined || (direction !== "next" && direction !== "previous")) commands.unavailable();
    const { repository, file, group: groupId } = request;
    const window = target.windowTarget;
    const group = find({ ...repository, group: groupId });
    const start = direction === "next" ? "firstHunk" : "lastHunk";
    for (const beyond of group === undefined ? [] : filesBeyond(repository, group, file, await layout(), direction)) {
      if (!(await deps.fileDiffs.show({ repository, file: beyond, group: groupId, preview: true, start, target: window }))) continue;
      deps.selected(window, repository);
      await select(window, repository, group!, beyond);
      return;
    }
    await workbench.showMessage(direction === "next" ? "Last difference in the last file" : "First difference in the first file");
  }

  /** Runs the backends' stage or unstage actions on the rows selected in the tree, leaving out those that have none. */
  const stageSelected = (role: "stage" | "unstage") => async ({ target }: CommandContext) => {
    /** The rows each command acts on. */
    const runs = new Map<string, { multiple: boolean; rows: JsonValue[] }>();
    for (const id of (await workbench.treeSelection(target)).ids.map(parseId)) {
      if (id === null || id[0] === "repository") continue;
      const [kind, backend, root, group, uri = root] = id;
      const action = find({ backend, root, group })?.actions.find((candidate) => candidate.role === role && candidate.on.includes(kind));
      if (action === undefined) continue;
      const run = runs.get(action.command) ?? { multiple: action.multiple === true, rows: [] };
      run.rows.push({ repository: root, group, path: uri });
      runs.set(action.command, run);
    }
    if (runs.size === 0) commands.unavailable();
    for (const [command, { multiple, rows }] of runs) {
      for (const args of multiple ? [rows] : rows) await commands.invoke(command, args);
    }
  };

  /** Switches the open diff the toolbar button belongs to, without writing the setting. */
  async function toggleDiffBase({ arguments: args }: CommandContext) {
    const request = requestOf(args);
    if (request === null) return;
    await deps.fileDiffs.toggleBase(request.repository, request.file);
  }

  const registrations: Disposable[] = [];
  await settings.define({
    key: DIFF_BASE,
    type: "string",
    default: "head",
    description: "What a file's diff compares the working copy with: `head` for the last commit, with staged hunks dimmed, or `index` for the staged text.",
  });
  await settings.define({
    key: LAYOUT,
    type: "string",
    default: "list",
    description: "How the Changes view and the log list files: `list` for a flat list, `tree` for folders.",
  });
  await settings.define({
    key: COMPACT_FOLDERS,
    type: "boolean",
    default: true,
    description: "In the tree layout of the Changes view and the log, show a chain of folders that each hold only one changed folder as one row, such as src/main/java.",
  });
  view = await workbench.registerView({
    id: TREE_ID,
    title: "Changes",
    embedded: true,
    content: {
      kind: "tree",
      provider: { getChildren: (parentId, { window }) => children(parentId, window) },
      // Rows reference the files they change; their own actions replace the shared file items.
      resourceMenu: false,
    },
  });
  registrations.push(view);

  const layoutChanged = async () => {
    await invalidate();
    // The diffs step in the order the view shows.
    await deps.fileDiffs.refresh(null);
  };
  registrations.push(await settings.observe(LAYOUT, layoutChanged), await settings.observe(COMPACT_FOLDERS, invalidate));
  registrations.push(
    await commands.register(SHOW_FILE_CHANGES, showFileChanges, {
      title: "Show File Changes",
      icon: "diff.tab",
      description: "Open the changes of a file in its Changes group.",
      palette: false,
    }),
    await commands.registerForView(TREE_ID, SHOW_FILE_CHANGES, showFileChanges),
    await commands.register(TOGGLE_DIFF_BASE, toggleDiffBase, { title: "Compare with Staged", icon: "diff.tab", palette: false }),
    await commands.register(STEP_FILE_CHANGES, stepFileChanges, { palette: false }),
    await commands.register(
      OPEN_FILE,
      async ({ target, arguments: args }) => {
        const uri = object(args)?.uri;
        if (typeof uri === "string") await documents.open(uri, { target: target.windowTarget });
      },
      { icon: "file", palette: false },
    ),
    await commands.register(
      TOGGLE_LAYOUT,
      async () => {
        await settings.set(LAYOUT, (await layout()) === "tree" ? "list" : "tree");
      },
      { title: "Changes: Toggle Tree and List", description: "Switch the Changes view between folders and a flat list." },
    ),
  );

  return {
    tree: view,
    stageSelected,
    refreshStates: invalidate,
    async refreshRefs() {
      let changed = false;
      for (const [key, shown] of [...labelsShown]) {
        const label = await labelOf(shown.repository);
        if (label !== shown.label) {
          labelsShown.set(key, { repository: shown.repository, label });
          changed = true;
        }
      }
      if (changed) await invalidate();
    },
    async refresh(repository) {
      await invalidate();
      await deps.fileDiffs.refresh(repository);
    },
    async [Symbol.asyncDispose]() {
      for (const registration of registrations.reverse()) await registration[Symbol.asyncDispose]().catch(() => {});
    },
  };
}
