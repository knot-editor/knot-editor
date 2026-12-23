// File status: each known repository's changed files are pulled from its
// backend and painted on resources as one decoration source. A file shows its
// status as a color, a letter badge, and a tooltip; each folder above a change
// takes the color of its most important change, up to the repository root.
import { decorations, themes } from "knot";
import type { DecorationSource, JsonValue, ResourceDecoration } from "knot";
import { contains, directoryOf, type Repository } from "./repositories.js";

export type Status = "added" | "modified" | "deleted" | "renamed" | "untracked" | "conflicted";
export type Entry = { readonly file: string; readonly status: Status };

/** An action a group offers on its rows; `command` is one of the backend's own. */
export type GroupAction = {
  readonly label: string;
  readonly icon?: string;
  readonly command: string;
  readonly on: readonly ("group" | "folder" | "file")[];
  readonly menuOnly?: boolean;
  readonly group?: string;
  readonly order?: number;
  readonly showOnHover?: boolean;
  readonly role?: "stage" | "unstage";
};

/** A list of changed files the backend shows together, as file URIs. */
export type Group = {
  readonly id: string;
  readonly label: string;
  readonly files: readonly string[];
  readonly actions: readonly GroupAction[];
};

/** What is checked out; `command` is one of the backend's own, which clicking the ref item runs. */
export type Ref = {
  readonly label: string;
  readonly tooltip?: string;
  readonly command?: { readonly name: string; readonly arguments?: JsonValue };
};

/** What a backend reports of a repository's status. */
export type Report = { readonly files: readonly Entry[]; readonly groups: readonly Group[]; readonly ref: Ref | null };

/** A repository, what its backend reported as changed, and its ref. */
export type Snapshot = {
  readonly repository: Repository;
  readonly entries: readonly Entry[];
  readonly groups: readonly Group[];
  readonly ref: Ref | null;
};

/** Most important first: the status a folder takes when its changes differ. */
const PRIORITY: readonly Status[] = ["conflicted", "deleted", "modified", "renamed", "added", "untracked"];

const LABELS: Record<Status, { badge: string; tooltip: string }> = {
  added: { badge: "A", tooltip: "Added" },
  modified: { badge: "M", tooltip: "Modified" },
  deleted: { badge: "D", tooltip: "Deleted" },
  renamed: { badge: "R", tooltip: "Renamed" },
  untracked: { badge: "U", tooltip: "Untracked" },
  conflicted: { badge: "C", tooltip: "Conflicted" },
};

const colorOf = (status: Status) => `vcs.${status}`;

/** What a file with `status` shows, wherever it is listed. */
export function fileDecoration(status: Status) {
  const { badge, tooltip } = LABELS[status];
  return { color: colorOf(status), badge: { text: badge }, tooltip };
}

/** What a folder shows whose changes have `statuses`: the color of the most important one. */
export const folderDecoration = (statuses: Iterable<Status>) => ({
  color: colorOf([...statuses].reduce((one, other) => (rank(other) < rank(one) ? other : one))),
});

/** Defines the color keys; those without a counterpart in the diff colors pick their own. */
export async function defineColors() {
  const colors: Record<Status, { description: string; dark: string; light: string }> = {
    added: { description: "A file added to version control.", dark: "diff.added", light: "diff.added" },
    modified: { description: "A file that differs from the version control baseline.", dark: "diff.modified", light: "diff.modified" },
    deleted: { description: "A file removed from the working tree.", dark: "diff.removed", light: "diff.removed" },
    renamed: { description: "A file renamed against the version control baseline.", dark: "#a78bfa", light: "#6d4bc4" },
    untracked: { description: "A file version control does not track yet.", dark: "#d6b25e", light: "#8a6a00" },
    conflicted: { description: "A file with an unresolved merge conflict.", dark: "#f0629f", light: "#c2256f" },
  };
  for (const status of PRIORITY) {
    const { description, dark, light } = colors[status];
    await themes.defineColor({ key: colorOf(status), description, defaults: { dark, light } });
  }
}

const rank = (status: Status) => PRIORITY.indexOf(status);

/** The folders from the one holding `file` up to and including `root`. */
function ancestors(root: string, file: string): string[] {
  const top = root.length > 1 && root.endsWith("/") ? root.slice(0, -1) : root;
  const folders: string[] = [];
  let folder = directoryOf(file);
  while (contains(top, folder)) {
    folders.push(folder);
    const next = directoryOf(folder);
    if (folder === top || next === folder) break;
    folder = next;
  }
  return folders;
}

/**
 * What each resource shows. Where repositories nest, a file belongs to the
 * deepest one, so an outer repository's entries inside a nested one, such as
 * the nested folder it reports as untracked, are dropped.
 */
export function decorate(snapshots: readonly Snapshot[]): Map<string, ResourceDecoration> {
  const files = new Map<string, Status>();
  const folders = new Map<string, Set<Status>>();
  for (const { repository, entries } of snapshots) {
    const inner = snapshots
      .map((other) => other.repository.root)
      .filter((root) => root.length > repository.root.length && contains(repository.root, root));
    for (const { file, status } of entries) {
      if (inner.some((root) => contains(root, file)) || files.has(file)) continue;
      files.set(file, status);
      for (const folder of ancestors(repository.root, file)) {
        const known = folders.get(folder);
        if (known === undefined) folders.set(folder, new Set([status]));
        else known.add(status);
      }
    }
  }
  const result = new Map<string, ResourceDecoration>();
  for (const [folder, statuses] of folders) result.set(folder, folderDecoration(statuses));
  for (const [file, status] of files) result.set(file, fileDecoration(status));
  return result;
}

export type StatusDeps = {
  /** Every repository whose status is shown. */
  known(): Promise<Repository[]>;
  /** The status of one repository. */
  fetch(repository: Repository): Promise<Report>;
  /**
   * A repository's snapshot was replaced, or null when the shown repositories
   * changed. Resolves once the views show it.
   */
  changed(repository: Repository | null): void | Promise<void>;
  /** Which repositories are being pulled changed; resolves once the views show it. */
  loadingChanged(): void | Promise<void>;
};

export type Statuses = {
  /**
   * The known repositories, or one repository's status, may have changed;
   * `key` is `keyOf` of that repository. Without a key, the repositories are
   * found again and those not shown yet are pulled. Resolves once the pull,
   * and the views showing its result, are done.
   */
  request(key?: string): Promise<void>;
  /** Whether a pull of the repository's status is in flight. */
  loading(repository: Repository): boolean;
  /** Drops what a backend reported, so its repositories are pulled again if it comes back. */
  forget(backend: string): void;
  /** What the backend last reported of a repository, if it has been pulled. */
  snapshot(repository: Repository): Snapshot | undefined;
  [Symbol.asyncDispose](): Promise<void>;
};

/** Identifies a repository; its root may be spelled with or without a trailing slash. */
export const keyOf = (repository: Repository) => `${repository.backend}\0${repository.root.replace(/\/+$/, "")}`;

/** One repository's pulls: one in flight and at most one more queued. */
type Slot = { running: boolean; pending: boolean; loop: Promise<void> };

/** Keeps the decorations in step with the known repositories' status. */
export function createStatuses(deps: StatusDeps): Statuses {
  const snapshots = new Map<string, Snapshot>();
  const slots = new Map<string, Slot>();
  /** The repositories whose status is being pulled. */
  const loading = new Set<string>();
  /** The repositories found by the last discovery. */
  let current: Repository[] = [];
  /** What the source holds now, as JSON by URI. */
  let published = new Map<string, string>();
  let source: DecorationSource | null = null;
  /** Publishes run one after another, each from the state it finds. */
  let chain: Promise<void> = Promise.resolve();
  let discovering = false;
  let rediscover = false;
  let closed = false;

  async function publish() {
    if (closed) return;
    const wanted = decorate(current.flatMap((repository) => snapshots.get(keyOf(repository)) ?? []));
    const changes: Record<string, ResourceDecoration | null> = {};
    const next = new Map<string, string>();
    for (const [uri, decoration] of wanted) {
      const json = JSON.stringify(decoration);
      next.set(uri, json);
      if (published.get(uri) !== json) changes[uri] = decoration;
    }
    for (const uri of published.keys()) if (!next.has(uri)) changes[uri] = null;
    if (Object.keys(changes).length === 0) return;
    source ??= await decorations.createSource();
    await source.set(changes);
    published = next;
  }

  const rebuild = () => {
    chain = chain.then(publish).catch(() => {});
  };

  async function fetch(repository: Repository) {
    const key = keyOf(repository);
    try {
      const { files, groups, ref } = await deps.fetch(repository);
      snapshots.set(key, { repository, entries: files, groups, ref });
    } catch {
      // A repository whose status failed keeps what it showed; one that never had any shows none.
    }
  }

  function pull(repository: Repository): Promise<void> {
    const key = keyOf(repository);
    const slot = slots.get(key) ?? { running: false, pending: false, loop: Promise.resolve() };
    slots.set(key, slot);
    if (slot.running) {
      slot.pending = true;
      return slot.loop;
    }
    slot.running = true;
    slot.loop = (async () => {
      try {
        do {
          slot.pending = false;
          if (closed) break;
          loading.add(key);
          await Promise.resolve(deps.loadingChanged()).catch(() => {});
          await fetch(repository);
          rebuild();
          loading.delete(key);
          await deps.changed(repository);
        } while (slot.pending);
      } finally {
        loading.delete(key);
        slot.running = false;
      }
    })();
    return slot.loop;
  }

  async function discover() {
    if (discovering) {
      rediscover = true;
      return;
    }
    discovering = true;
    try {
      do {
        rediscover = false;
        if (closed) break;
        current = await deps.known();
        const keys = new Set(current.map(keyOf));
        for (const key of [...snapshots.keys()]) if (!keys.has(key)) snapshots.delete(key);
        for (const key of [...slots.keys()]) if (!keys.has(key) && !slots.get(key)?.running) slots.delete(key);
        rebuild();
        await deps.changed(null);
        await Promise.all(current.filter((repository) => !snapshots.has(keyOf(repository))).map(pull));
      } while (rediscover);
    } finally {
      discovering = false;
    }
  }

  return {
    loading: (repository) => loading.has(keyOf(repository)),
    snapshot: (repository) => snapshots.get(keyOf(repository)),
    forget(backend) {
      for (const [key, { repository }] of [...snapshots]) if (repository.backend === backend) snapshots.delete(key);
    },
    async request(key) {
      const known = key === undefined ? undefined : current.find((repository) => keyOf(repository) === key);
      await (known === undefined ? discover() : pull(known)).catch(() => {});
    },
    async [Symbol.asyncDispose]() {
      closed = true;
      await chain;
      await source?.[Symbol.asyncDispose]().catch(() => {});
      source = null;
    },
  };
}
