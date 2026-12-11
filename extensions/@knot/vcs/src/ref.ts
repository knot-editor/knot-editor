// The current ref: one status bar item, at the right end of the bar, that shows, in each window, what is
// checked out in the repository of the window's focused editor's file, or of
// its first root when no editor has a file. A window with neither shows nothing.
import { icons, windows, workbench } from "knot";
import type { JsonValue, StatusItem, WindowInfo, WindowTarget } from "knot";
import { isGone, type Repository } from "./repositories.js";
import { keyOf } from "./status.js";

type Ref = {
  label: string;
  tooltip?: string;
  command?: { name: string; arguments?: JsonValue };
};

export type RefDeps = {
  /** The document URI of a window's focused editor, or null. */
  fileOf(window: WindowInfo): Promise<string | null>;
  /** The repository of a file URI, given the window's roots. */
  find(file: string, roots: readonly string[]): Promise<Repository | null>;
  /** Every repository covering the window roots. */
  covering(roots: readonly string[]): Promise<Repository[]>;
  /** What the backend shows for a repository. */
  fetch(repository: Repository): Promise<Ref | null>;
  /** A backend whose contract no longer binds. */
  gone(backend: string): void;
  /** The item was brought up to date. */
  refreshed?(): void;
};

export type Refs = {
  /** The repositories or what they have checked out may have changed; resolves once the item shows it. */
  refresh(): Promise<void>;
  /** Shows `label` on the repository's item while an operation runs; null clears it. */
  busy(repository: Repository, label: string | null): void;
  [Symbol.asyncDispose](): Promise<void>;
};

const ID = "vcs.ref";
/** The right end of the bar, after the editor's items, where items that come and go never move it. */
const PLACE = { text: "", side: "right", priority: -100 } as const;

/** The folder name of a repository root URI. */
export function repositoryName(root: string): string {
  const trimmed = root.replace(/\/+$/, "");
  return decodeURIComponent(trimmed.slice(trimmed.lastIndexOf("/") + 1));
}

/** The path a file URI names, for display. */
function pathOf(uri: string): string {
  try {
    return decodeURIComponent(uri.replace(/^file:\/\//, "").replace(/\/+$/, ""));
  } catch {
    return uri;
  }
}

/** Keeps the item in step with every window. */
export async function createRefs(deps: RefDeps): Promise<Refs> {
  await icons.define("vcs.branch", { lucide: "git-branch" });
  await icons.define("vcs.busy", { lucide: "loader-circle" });
  const item: StatusItem = await workbench.registerStatusItem(ID, PLACE);
  /** The text each window shows now, so an unchanged value sends nothing. */
  const shown = new Map<WindowTarget, string>();
  /** The label of the operation each repository is running. */
  const busy = new Map<string, string>();
  let running = false;
  let pending = false;
  let closed = false;

  async function show(window: WindowInfo) {
    const roots = window.workspace.roots.map((root) => root.uri);
    const file = await deps.fileOf(window);
    let repository = file === null ? null : await deps.find(file, roots);
    if (repository === null && roots[0] !== undefined) repository = await deps.find(roots[0], roots);
    let ref: Ref | null = null;
    if (repository !== null) {
      try {
        ref = await deps.fetch(repository);
      } catch (error) {
        if (!isGone(error)) throw error;
        deps.gone(repository.backend);
      }
    }
    const working = repository === null ? undefined : busy.get(keyOf(repository));
    if (ref !== null && repository !== null) {
      const multi = (await deps.covering(roots)).length > 1;
      const path = pathOf(repository.root);
      ref = {
        ...ref,
        label: multi ? `${repositoryName(repository.root)} › ${ref.label}` : ref.label,
        tooltip: [working ?? ref.tooltip, path].filter((line) => line !== undefined).join("\n"),
      };
    }
    const key = JSON.stringify([ref, working !== undefined]);
    if (shown.get(window.target) === key) return;
    shown.set(window.target, key);
    await item.update(
      ref === null
        ? PLACE
        : { ...PLACE, text: ref.label, icon: working === undefined ? "vcs.branch" : "vcs.busy", ...(ref.tooltip === undefined ? {} : { tooltip: ref.tooltip }),
          ...(ref.command === undefined ? {} : { command: ref.command }),
        },
      { window: window.target },
    );
  }

  let loop: Promise<void> = Promise.resolve();

  function run(): Promise<void> {
    if (running) {
      pending = true;
      return loop;
    }
    running = true;
    loop = work();
    return loop;
  }

  async function work() {
    try {
      do {
        pending = false;
        if (closed) break;
        const all = await windows.list();
        for (const gone of [...shown.keys()]) if (!all.some((window) => window.target === gone)) shown.delete(gone);
        for (const window of all) {
          // A window closed meanwhile has nothing to update.
          await show(window).catch((error) => {
            const code = (error as { code?: string }).code;
            if (code !== "InvalidTarget") throw error;
          });
        }
      } while (pending);
    } finally {
      running = false;
    }
    deps.refreshed?.();
  }

  return {
    refresh: () => run().catch(() => {}),
    busy(repository, label) {
      if (label === null) busy.delete(keyOf(repository));
      else busy.set(keyOf(repository), label);
      void run().catch(() => {});
    },
    async [Symbol.asyncDispose]() {
      closed = true;
      await item[Symbol.asyncDispose]().catch(() => {});
    },
  };
}
