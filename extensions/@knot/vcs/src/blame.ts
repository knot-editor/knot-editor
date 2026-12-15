// Blame: who last changed the line at the caret of each window's active
// editor, shown after the line once the caret rests. The backend blames the
// baseline's lines; the diff hunks the gutter uses map them to the buffer's, so
// no backend call follows an edit.
import { diff, settings, windows, workbench } from "knot";
import type { Buffer, Disposable, DiffHunk, DocumentId, EditorHandle, ViewNodeTarget, WindowInfo, WindowTarget } from "knot";

export type Commit = {
  id: string;
  author: string;
  email: string;
  /** Milliseconds since the epoch. */
  date: number;
  summary: string;
  message: string;
};

/** The baseline's lines grouped by the commit that last changed them, as the backend answers. */
export type Blame = {
  runs: readonly { start: number; end: number; commit: string }[];
  commits: readonly Commit[];
};

declare module "knot" {
  interface Settings {
    /** Show who last changed the line at the cursor after it. */
    "vcs.blame.currentLine": boolean;
  }
}

export const CURRENT_LINE = "vcs.blame.currentLine";

/** Milliseconds the caret rests before the blame of its line shows. */
const DELAY = 250;

export const UNCOMMITTED = "Not committed yet";

export async function defineSettings() {
  await settings.define({
    key: CURRENT_LINE,
    type: "boolean",
    default: true,
    description: "Show who last changed the line at the cursor, and when, after the line.",
  });
}

/**
 * The commit of buffer line `line`, null when the line is not in the baseline
 * (inside a hunk), and undefined when the baseline has no blame for it, such
 * as the empty line after a final line break. `hunks` are the baseline's
 * against the buffer.
 */
export function commitAt(blame: Blame, hunks: readonly DiffHunk[], line: number): string | null | undefined {
  let old = line;
  for (const hunk of hunks) {
    if (line < hunk.new.start) break;
    if (line < hunk.new.end) return null;
    old += hunk.old.end - hunk.old.start - (hunk.new.end - hunk.new.start);
  }
  return blame.runs.find((run) => run.start <= old && old < run.end)?.commit;
}

/** How long before `now` a date is, such as "3 months ago". */
export function relativeDate(date: number, now: number): string {
  const seconds = Math.max(0, Math.floor((now - date) / 1000));
  const unit = (count: number, name: string) => `${count} ${name}${count === 1 ? "" : "s"} ago`;
  if (seconds < 60) return "just now";
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return unit(minutes, "minute");
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return unit(hours, "hour");
  const days = Math.floor(hours / 24);
  if (days < 30) return unit(days, "day");
  const months = Math.floor(days / 30);
  if (months < 12) return unit(months, "month");
  return unit(Math.floor(days / 365), "year");
}

/** The text after a line and the tooltip over it; no commit is an uncommitted line. */
export function describe(commit: Commit | null, now: number): { text: string; hover: string | null } {
  if (commit === null) return { text: UNCOMMITTED, hover: null };
  return {
    text: `${commit.author}, ${relativeDate(commit.date, now)} • ${commit.summary}`,
    hover: `${commit.id}\n${commit.author} <${commit.email}>\n${new Date(commit.date).toLocaleString()}\n\n${commit.message}`,
  };
}

/** What blame needs to know about a document. */
export type Source = {
  readonly buffer: Buffer;
  /** The baseline text the blame is of, null when the file has none. */
  readonly baseline: string | null;
  /** The blame of the baseline, null when it has none. */
  blame(): Promise<Blame | null>;
};

export type BlameDeps = {
  /** The followed document, undefined when it is not. */
  source(document: DocumentId): Source | undefined;
};

export type CurrentLine = Disposable & {
  /** The baseline of a document changed: its line is shown again. */
  refresh(document: DocumentId): void;
  /** Shows the caret line of a document's editor now, even with the setting off. */
  show(document: DocumentId): Promise<void>;
};

/** The editor one window's status view is, and what it shows. */
type Follow = {
  target: ViewNodeTarget | null;
  document: DocumentId | null;
  buffer: Buffer | null;
  handle: EditorHandle | null;
  disposables: Disposable[];
  timer: ReturnType<typeof setTimeout> | null;
  running: boolean;
  pending: boolean;
  /** Something is painted. */
  shown: boolean;
  /** The line is shown whatever the setting says, until the caret moves or an edit. */
  forced: boolean;
};

function isGone(error: unknown) {
  const code = (error as { code?: string }).code;
  return code === "InvalidTarget" || code === "BufferClosed" || code === "Cancelled";
}

/** Shows the blame of the caret line in each window's active editor. */
export async function createCurrentLine({ source }: BlameDeps): Promise<CurrentLine> {
  const follows = new Map<WindowTarget, Follow>();

  async function clear(follow: Follow) {
    const { handle, buffer } = follow;
    if (handle === null || buffer === null) return;
    follow.shown = false;
    try {
      const { revision } = await buffer.snapshot({ startByteOffset: 0, endByteOffset: 0 });
      await handle.setDecorations([], { ifRevision: revision });
    } catch (error) {
      if (!isGone(error) && (error as { code?: string }).code !== "RevisionConflict") throw error;
    }
  }

  async function paint(follow: Follow) {
    const { handle, buffer, document } = follow;
    if (handle === null || buffer === null || document === null) return;
    const none = async () => {
      if (follow.shown) await clear(follow);
    };
    const known = source(document);
    if (!(follow.forced || (await settings.get(CURRENT_LINE))) || known === undefined || known.baseline === null) return none();
    const blame = await known.blame();
    if (blame === null) return none();
    const { caret } = await handle.selection();
    const { hunks, newRevision } = await diff(known.baseline, buffer);
    const line = await buffer.lineAt(caret);
    const commit = commitAt(blame, hunks, line);
    if (commit === undefined) return none();
    const found = commit === null ? null : blame.commits.find((candidate) => candidate.id === commit);
    if (found === undefined) return none();
    const { text, hover } = describe(found, Date.now());
    await handle.setDecorations(
      [{ range: await buffer.lineRange(line), virtualText: { text, placement: "endOfLine", hover } }],
      { ifRevision: newRevision! },
    );
    follow.shown = true;
  }

  async function run(follow: Follow) {
    if (follow.running) {
      follow.pending = true;
      return;
    }
    follow.running = true;
    try {
      do {
        follow.pending = false;
        try {
          await paint(follow);
        } catch (error) {
          // An edit raced the diff: its own notification paints again.
          if ((error as { code?: string }).code !== "RevisionConflict") throw error;
        }
      } while (follow.pending);
    } catch (error) {
      if (!isGone(error)) throw error;
    } finally {
      follow.running = false;
    }
  }

  /** Clears what is shown at once, and paints the caret line once the caret has rested. */
  function changed(follow: Follow) {
    if (follow.timer !== null) clearTimeout(follow.timer);
    if (follow.shown) void clear(follow).catch(() => {});
    follow.timer = setTimeout(() => {
      follow.timer = null;
      void run(follow).catch(() => {});
    }, DELAY);
  }

  /** The caret moved or the text changed: a forced line is no longer wanted. */
  function moved(follow: Follow) {
    follow.forced = false;
    changed(follow);
  }

  async function release(follow: Follow) {
    if (follow.timer !== null) clearTimeout(follow.timer);
    follow.timer = null;
    for (const disposable of follow.disposables) await disposable[Symbol.asyncDispose]().catch(() => {});
    follow.disposables = [];
    if (follow.shown) await clear(follow).catch(() => {});
    const { handle } = follow;
    follow.handle = null;
    follow.buffer = null;
    follow.document = null;
    await Promise.resolve(handle?.[Symbol.asyncDispose]()).catch(() => {});
  }

  const follow = async (info: WindowInfo) => {
    const current: Follow = follows.get(info.target) ?? {
      target: null, document: null, buffer: null, handle: null, disposables: [], timer: null, running: false, pending: false, shown: false, forced: false,
    };
    follows.set(info.target, current);
    if (current.target === info.statusView) return;
    await release(current);
    current.target = null;
    if (info.statusView !== null) {
      const view = windows.findView(info, info.statusView)?.view;
      if (view?.buffer != null && view.document != null) {
        current.buffer = view.buffer;
        current.document = view.document;
        const handle = await workbench.editor(info.statusView);
        current.handle = handle;
        current.disposables.push(
          await handle.onDidChangeSelection(() => moved(current)),
          await view.buffer.onDidChange(() => moved(current)),
        );
        changed(current);
      }
    }
    current.target = info.statusView;
  };

  const observation = await workbench.observe(async (event) => {
    switch (event.type) {
      case "windowOpened":
      case "presentationsChanged":
        await follow(event.window);
        break;
      case "windowClosed": {
        const closed = follows.get(event.window);
        follows.delete(event.window);
        if (closed !== undefined) await release(closed);
        break;
      }
    }
  });
  for (const window of observation.snapshot.windows) await follow(window);

  const setting = await settings.observe(CURRENT_LINE, () => {
    for (const current of follows.values()) changed(current);
  });

  return {
    refresh(document) {
      for (const current of follows.values()) if (current.document === document) changed(current);
    },
    async show(document) {
      for (const current of follows.values()) {
        if (current.document !== document) continue;
        if (current.timer !== null) clearTimeout(current.timer);
        current.timer = null;
        current.forced = true;
        await run(current);
      }
    },
    async [Symbol.asyncDispose]() {
      await setting[Symbol.asyncDispose]();
      await observation[Symbol.asyncDispose]();
      for (const current of follows.values()) await release(current);
      follows.clear();
    },
  };
}
