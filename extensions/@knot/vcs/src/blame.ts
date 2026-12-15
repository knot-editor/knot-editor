// Blame: who last changed the line at the caret of each window's active
// editor, shown after the line once the caret rests. The backend blames the
// baseline's lines; the diff hunks the gutter uses map them to the buffer's, so
// no backend call follows an edit.
import { diff, settings, themes, windows, workbench } from "knot";
import type { Buffer, Disposable, DiffHunk, DocumentId, EditorAnnotation, EditorHandle, ViewNodeTarget, WindowInfo, WindowTarget } from "knot";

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

export const AGES = 5;
export const ageKey = (bucket: number) => `vcs.blame.age${bucket}`;
const UNCOMMITTED_KEY = "vcs.blame.uncommitted";

export async function defineColors() {
  // Translucent shades of one accent, the newest the strongest.
  const alphas = ["66", "50", "3c", "2a", "1a"];
  for (let bucket = 1; bucket <= AGES; bucket += 1) {
    const alpha = alphas[bucket - 1];
    await themes.defineColor({
      key: ageKey(bucket),
      description: bucket === 1 ? "Blame column background of the newest commits of a file." : `Blame column background of commits of age ${bucket} of ${AGES}, the oldest being ${AGES}.`,
      defaults: { dark: `#5b9df5${alpha}`, light: `#2f6fd6${alpha}` },
    });
  }
  await themes.defineColor({
    key: UNCOMMITTED_KEY,
    description: "Blame column background of lines not committed yet.",
    defaults: { dark: "#d6b25e30", light: "#8a6a0030" },
  });
}

/**
 * The age bucket of each commit, 1 (newest) to `AGES` (oldest), by where its
 * date falls between the newest and the oldest commit of the file.
 */
export function ageBuckets(commits: readonly Commit[]): Map<string, number> {
  const dates = commits.map((commit) => commit.date);
  const newest = Math.max(...dates);
  const span = newest - Math.min(...dates);
  return new Map(
    commits.map((commit) => [commit.id, span === 0 ? 1 : 1 + Math.min(AGES - 1, Math.floor(((newest - commit.date) / span) * AGES))]),
  );
}

/** The column's entries for a buffer of `count` lines, one per run of lines of one commit. */
export function columnEntries(blame: Blame, hunks: readonly DiffHunk[], count: number, now: number): EditorAnnotation[] {
  const buckets = ageBuckets(blame.commits);
  const entries: EditorAnnotation[] = [];
  let start = 0;
  let current: string | null | undefined;
  const flush = (end: number) => {
    if (current === undefined || end <= start) return;
    if (current === null) {
      entries.push({ lines: { start, end }, text: UNCOMMITTED, background: UNCOMMITTED_KEY });
      return;
    }
    const commit = blame.commits.find((candidate) => candidate.id === current);
    if (commit === undefined) return;
    entries.push({
      lines: { start, end },
      text: `${commit.id.slice(0, 8)} ${commit.author}, ${relativeDate(commit.date, now)}`,
      background: ageKey(buckets.get(commit.id) ?? 1),
      hover: describe(commit, now).hover,
    });
  };
  for (let line = 0; line < count; line += 1) {
    const commit = commitAt(blame, hunks, line);
    if (commit === current) continue;
    flush(line);
    start = line;
    current = commit;
  }
  flush(count);
  return entries;
}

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

export type Column = Disposable & {
  /** Shows the column in the editor, or hides it when it shows. */
  toggle(view: ViewNodeTarget, document: DocumentId): Promise<void>;
  /** The baseline of a document changed: its columns are filled again. */
  refresh(document: DocumentId): void;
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

type Shown = {
  document: DocumentId;
  buffer: Buffer;
  handle: EditorHandle;
  disposables: Disposable[];
  timer: ReturnType<typeof setTimeout> | null;
  running: boolean;
  pending: boolean;
};

/** Milliseconds an edit rests before the column is filled again. */
const COLUMN_DELAY = 100;

/** The blame column of the editors that toggled it, kept in step with edits and baseline changes. */
export function createColumn({ source }: BlameDeps): Column {
  const shown = new Map<ViewNodeTarget, Shown>();

  async function fill(column: Shown) {
    const known = source(column.document);
    const blame = known === undefined || known.baseline === null ? null : await known.blame();
    if (known === undefined || known.baseline === null || blame === null) return column.handle.setAnnotations([]);
    const { hunks } = await diff(known.baseline, column.buffer);
    await column.handle.setAnnotations(columnEntries(blame, hunks, await column.buffer.lineCount(), Date.now()));
  }

  async function run(column: Shown) {
    if (column.running) {
      column.pending = true;
      return;
    }
    column.running = true;
    try {
      do {
        column.pending = false;
        try {
          await fill(column);
        } catch (error) {
          // An edit raced the diff: its own notification fills again.
          if ((error as { code?: string }).code !== "RevisionConflict") throw error;
        }
      } while (column.pending);
    } catch (error) {
      if (!isGone(error)) throw error;
    } finally {
      column.running = false;
    }
  }

  function later(column: Shown, delay: number) {
    if (column.timer !== null) clearTimeout(column.timer);
    column.timer = setTimeout(() => {
      column.timer = null;
      void run(column).catch(() => {});
    }, delay);
  }

  async function hide(view: ViewNodeTarget) {
    const column = shown.get(view);
    if (column === undefined) return;
    shown.delete(view);
    if (column.timer !== null) clearTimeout(column.timer);
    for (const disposable of column.disposables) await disposable[Symbol.asyncDispose]().catch(() => {});
    await column.handle.setAnnotations([]).catch(() => {});
    await Promise.resolve(column.handle[Symbol.asyncDispose]()).catch(() => {});
  }

  return {
    async toggle(view, document) {
      if (shown.has(view)) return hide(view);
      const known = source(document);
      if (known === undefined) return;
      const handle = await workbench.editor(view);
      const column: Shown = { document, buffer: known.buffer, handle, disposables: [], timer: null, running: false, pending: false };
      shown.set(view, column);
      column.disposables.push(
        await known.buffer.onDidChange(() => later(column, COLUMN_DELAY)),
        handle.onDidClose(() => hide(view)),
      );
      await run(column);
    },
    refresh(document) {
      for (const column of shown.values()) if (column.document === document) later(column, 0);
    },
    async [Symbol.asyncDispose]() {
      for (const view of [...shown.keys()]) await hide(view);
    },
  };
}
