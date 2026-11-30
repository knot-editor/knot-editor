// The diff of a file: its baseline against the working copy, with staged hunks
// dimmed through the diff's `staged` text. A file has one such diff tab, shared
// by the Changes view and Compare with Last Commit, which each new snapshot of
// its repository refreshes in place, so staging never moves or closes it. A
// deleted file has an empty modified side and an untracked one an empty
// original.
import { documents } from "knot";
import type { Disposable, WindowTarget } from "knot";
import { diffs } from "@knot/diff";
import { backendContract } from "./contract.js";
import { isGone, type Repository } from "./repositories.js";
import type { Snapshot, Status } from "./status.js";

export type FileDiffDeps = {
  /** What a repository's backend last reported. */
  snapshot(repository: Repository): Snapshot | undefined;
  /** A backend whose contract no longer binds. */
  gone(backend: string): void;
};

export type ShowRequest = {
  readonly repository: Repository;
  readonly file: string;
  /** Open as a preview tab, or show an open diff without keeping it. */
  readonly preview: boolean;
  readonly target: WindowTarget;
  /** The line to open at, 0-based. */
  readonly line?: number;
};

export type FileDiffs = Disposable & {
  /** Opens the file's diff, or shows the one open; false when it has no diff to show. */
  show(request: ShowRequest): Promise<boolean>;
  /** Brings the diffs of a repository, or of all (null), up to what its backend now reports. */
  refresh(repository: Repository | null): Promise<void>;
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
  /** The tab was kept, not a preview. */
  kept: boolean;
};

const keyOf = (repository: Repository, file: string) => JSON.stringify([repository.backend, repository.root, file]);

export function createFileDiffs(deps: FileDiffDeps): FileDiffs {
  const open = new Map<string, Open>();

  /** What the backend shows as the ref of the repository. */
  async function refLabel(repository: Repository) {
    try {
      return (await (await backendContract(repository.backend).client()).ref(repository.root))?.label ?? "Baseline";
    } catch (error) {
      if (!isGone(error)) throw error;
      deps.gone(repository.backend);
      return "Baseline";
    }
  }

  /** The sides of the file's diff, or null when it has none. */
  async function sidesOf(repository: Repository, file: string): Promise<Sides | null> {
    const status: Status | undefined = deps.snapshot(repository)?.entries.find((entry) => entry.file === file)?.status;
    let answer;
    try {
      answer = await (await backendContract(repository.backend).client()).baseline({ repository: repository.root, file });
    } catch (error) {
      if (!isGone(error)) throw error;
      deps.gone(repository.backend);
      return null;
    }
    const deleted = status === "deleted";
    if (answer === null) {
      return status === "untracked" || status === "added" ? { original: { label: "Empty", text: "" }, staged: "", deleted } : null;
    }
    const label = status === "added" ? "Empty" : await refLabel(repository);
    return { original: { label, text: answer.text }, staged: answer.staged ?? answer.text, deleted };
  }

  async function close(key: string) {
    const shown = open.get(key);
    open.delete(key);
    if (shown !== undefined) await (await diffs.client()).close(shown.id).catch(() => {});
  }

  /** Shows the diff open for `key`, keeping it unless `preview`; false when it is gone. */
  async function reuse(key: string, preview: boolean) {
    const shown = open.get(key);
    if (shown === undefined) return false;
    try {
      const client = await diffs.client();
      if (!preview) {
        await client.keep(shown.id);
        shown.kept = true;
      }
      await client.activate(shown.id);
      return true;
    } catch {
      // A later preview replaced it.
      open.delete(key);
      return false;
    }
  }

  let showing: Promise<unknown> = Promise.resolve();

  async function run({ repository, file, preview, target, line }: ShowRequest) {
    const key = keyOf(repository, file);
    if (await reuse(key, preview)) return true;
    const sides = await sidesOf(repository, file);
    if (sides === null) return false;
    // The file's language, so snapshot sides wrap and highlight like the document;
    // a file that no longer exists has none.
    const loaded = sides.deleted ? null : await documents.load(file, { target }).catch(() => null);
    const language = loaded === null ? {} : { language: loaded.language };
    const modified = loaded === null ? { label: "Working Copy", text: "", ...language } : { label: "Working Copy", document: loaded.id };
    const id = await (await diffs.client()).open({
      original: { ...sides.original, ...language },
      modified,
      title: `Diff: ${decodeURIComponent(file.slice(file.lastIndexOf("/") + 1))}`,
      path: file,
      ...(line === undefined ? {} : { line }),
      ...(preview ? { preview } : {}),
      ...(sides.staged === sides.original.text ? {} : { staged: sides.staged }),
    });
    open.set(key, { id, repository, file, deleted: sides.deleted, kept: !preview });
    return true;
  }

  return {
    // Requests run one at a time, so a second gesture sees the diff the first is still opening.
    show(request) {
      const result = showing.then(() => run(request));
      showing = result.catch(() => {});
      return result;
    },
    async refresh(repository) {
      for (const [key, shown] of [...open]) {
        if (repository !== null && (shown.repository.backend !== repository.backend || shown.repository.root !== repository.root)) continue;
        try {
          const sides = await sidesOf(shown.repository, shown.file);
          if (sides === null || sides.deleted !== shown.deleted) {
            await close(key);
            continue;
          }
          const client = await diffs.client();
          await client.setText({ id: shown.id, side: "original", text: sides.original.text });
          await client.setText({ id: shown.id, side: "staged", text: sides.staged });
        } catch {
          // The tab was closed.
          open.delete(key);
        }
      }
    },
    async [Symbol.asyncDispose]() {
      for (const key of [...open.keys()]) await close(key);
    },
  };
}
