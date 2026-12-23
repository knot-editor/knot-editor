// The diffs of the files a commit changed, against its first parent. Both
// sides are read-only texts that never change, so a diff is opened and then
// only shown again: each commit and file has at most one tab.
import { languages } from "knot";
import type { Disposable } from "knot";
import { diffs } from "@knot/diff";
import type { Backend } from "./contract.js";
import type { Repository } from "./repositories.js";
import { nameOf, type CommitFile } from "./rows.js";

export type CommitDiffRequest = {
  readonly repository: Repository;
  readonly commit: string;
  /** The file, as the commit names it. */
  readonly file: string;
  /** What the commit did to the file, and the commit to compare with, null for a root commit; the backend is asked without it. */
  readonly known?: { readonly parent: string | null; readonly change: CommitFile };
  /** Open as a preview tab that leaves the focus where it is, or show an open diff without keeping it. */
  readonly preview: boolean;
};

export type CommitDiffs = Disposable & {
  /** Opens the file's diff, or shows the one open; false when a side has no text to show. */
  show(request: CommitDiffRequest): Promise<boolean>;
};

/** How a commit is named to the user. */
export const shortHash = (commit: string) => commit.slice(0, 8);

const EMPTY = { label: "Empty", text: "" };

/** `backend` answers the registered backend of an ID; it throws `BackendGone` without one. */
export function createCommitDiffs(backend: (id: string) => Backend): CommitDiffs {
  /** The ID of each open diff, by what it shows. One whose tab was closed stays until it is asked for again. */
  const open = new Map<string, string>();

  async function sideOf(repository: Repository, commit: string, file: string) {
    const text = await backend(repository.backend).textAt({ repository: repository.root, commit, file });
    return text === null ? null : { label: shortHash(commit), text, language: await languages.forFile(file) };
  }

  /** Shows the diff open for `key`; false when there is none. */
  async function reuse(key: string, preview: boolean): Promise<boolean> {
    const id = open.get(key);
    if (id === undefined) return false;
    try {
      const client = await diffs.client();
      if (!preview) await client.keep(id);
      await client.activate({ id, focus: !preview });
      return true;
    } catch {
      // Its tab was closed, or a later preview replaced it.
      open.delete(key);
      return false;
    }
  }

  async function changeOf({ repository, commit, file }: CommitDiffRequest) {
    const { parent, files } = await backend(repository.backend).commitDetails({ repository: repository.root, commit });
    const change = files.find((each) => each.file === file);
    if (change === undefined) throw new Error(`${shortHash(commit)} did not change ${nameOf(file)}`);
    return { parent, change };
  }

  async function run(request: CommitDiffRequest): Promise<boolean> {
    const { repository, commit, file, preview } = request;
    const key = JSON.stringify([repository.backend, repository.root, commit, file]);
    if (await reuse(key, preview)) return true;
    const { parent, change } = request.known ?? (await changeOf(request));
    const { status, oldFile = file } = change;
    const [original, modified] = await Promise.all([
      status === "added" || parent === null ? EMPTY : sideOf(repository, parent, oldFile),
      status === "deleted" ? EMPTY : sideOf(repository, commit, file),
    ]);
    if (original === null || modified === null) return false;
    const title = `Diff: ${nameOf(file)} (${shortHash(commit)})`;
    open.set(key, await (await diffs.client()).open({ original, modified, title, path: file, preview, focus: !preview }));
    return true;
  }

  let showing: Promise<unknown> = Promise.resolve();

  return {
    // One at a time, so a double click finds the diff its first click is still opening.
    show(request) {
      const result = showing.then(() => run(request));
      showing = result.catch(() => {});
      return result;
    },
    async [Symbol.asyncDispose]() {
      for (const id of open.values()) await (await diffs.client()).close(id).catch(() => {});
      open.clear();
    },
  };
}
