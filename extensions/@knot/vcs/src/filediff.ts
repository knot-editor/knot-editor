// The diff of a file: its baseline against the working copy, with staged hunks
// dimmed through the diff's `staged` text, or its staged text against the
// working copy. A file has one such diff tab, shared by the Changes view and
// Show Diff, which each new snapshot of its repository refreshes in place, so
// staging never moves or closes it. A request for the other base switches the
// tab. A deleted file has an empty modified side and an untracked one an empty
// original. A diff opened from a group of the Changes view steps to the group's
// other files past its last hunk; the latest request decides.
import { documents, settings, uris, windows } from "knot";
import type { Disposable, DocumentId, ViewNodeInfo, ViewTarget, WindowTarget } from "knot";
import { diffs } from "@knot/diff";
import type { Backend } from "./contract.js";
import { isContractNotFound, type Repository } from "./repositories.js";
import type { Direction } from "./navigation.js";
import { changesArguments, filesBeyond, OPEN_FILE, type Layout } from "./rows.js";
import type { Group, Snapshot, Status } from "./status.js";

/** What a file's diff compares the working copy with: the baseline (`head`) or the staged text (`index`). */
export type Base = "head" | "index";

declare module "knot" {
  interface Settings {
    /** What a file's diff compares the working copy with: `head`, the last commit, or `index`, the staged text. */
    "vcs.diff.base": string;
  }
}

export const DIFF_BASE = "vcs.diff.base";
export const TOGGLE_DIFF_BASE = "vcs.toggleDiffBase";
/** Opens the next or previous file of the group a diff was opened from. */
export const STEP_FILE_CHANGES = "vcs.stepFileChanges";

/** The base the setting names. */
export async function configuredBase(): Promise<Base> {
  return (await settings.get(DIFF_BASE)) === "index" ? "index" : "head";
}

export type FileDiffDeps = {
  /** What a repository's backend last reported. */
  snapshot(repository: Repository): Snapshot | undefined;
  /** The registered backend `id`; throws `BackendGone` without one. */
  backend(id: string): Backend;
  /** How the Changes view lists a group's files, which orders the steps. */
  layout(): Promise<Layout>;
  /** The set of open diffs changed. */
  changed(): void;
};

export type ShowRequest = {
  readonly repository: Repository;
  readonly file: string;
  /** Open as a preview tab, or show an open diff without keeping it. */
  readonly preview: boolean;
  /** Leave the focus where it is; absent, the diff takes it. */
  readonly keepFocus?: boolean;
  readonly target: WindowTarget;
  /** The line to open at, 0-based. */
  readonly line?: number;
  /** What to compare with; absent, the open diff keeps its base and a new one takes the `vcs.diff.base` setting. */
  readonly base?: Base;
  /** The group of the Changes view whose files the diff steps to; absent, it stays in its file. */
  readonly group?: string;
  /** The hunk to place the caret at, in place of `line`. */
  readonly start?: "firstHunk" | "lastHunk";
};

export type FileDiffs = Disposable & {
  /** Opens the file's diff, or shows the one open; false when it has no diff to show. */
  show(request: ShowRequest): Promise<boolean>;
  /** Brings the diffs of a repository, or of all (null), up to what its backend now reports. */
  refresh(repository: Repository | null): Promise<void>;
  /** Switches the open diff of the file to the other base; one not open is ignored. */
  toggleBase(repository: Repository, file: string): Promise<void>;
  /** The open diffs whose modified side is a document: the document, the tab that shows it, and its base. */
  views(): readonly { readonly document: DocumentId; readonly tab: ViewTarget; readonly base: Base }[];
};

/** The texts of a file's diff. */
type Sides = {
  readonly original: { readonly label: string; readonly text: string };
  /** The text between the baseline and the working file; the original when equal. */
  readonly staged: string;
  readonly deleted: boolean;
};

type Open = {
  readonly id: string;
  readonly repository: Repository;
  readonly file: string;
  readonly deleted: boolean;
  /** The working document and the tab showing it, null when the file has no working copy. */
  readonly view: { readonly document: DocumentId; readonly tab: ViewTarget } | null;
  base: Base;
  /** The group whose files the diff steps to, null when it stays in its file. */
  group: string | null;
  /** The tab was kept, not a preview. */
  kept: boolean;
};

/** Whether an editor beneath `node` shows `document`. */
function showsDocument(node: ViewNodeInfo, document: DocumentId): boolean {
  return node.kind === "editor" ? node.document === document : node.children.some((child) => showsDocument(child, document));
}

/** The composite tabs of every window. */
async function compositeTabs() {
  return (await windows.list()).flatMap((window) =>
    window.panes.flatMap((pane) => pane.tabs.filter((tab) => tab.kind === "composite")),
  );
}

/** The toolbar buttons of a file's diff: the backend's hover actions on files in the groups listing it, then open, and the base switch at the right. */
function actionsOf(repository: Repository, file: string, groups: readonly Group[], base: Base) {
  const backend = groups
    .filter((group) => group.files.includes(file))
    .flatMap((group) =>
      group.actions
        .filter((action) => action.on.includes("file") && action.showOnHover === true && action.icon !== undefined)
        .map(({ label, icon, command, multiple }) => {
          const row = { repository: repository.root, group: group.id, path: file };
          return { label, icon: icon!, command, arguments: multiple === true ? [row] : row };
        }),
    );
  return [
    ...backend,
    { label: "Open File", icon: "vcs.openFile", command: OPEN_FILE, arguments: { uri: file } },
    {
      label: "Compare with Staged",
      icon: "vcs.compareStaged",
      command: TOGGLE_DIFF_BASE,
      arguments: { backend: repository.backend, repository: repository.root, file },
      toggled: base === "index",
      placement: "end" as const,
    },
  ];
}

const keyOf = (repository: Repository, file: string) => JSON.stringify([repository.backend, repository.root, file]);

export function createFileDiffs(deps: FileDiffDeps): FileDiffs {
  const open = new Map<string, Open>();

  /** The sides of the file's diff, or null when it has none. */
  async function sidesOf(repository: Repository, file: string, base: Base): Promise<Sides | null> {
    const status: Status | undefined = deps.snapshot(repository)?.entries.find((entry) => entry.file === file)?.status;
    const answer = await deps.backend(repository.backend).baseline({ repository: repository.root, file });
    const deleted = status === "deleted";
    if (answer === null) {
      return status === "untracked" || status === "added" ? { original: { label: "Empty", text: "" }, staged: "", deleted } : null;
    }
    const staged = answer.staged ?? answer.text;
    if (base === "index") return { original: { label: "Staged", text: staged }, staged, deleted };
    const label = status === "added" ? "Empty" : (deps.snapshot(repository)?.ref?.label ?? "Baseline");
    return { original: { label, text: answer.text }, staged, deleted };
  }

  /** The toolbar buttons for the file as its repository's groups list it now. */
  const buttonsOf = (repository: Repository, file: string, base: Base) =>
    actionsOf(repository, file, deps.snapshot(repository)?.groups ?? [], base);

  /** What the diff of `file` opens past its last and first hunk; none when it was opened from no group. */
  async function stepsOf(repository: Repository, file: string, groupId: string | null) {
    if (groupId === null) return {};
    const group = deps.snapshot(repository)?.groups.find(({ id }) => id === groupId);
    const layout = await deps.layout();
    const step = (direction: Direction) => {
      const beyond = group === undefined ? undefined : filesBeyond(repository, group, file, layout, direction)[0];
      if (beyond === undefined) return {};
      return { [direction]: { label: uris.name(beyond), command: STEP_FILE_CHANGES, arguments: { ...changesArguments(repository, groupId, file), direction } } };
    };
    return { steps: { ...step("previous"), ...step("next") } };
  }

  async function close(key: string) {
    const shown = open.get(key);
    open.delete(key);
    if (shown !== undefined) await (await diffs.client()).close(shown.id).catch(() => {});
    deps.changed();
  }

  /** Shows the diff open for `key` as `request` asks; false when it is gone. */
  async function reuse(key: string, { preview, keepFocus = false, base, group, start }: ShowRequest) {
    const shown = open.get(key);
    if (shown === undefined) return false;
    try {
      if (base !== undefined && shown.base !== base) await switchTo(key, shown, base);
      const client = await diffs.client();
      if (!preview) {
        await client.keep(shown.id);
        shown.kept = true;
      }
      shown.group = group ?? null;
      await client.setSteps({ id: shown.id, ...(await stepsOf(shown.repository, shown.file, shown.group)) });
      await client.activate({ id: shown.id, ...(keepFocus ? { focus: false } : {}), ...(start === undefined ? {} : { start }) });
      return true;
    } catch {
      // A later preview replaced it.
      open.delete(key);
      deps.changed();
      return false;
    }
  }

  let showing: Promise<unknown> = Promise.resolve();

  /** Brings the open diff up to what its backend reports for `base`. */
  async function update(shown: Open, base: Base) {
    const sides = await sidesOf(shown.repository, shown.file, base);
    if (sides === null || sides.deleted !== shown.deleted) return false;
    const client = await diffs.client();
    await client.setText({ id: shown.id, side: "original", text: sides.original.text, label: sides.original.label, ...(base !== shown.base ? { refold: true } : {}) });
    await client.setText({ id: shown.id, side: "staged", text: sides.staged });
    shown.base = base;
    await client.setActions({ id: shown.id, actions: buttonsOf(shown.repository, shown.file, base) });
    await client.setSteps({ id: shown.id, ...(await stepsOf(shown.repository, shown.file, shown.group)) });
    return true;
  }

  /** Switches the open diff to `base`, closing it when the file has no diff there. */
  async function switchTo(key: string, shown: Open, base: Base) {
    if (await update(shown, base)) deps.changed();
    else await close(key);
  }

  async function run(request: ShowRequest) {
    const { repository, file, preview, keepFocus = false, target, line, base: requested, start } = request;
    const group = request.group ?? null;
    const key = keyOf(repository, file);
    if (await reuse(key, request)) return true;
    const base = requested ?? (await configuredBase());
    const sides = await sidesOf(repository, file, base).catch((error) => {
      if (!isContractNotFound(error)) throw error;
      return null;
    });
    if (sides === null) return false;
    // The file's language, so snapshot sides wrap and highlight like the document;
    // a file that no longer exists has none.
    const loaded = sides.deleted ? null : await documents.load(file, { target }).catch(() => null);
    // A binary file has no text to compare.
    if (loaded === null && !sides.deleted) return false;
    const language = loaded === null ? {} : { language: loaded.language };
    const modified = loaded === null ? { label: "Working Copy", text: "", ...language } : { label: "Working Copy", document: loaded.id };
    const before = new Set((await compositeTabs()).map((tab) => tab.target));
    const id = await (await diffs.client()).open({
      original: { ...sides.original, ...language },
      modified,
      title: `Diff: ${uris.name(file)}`,
      path: file,
      ...(line === undefined ? {} : { line }),
      ...(preview ? { preview } : {}),
      ...(keepFocus ? { focus: false } : {}),
      ...(sides.staged === sides.original.text ? {} : { staged: sides.staged }),
      actions: buttonsOf(repository, file, base),
      ...(start === undefined ? {} : { start }),
      ...(await stepsOf(repository, file, group)),
    });
    // The tab the diff opened is the new one that shows the working document.
    const tab = loaded === null ? undefined : (await compositeTabs()).find((candidate) => !before.has(candidate.target) && showsDocument(candidate.root, loaded.id));
    const view = loaded === null || tab === undefined ? null : { document: loaded.id, tab: tab.target };
    open.set(key, { id, repository, file, deleted: sides.deleted, view, base, group, kept: !preview });
    deps.changed();
    return true;
  }

  /** Runs `work` after the requests before it, so it sees a diff they are still opening. */
  function queue<T>(work: () => Promise<T>): Promise<T> {
    const result = showing.then(work);
    showing = result.catch(() => {});
    return result;
  }

  async function refreshNow(repository: Repository | null) {
    for (const [key, shown] of [...open]) {
      if (repository !== null && (shown.repository.backend !== repository.backend || shown.repository.root !== repository.root)) continue;
      // A diff outlives its backend, which may be restarting: it is refreshed once the status is known again.
      if (deps.snapshot(shown.repository) === undefined) continue;
      try {
        if (!(await update(shown, shown.base))) await close(key);
      } catch (error) {
        // Its backend stopped, or the tab was closed.
        if (!isContractNotFound(error)) open.delete(key);
      }
    }
  }

  return {
    // A second gesture sees the diff the first is still opening.
    show: (request) => queue(() => run(request)),
    views() {
      return [...open.values()].flatMap(({ view, base }) => (view === null ? [] : [{ ...view, base }]));
    },
    // Queued, so it sees a diff whose opening is still in flight.
    toggleBase: (repository, file) =>
      queue(async () => {
        const key = keyOf(repository, file);
        const shown = open.get(key);
        if (shown === undefined) return;
        try {
          await switchTo(key, shown, shown.base === "index" ? "head" : "index");
        } catch (error) {
          // Its backend stopped, or the tab was closed.
          if (!isContractNotFound(error)) open.delete(key);
        }
      }),
    // A change that arrives while a diff opens reaches it.
    refresh: (repository) => queue(() => refreshNow(repository)),
    async [Symbol.asyncDispose]() {
      for (const key of [...open.keys()]) await close(key);
    },
  };
}
