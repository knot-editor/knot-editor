// The diffs of the files a commit changed, against its first parent. Both
// sides are read-only texts that never change, so a diff is opened and then
// only shown again: each commit and file has at most one tab. A diff opened from
// a commit's files steps to the commit's other files past its last hunk; the
// latest request decides.
import { languages, uris } from "knot";
import type { Disposable } from "knot";
import { diffs } from "@knot/diff";
import type { Backend } from "./contract.js";
import type { Direction } from "./navigation.js";
import type { Repository } from "./repositories.js";
import { filesBeyond, type CommitFile, type FileGroup, type Layout } from "./rows.js";

/** Opens the next or previous file of the commit a diff shows. */
export const STEP_COMMIT_CHANGES = "vcs.log.stepFileChanges";

export type CommitDiffRequest = {
  readonly repository: Repository;
  readonly commit: string;
  /** The file, as the commit names it. */
  readonly file: string;
  /** Open as a preview tab, or show an open diff without keeping it. */
  readonly preview: boolean;
  /** Leave the focus where it is; absent, the diff takes it. */
  readonly keepFocus?: boolean;
  /** Step to the commit's other files; absent, the diff stays in its file. */
  readonly steps?: boolean;
  /** The hunk to place the caret at. */
  readonly start?: "firstHunk" | "lastHunk";
};

export type CommitDiffs = Disposable & {
  /** Opens the file's diff, or shows the one open; false when a side has no text to show. */
  show(request: CommitDiffRequest): Promise<boolean>;
  /** Orders the steps of the open diffs again, after a change of layout. */
  reorder(): Promise<void>;
};

type Open = {
  readonly id: string;
  readonly repository: Repository;
  readonly file: string;
  /** The files of its commit. */
  readonly group: FileGroup;
  /** It steps to the commit's other files. */
  steps: boolean;
};

/** How a commit is named to the user. */
export const shortHash = (commit: string) => commit.slice(0, 8);

/** The files a commit changed, as a group whose ID is the commit. */
export const groupOf = (commit: string, files: readonly CommitFile[]): FileGroup => ({
  id: commit,
  label: "",
  files: files.map(({ file }) => file),
  actions: [],
  changes: new Map(files.map((file) => [file.file, file])),
});

const EMPTY = { label: "Empty", text: "" };

/**
 * `backend` answers the registered backend of an ID; it throws `BackendGone`
 * without one. `layout` is how the log lists a commit's files, which orders the
 * steps.
 */
export function createCommitDiffs(backend: (id: string) => Backend, layout: () => Promise<Layout>): CommitDiffs {
  /** Each open diff, by what it shows. One whose tab was closed stays until it is asked for again. */
  const open = new Map<string, Open>();

  async function sideOf(repository: Repository, commit: string, file: string) {
    const text = await backend(repository.backend).textAt({ repository: repository.root, commit, file });
    return text === null ? null : { label: shortHash(commit), text, language: await languages.forFile(file) };
  }

  /** What the diff opens past its last and first hunk; none when it stays in its file. */
  async function stepsOf({ repository, file, group, steps }: Omit<Open, "id">) {
    if (!steps) return {};
    const order = await layout();
    const step = (direction: Direction) => {
      const beyond = filesBeyond(repository, group, file, order, direction)[0];
      if (beyond === undefined) return {};
      const args = { backend: repository.backend, repository: repository.root, commit: group.id, file, direction };
      return { [direction]: { label: uris.name(beyond), command: STEP_COMMIT_CHANGES, arguments: args } };
    };
    return { steps: { ...step("previous"), ...step("next") } };
  }

  /** Shows the diff open for `key` as `request` asks; false when there is none. */
  async function reuse(key: string, { preview, keepFocus = false, steps = false, start }: CommitDiffRequest): Promise<boolean> {
    const shown = open.get(key);
    if (shown === undefined) return false;
    try {
      const client = await diffs.client();
      if (!preview) await client.keep(shown.id);
      shown.steps = steps;
      await client.setSteps({ id: shown.id, ...(await stepsOf(shown)) });
      await client.activate({ id: shown.id, focus: !keepFocus, ...(start === undefined ? {} : { start }) });
      return true;
    } catch {
      // Its tab was closed, or a later preview replaced it.
      open.delete(key);
      return false;
    }
  }

  async function run(request: CommitDiffRequest): Promise<boolean> {
    const { repository, commit, file, preview, keepFocus = false, steps = false, start } = request;
    const key = JSON.stringify([repository.backend, repository.root, commit, file]);
    if (await reuse(key, request)) return true;
    const { parent, files } = await backend(repository.backend).commitDetails({ repository: repository.root, commit });
    const change = files.find((each) => each.file === file);
    if (change === undefined) throw new Error(`${shortHash(commit)} did not change ${uris.name(file)}`);
    const { status, oldFile = file } = change;
    const [original, modified] = await Promise.all([
      status === "added" || parent === null ? EMPTY : sideOf(repository, parent, oldFile),
      status === "deleted" ? EMPTY : sideOf(repository, commit, file),
    ]);
    if (original === null || modified === null) return false;
    const shown = { repository, file, group: groupOf(commit, files), steps };
    const id = await (await diffs.client()).open({
      original,
      modified,
      title: `Diff: ${uris.name(file)} (${shortHash(commit)})`,
      path: file,
      preview,
      focus: !keepFocus,
      ...(start === undefined ? {} : { start }),
      ...(await stepsOf(shown)),
    });
    open.set(key, { id, ...shown });
    return true;
  }

  async function reorderNow() {
    for (const [key, shown] of [...open]) {
      if (!shown.steps) continue;
      try {
        await (await diffs.client()).setSteps({ id: shown.id, ...(await stepsOf(shown)) });
      } catch {
        // Its tab was closed.
        open.delete(key);
      }
    }
  }

  let showing: Promise<unknown> = Promise.resolve();

  /** Runs `work` after the requests before it. */
  function queue<T>(work: () => Promise<T>): Promise<T> {
    const result = showing.then(work);
    showing = result.catch(() => {});
    return result;
  }

  return {
    // A double click finds the diff its first click is still opening.
    show: (request) => queue(() => run(request)),
    reorder: () => queue(reorderNow),
    async [Symbol.asyncDispose]() {
      for (const { id } of open.values()) await (await diffs.client()).close(id).catch(() => {});
      open.clear();
    },
  };
}
