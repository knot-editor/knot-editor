// The change gutter: every open document with a file is followed, its
// repository is found among the registered backends, and the lines that
// differ from that backend's baseline are marked in the gutter. Marks follow
// edits through a debounced diff against the cached baseline; the baseline
// is fetched again when the backend reports a change, the file moves, or the
// document is saved. File status is pulled for every known repository and
// painted on resources (status.ts), and each window shows the current ref
// (ref.ts).
import { buffers, commands, diff, documents, icons, keymaps, menus, platform, settings, windows, workbench } from "knot";
import type {
  Buffer,
  CommandContext,
  Disposable,
  DiffHunk,
  DocumentId,
  EditorContribution,
  EditorHandle,
  ExtensionBuffer,
  ViewNodeInfo,
  ViewNodeTarget,
} from "knot";
import { type Backend, vcs } from "./contract.js";
import { colorOf, contributionsOf, SHOW_HUNK, stagedFlags } from "./gutter.js";
import { baselineText, discardEdit, hunkAt, wordHighlights } from "./hunk.js";
import { targetLine, type Direction } from "./navigation.js";
import { TREE_ID } from "./rows.js";
import { BackendGone, createDiscovery, isGone, type Repository } from "./repositories.js";
import { createRefs } from "./ref.js";
import { layout, registerChanges, TOGGLE_LAYOUT } from "./changes.js";
import { configuredBase, createFileDiffs, type Base } from "./filediff.js";
import { createPanel } from "./commit.js";
import { createLog } from "./log.js";
import { createOutput } from "./output.js";
import { createStatuses, defineColors, keyOf } from "./status.js";
import { type BlameDeps, createColumn, createCurrentLine, defineColors as defineBlameColors, defineSettings as defineBlameSettings, type Blame } from "./blame.js";

/** Milliseconds after the last edit before the marks are diffed again. */
const DELAY = 150;

/** How many times a diff that an edit raced is repeated before the edit's own notification takes over. */
const ATTEMPTS = 5;

/** The zone ID of the hunk popup. */
const POPUP = "vcs.hunk";
/** The view scope of the baseline peek's editor. */
const PEEK_VIEW = "vcs.baselinePeek";

export const DISCARD_FILE = "vcs.discardFile";
export const STAGE_FILE = "vcs.stageFile";
export const UNSTAGE_FILE = "vcs.unstageFile";
export const SHOW_CHANGES = "vcs.showChanges";
export const DISCARD_HUNK = "vcs.discardHunk";
export const STAGE_HUNK = "vcs.stageHunk";
export const UNSTAGE_HUNK = "vcs.unstageHunk";
export const COPY_HUNK = "vcs.copyHunk";
export const CLOSE_HUNK = "vcs.closeHunk";

/** The view of an editor, which a popup opens on. */
type PopupView = NonNullable<CommandContext["target"]["focusedView"]>;

/** The hunk popup that is open on one of a document's editors. */
type Popup = {
  readonly editor: EditorHandle;
  /** The view of the editor, to open the popup again. */
  readonly view: PopupView;
  /** The read-only buffer showing the baseline's lines. */
  readonly baseline: ExtensionBuffer;
  readonly listener: Disposable;
  /** The document's buffer, whose editor holds the popup's word highlights. */
  readonly buffer: Follow["buffer"];
  /** The hunk it shows. */
  readonly hunk: DiffHunk;
  /** Whether that hunk is staged. */
  readonly staged: boolean;
};

/** The hunk toolbar in a diff's editor of a followed document: a zone with only the toolbar of the hunk at the caret. */
type DiffToolbar = {
  readonly follow: Follow;
  /** What the tab compares with; against the staged text its hunks are the staged text's against the buffer. */
  base: Base;
  readonly editor: EditorHandle;
  readonly listeners: Disposable[];
  /** What the zone shows, null when none is open. */
  shown: string | null;
};

/** What the gutter knows about one open document. */
type Follow = {
  readonly buffer: Buffer;
  readonly id: DocumentId;
  language: string;
  uri: string | null;
  repository: Repository | null;
  /** The baseline text, null when the file has none. */
  baseline: string | null;
  /** The text between the baseline and the file, null when there is none. */
  staged: string | null;
  /** The blame of the baseline, asked for when first needed and dropped when the baseline is fetched again. */
  blame: Promise<Blame | null> | undefined;
  /** The repository must be found again. */
  resolve: boolean;
  /** The baseline must be fetched again. */
  fetch: boolean;
  /** Marks may be showing. */
  painted: boolean;
  /** The hunk popup, if one is open. */
  popup: Popup | null;
  timer: ReturnType<typeof setTimeout> | null;
  running: boolean;
  /** A request arrived while a run was in flight, joined into one more run. */
  pending: boolean;
  /** The runs in flight, including the one a request joined. */
  loop: Promise<void>;
  closed: boolean;
  disposables: Disposable[];
};

function isBufferGone(error: unknown) {
  const code = (error as { code?: string }).code;
  return code === "BufferClosed" || code === "InvalidTarget" || code === "Cancelled" || code === "OwnershipDisposed";
}

function isConflict(error: unknown) {
  return (error as { code?: string }).code === "RevisionConflict";
}

function same(left: Repository | null, right: Repository | null) {
  return left?.backend === right?.backend && left?.root === right?.root;
}

export const SHOW_BLAME = "vcs.showBlame";
export const TOGGLE_BLAME = "vcs.toggleBlame";
export const NEXT_HUNK = "vcs.nextHunk";
export const PREVIOUS_HUNK = "vcs.previousHunk";

/** The commands that move between hunks: an editor's own, and those of `@knot/diff`, which also step to the next file. */
const EDITOR_NAVIGATION = { previous: PREVIOUS_HUNK, next: NEXT_HUNK };
const DIFF_NAVIGATION = { previous: "diff.previousHunk", next: "diff.nextHunk" };

/** Serves `vcs` to backends and marks changes; resolves with what stops both. */
export async function start(): Promise<Disposable> {
  const registered = new Map<string, Backend>();
  const follows = new Map<DocumentId, Follow>();
  const toolbars = new Map<ViewNodeTarget, DiffToolbar>();
  let syncing: Promise<unknown> = Promise.resolve();

  /** The registered backend `id`. */
  const backendOf = (id: string): Backend => {
    const backend = registered.get(id);
    if (backend === undefined) throw new BackendGone(id);
    return backend;
  };
  /** Withdraws a backend and what it reported. */
  const drop = (id: string) => {
    if (!registered.delete(id)) return;
    discovery.invalidate(id);
    statuses.forget(id);
    for (const key of [...running.keys()]) if (key.startsWith(`${id}\0`)) running.delete(key);
    // Its baselines are fetched again even when a backend with its ID takes over at once.
    for (const follow of follows.values()) invalidate(follow, { resolve: true, fetch: follow.repository?.backend === id });
    statuses.request();
    refs.refresh();
    log.refresh();
  };
  /** The label of the operation each repository's backend is running. */
  const running = new Map<string, string>();
  const discovery = createDiscovery(() => [...registered.values()]);
  const statuses = createStatuses({
    // The repositories of every root, and those of followed documents outside any root.
    async known() {
      const known = await discovery.covering(await roots());
      for (const { repository } of follows.values()) {
        if (repository === null || !registered.has(repository.backend)) continue;
        if (!known.some((other) => keyOf(other) === keyOf(repository))) known.push(repository);
      }
      return known;
    },
    fetch: async (repository) => backendOf(repository.backend).status(repository.root),
    loadingChanged: () => changes.refreshStates(),
    changed: async (repository) => {
      await Promise.all([changes.refresh(repository).catch(() => {}), panel.render().catch(() => {}), refs.refresh()]);
    },
  });
  await defineColors();
  await defineBlameSettings();
  await defineBlameColors();
  const blameSource: BlameDeps["source"] = (document) => {
      const follow = follows.get(document);
      if (follow === undefined || follow.closed) return undefined;
      return {
        buffer: follow.buffer,
        baseline: follow.baseline,
        blame() {
          const { repository, uri } = follow;
          if (repository === null || uri === null) return Promise.resolve(null);
          follow.blame ??= (async () => {
            try {
              return await backendOf(repository.backend).blame({ repository: repository.root, file: uri });
            } catch (error) {
              if (!isGone(error)) throw error;
              return null;
            }
          })();
          const mine = follow.blame;
          // A failed answer is asked for again next time.
          mine.catch(() => {
            if (follow.blame === mine) follow.blame = undefined;
          });
          return mine;
        },
      };
  };
  const currentLine = await createCurrentLine({ source: blameSource });
  const column = createColumn({ source: blameSource });
  const refs = await createRefs({
    async fileOf(window) {
      const view = window.statusView === null ? null : windows.findView(window, window.statusView)?.view;
      if (view?.document == null) return null;
      return (await documents.get(view.document))?.resourceUri ?? null;
    },
    find: (file, roots) => discovery.find(file, roots),
    covering: (roots) => discovery.covering(roots),
    ref: (repository) => statuses.snapshot(repository)?.ref ?? null,
    busy: (repository) => running.get(keyOf(repository)),
    refreshed: () => {
      void changes.refreshRefs().catch(() => {});
      void panel.refreshRefs().catch(() => {});
    },
  });

  await settings.set("editor.gutter", false, { view: PEEK_VIEW });
  const output = await createOutput();
  const fileDiffs = createFileDiffs({
    snapshot: (repository) => statuses.snapshot(repository),
    backend: backendOf,
    layout,
    changed: () => syncToolbars(),
  });
  const changes = await registerChanges({
    covering: (rootUris) => discovery.covering(rootUris),
    snapshot: (repository) => statuses.snapshot(repository),
    loading: (repository) => statuses.loading(repository),
    busy: (repository) => running.get(keyOf(repository)),
    refLabel: async (repository) => statuses.snapshot(repository)?.ref?.label ?? null,
    fileDiffs,
    selected: (window, repository) => panel.select(window, repository),
  });
  const panel = await createPanel({
    tree: changes.tree,
    covering: (rootUris) => discovery.covering(rootUris),
    backend: backendOf,
    changed: (repository) => statuses.request(keyOf(repository)),
    toggleLayout: TOGGLE_LAYOUT,
    refLabel: async (repository) => statuses.snapshot(repository)?.ref?.label ?? null,
  });
  await panel.render();
  const log = await createLog({
    covering: (rootUris) => discovery.covering(rootUris),
    find: (file, rootUris) => discovery.find(file, rootUris),
    backend: backendOf,
  });

  /** The URIs of every window's roots. */
  const roots = async () => [...new Set((await windows.list()).flatMap((window) => window.workspace.roots.map((root) => root.uri)))];

  async function replace(follow: Follow, items: readonly EditorContribution[], revision: number) {
    await follow.buffer.contributions.replace(items, { ifRevision: revision });
    follow.painted = items.length > 0;
  }

  /** Whether each of `hunks`, the baseline's against the buffer, is staged. */
  async function stagedOf(follow: Follow, hunks: readonly DiffHunk[]): Promise<boolean[]> {
    if (follow.staged === null || hunks.length === 0) return hunks.map(() => false);
    return stagedFlags(hunks, (await diff(follow.staged, follow.buffer)).hunks);
  }

  /** Marks the lines that differ from the baseline, or clears the marks. */
  /** A debug line about the gutter of `follow`, under its repository or, without one, its file. */
  function traceGutter(follow: Follow, message: string) {
    const source = follow.repository?.backend ?? "gutter";
    const where = follow.repository?.root ?? follow.uri ?? "";
    void output.trace(source, where, `gutter ${message}`).catch(() => {});
  }

  async function paint(follow: Follow) {
    if (follow.baseline === null && !follow.painted) return;
    for (let attempt = 0; attempt < ATTEMPTS; attempt += 1) {
      try {
        if (follow.baseline === null) {
          const { revision } = await follow.buffer.snapshot({ startByteOffset: 0, endByteOffset: 0 });
          await replace(follow, [], revision);
        } else {
          const { hunks, newRevision } = await diff(follow.baseline, follow.buffer);
          const items = await contributionsOf(follow.buffer, hunks, await stagedOf(follow, hunks));
          if (items.length > 0 || follow.painted) await replace(follow, items, newRevision!);
          traceGutter(follow, `painted ${items.length} marks at revision ${newRevision}`);
        }
        return;
      } catch (error) {
        // An edit raced the diff: its own notification diffs again.
        if (!isConflict(error)) throw error;
        traceGutter(follow, "paint conflicted");
      }
    }
  }

  async function update(follow: Follow) {
    if (follow.resolve) {
      follow.resolve = false;
      const next = follow.uri === null ? null : await discovery.find(follow.uri, await roots());
      traceGutter(follow, `resolved ${next === null ? "no repository" : next.root}`);
      if (!same(next, follow.repository)) {
        follow.repository = next;
        follow.fetch = true;
        statuses.request();
      }
    }
    let reopen: { view: PopupView; hunk: DiffHunk } | null = null;
    if (follow.fetch) {
      follow.fetch = false;
      // The hunk it shows may have moved; the popup is shown again below if it has not, and closes otherwise.
      reopen = follow.popup === null ? null : { view: follow.popup.view, hunk: follow.popup.hunk };
      const { repository, uri } = follow;
      // The old texts stay readable by Stage and Unstage File until the answer replaces both.
      let baseline: string | null = null;
      let staged: string | null = null;
      if (repository !== null && uri !== null) {
        try {
          const answer = await backendOf(repository.backend).baseline({
            repository: repository.root,
            file: uri,
          });
          baseline = answer?.text ?? null;
          staged = answer?.staged ?? null;
        } catch (error) {
          // A backend that stopped is dropped, which looks the file up again.
          if (!isGone(error)) {
            // Any other failure is asked again after the delay.
            follow.fetch = true;
            schedule(follow);
            throw error;
          }
        }
      }
      follow.baseline = baseline;
      follow.staged = staged;
      traceGutter(follow, baseline === null ? "has no baseline" : "fetched its baseline");
      follow.blame = undefined;
      currentLine.refresh(follow.id);
      column.refresh(follow.id);
    }
    await paint(follow);
    if (reopen !== null && follow.popup !== null) {
      const shown = JSON.stringify(reopen.hunk);
      const hunk =
        follow.baseline === null
          ? undefined
          : (await diff(follow.baseline, follow.buffer)).hunks.find((candidate) => JSON.stringify(candidate) === shown);
      if (hunk === undefined) await closePopup(follow);
      else await openPopup(follow, reopen.view, hunk).catch(() => closePopup(follow));
    }
    syncToolbars();
  }

  /** Drops the popup's state once it is closed, whoever closed it. */
  async function forgetPopup(follow: Follow) {
    const { popup } = follow;
    if (popup === null) return;
    follow.popup = null;
    await disposePopup(popup);
  }

  /** Releases what a popup holds. */
  async function disposePopup(popup: Popup, keepEditor = false) {
    await popup.listener[Symbol.asyncDispose]().catch(() => {});
    await Promise.resolve(popup.baseline[Symbol.asyncDispose]()).catch(() => {});
    if (!keepEditor) {
      await popup.buffer
        .snapshot({ startByteOffset: 0, endByteOffset: 0 })
        .then(({ revision }) => popup.editor.setDecorations([], { ifRevision: revision }))
        .catch(() => {});
      await popup.editor[Symbol.asyncDispose]().catch(() => {});
    }
  }

  /** Closes the popup, if open. */
  async function closePopup(follow: Follow) {
    try {
      await follow.popup?.editor.closeZone(POPUP);
    } catch {
      // The editor is gone, and the zone with it.
    }
    await forgetPopup(follow);
  }

  function run(follow: Follow): Promise<void> {
    if (follow.running) {
      follow.pending = true;
      return follow.loop;
    }
    follow.running = true;
    follow.loop = (async () => {
      try {
        do {
          follow.pending = false;
          if (follow.closed) break;
          await update(follow);
        } while (follow.pending);
      } catch (error) {
        if (!isBufferGone(error)) throw error;
      } finally {
        follow.running = false;
      }
    })();
    return follow.loop;
  }

  /** Runs in the background: a failure is a mark not painted, never a failed callback. */
  const kick = (follow: Follow) =>
    run(follow).catch((error) => {
      const { repository } = follow;
      if (repository !== null) void output.trace(repository.backend, repository.root, `gutter failed: ${String(error)}`).catch(() => {});
    });

  function invalidate(follow: Follow, what: { resolve?: boolean; fetch?: boolean }) {
    if (what.resolve) follow.resolve = true;
    if (what.fetch) follow.fetch = true;
    return kick(follow);
  }

  function schedule(follow: Follow) {
    if (follow.timer !== null) clearTimeout(follow.timer);
    follow.timer = setTimeout(() => {
      follow.timer = null;
      traceGutter(follow, `delay elapsed, running: ${follow.running}`);
      kick(follow);
    }, DELAY);
  }

  async function release(follow: Follow) {
    follow.closed = true;
    await closePopup(follow);
    syncToolbars();
    if (follow.timer !== null) clearTimeout(follow.timer);
    follow.timer = null;
    for (const disposable of follow.disposables) await disposable[Symbol.asyncDispose]().catch(() => {});
    follow.disposables = [];
    try {
      await follow.buffer.contributions[Symbol.asyncDispose]();
    } catch (error) {
      if (!isBufferGone(error)) throw error;
    }
  }

  const resolveAll = () => {
    statuses.request();
    refs.refresh();
    log.refresh();
    for (const follow of follows.values()) invalidate(follow, { resolve: true });
  };

  const served = await vcs.serve({
    register(backend) {
      drop(backend.id);
      // What a call to an earlier registration answered after its withdrawal.
      discovery.invalidate(backend.id);
      statuses.forget(backend.id);
      registered.set(backend.id, backend);
      resolveAll();
      return {
        async [Symbol.asyncDispose]() {
          // Another registration may have taken the ID over.
          if (registered.get(backend.id) === backend) drop(backend.id);
        },
      };
    },
    async trace({ backend, repository, message }) {
      await output.trace(backend, repository, message);
    },
    async changed({ backend, repository }) {
      void output.trace(backend, repository, "changed received");
      // The followed documents update on their own: a hunk action's popup is open while it waits on this call.
      for (const follow of follows.values()) {
        if (follow.repository?.backend === backend && follow.repository.root === repository) void invalidate(follow, { fetch: true });
      }
      log.changed({ backend, root: repository });
      await statuses.request(keyOf({ backend, root: repository }));
      await output.trace(backend, repository, "status landed");
    },
    repositoriesChanged({ backend }) {
      discovery.invalidate(backend);
      resolveAll();
    },
    statusChanged({ backend, repository }) {
      void output.trace(backend, repository, "statusChanged received");
      statuses.request(keyOf({ backend, root: repository }));
    },
    async log(entry) {
      if (registered.has(entry.backend)) await output.append(entry);
    },
    async busy({ backend, repository, label }) {
      if (!registered.has(backend)) return;
      const key = keyOf({ backend, root: repository });
      if (label === null) running.delete(key);
      else running.set(key, label);
      void refs.refresh();
      void changes.refreshStates().catch(() => {});
    },
    backends: () => [...registered.keys()],
  });

  const tracker = await documents.track(async (document, tracked) => {
    const follow: Follow = {
      buffer: document.buffer,
      id: document.id,
      language: document.language,
      uri: document.resourceUri,
      repository: null,
      baseline: null,
      staged: null,
      blame: undefined,
      resolve: true,
      fetch: false,
      painted: false,
      popup: null,
      timer: null,
      running: false,
      pending: false,
      loop: Promise.resolve(),
      closed: false,
      disposables: [],
    };
    follows.set(document.id, follow);
    try {
      follow.disposables.push(
        await document.buffer.onDidChange(async () => {
          traceGutter(follow, `edited, running: ${follow.running}`);
          schedule(follow);
          // The hunk it shows may have changed, and a zone does not close on an edit by itself.
          await closePopup(follow);
        }),
      );
    } catch (error) {
      if (!isBufferGone(error)) throw error;
    }
    tracked.onDidChange((now, before) => {
      follow.language = now.language;
      if (now.resourceUri !== before.resourceUri) {
        follow.uri = now.resourceUri;
        invalidate(follow, { resolve: true, fetch: true });
      } else if (before.dirty && !now.dirty) {
        invalidate(follow, { fetch: true });
      }
    });
    tracked.onDidClose(async () => {
      follows.delete(document.id);
      statuses.request();
      await release(follow);
    });
    kick(follow);
  });

  /** The backend's toolbar buttons for a hunk in the given state, run on `line`. */
  async function hunkActionsOf(follow: Follow, staged: boolean, line: number) {
    const { repository, uri } = follow;
    if (repository === null || uri === null) return [];
    try {
      const actions = await backendOf(repository.backend).hunkActions(repository.root);
      const arguments_ = { repository: repository.root, file: uri, line };
      return actions
        .filter(({ on }) => on.includes(staged ? "staged" : "unstaged"))
        .map(({ label, icon, command }) => ({ label, icon, command, arguments: arguments_ }));
    } catch (error) {
      if (!isGone(error)) throw error;
      return [];
    }
  }

  /** The text a diff on `base` compares the buffer with, null when there is none. */
  function textOf(follow: Follow, base: Base) {
    return base === "index" ? (follow.staged ?? follow.baseline) : follow.baseline;
  }

  /** The toolbar of a hunk: its state, navigation, the backend's actions, discard, and optionally copy and compare. */
  async function toolbarOf(
    follow: Follow,
    hunk: DiffHunk,
    staged: boolean,
    { copy, compare, badge = true, navigation }: { copy: boolean; compare: boolean; badge?: boolean; navigation: Record<Direction, string> },
  ) {
    const line = Math.min(hunk.new.start, (await follow.buffer.lineCount()) - 1);
    const at = (await follow.buffer.lineRange(line)).startByteOffset;
    const here = { range: { startByteOffset: at, endByteOffset: at } };
    const backendActions = await hunkActionsOf(follow, staged, line);
    return [
      // A backend with staging says which state the hunk is in.
      ...(!badge || backendActions.length === 0
        ? []
        : [{ badge: staged ? { text: "Staged", color: "success" } : { text: "Unstaged", color: "text.muted" } }]),
      { label: "Previous Hunk", icon: "vcs.previousHunk", command: navigation.previous },
      { label: "Next Hunk", icon: "vcs.nextHunk", command: navigation.next },
      ...backendActions,
      { label: "Discard Hunk", icon: "vcs.discardHunk", command: DISCARD_HUNK, arguments: here },
      ...(compare ? [{ label: "Show Diff", icon: "vcs.compare", command: SHOW_CHANGES, arguments: here }] : []),
      // An insertion has no baseline lines to copy.
      ...(copy ? [{ label: "Copy Hunk", icon: "vcs.copyHunk", command: COPY_HUNK, arguments: here }] : []),
    ];
  }

  /** Opens the popup for `hunk` under it, showing the baseline's lines it replaced. */
  async function openPopup(follow: Follow, view: PopupView, hunk: DiffHunk) {
    if (follow.baseline === null) commands.unavailable();
    const text = baselineText(follow.baseline, hunk);
    const [staged = false] = await stagedOf(follow, [hunk]);
    // The last line break would show as an empty line.
    // The words a replacement changed, read at the revision the decorations apply to.
    const words = await (async () => {
      const none = async () => ({ removed: [], added: [], revision: (await follow.buffer.snapshot({ startByteOffset: 0, endByteOffset: 0 })).revision });
      if (hunk.old.start === hunk.old.end || hunk.new.start === hunk.new.end) return none();
      const { hunks, newRevision } = await diff(follow.baseline!, follow.buffer, { inline: true });
      const found = hunks.find((candidate) => JSON.stringify([candidate.old, candidate.new]) === JSON.stringify([hunk.old, hunk.new]));
      return found === undefined ? none() : { ...wordHighlights(follow.baseline!, found, staged), revision: newRevision! };
    })();
    const baseline = await buffers.create({ text: text.replace(/\n$/, ""), language: follow.language, readOnly: true });
    try {
      if (text !== "") {
        const { revision } = await baseline.snapshot({ startByteOffset: 0, endByteOffset: 0 });
        const end = (await baseline.lineRange((await baseline.lineCount()) - 1)).endByteOffset;
        await baseline.contributions.replace(
          [
            { range: { startByteOffset: 0, endByteOffset: end }, decoration: { color: "diff.removed.background", style: "line" } },
            ...words.removed.map(({ range, color }) => ({ range, decoration: { color, style: "background" as const } })),
          ],
          { ifRevision: revision },
        );
      }
      // A zone with the same kind of content is replaced in place, so a popup that flips does not flicker;
      // one that gains or loses its baseline lines is closed and opened.
      if (follow.popup !== null && (follow.popup.hunk.old.start === follow.popup.hunk.old.end) !== (text === "")) {
        await closePopup(follow);
      }
      const previous = follow.popup;
      const editor = previous?.view === view ? previous.editor : await workbench.editor(view);
      const current = follow.buffer;
      const count = await current.lineCount();
      const popup: Popup = {
        editor,
        view,
        baseline,
        buffer: current,
        hunk,
        staged,
        listener: await editor.onDidCloseZone(({ zone }) => {
          if (zone === POPUP && follow.popup === popup) return forgetPopup(follow);
        }),
      };
      follow.popup = popup;
      // Above the hunk's first current line, which a removal leaves as the line that followed it, or below the last.
      await editor.openZone(POPUP, {
        view: PEEK_VIEW,
        line: Math.min(hunk.new.start, count),
        // An insertion has its own bar beside the lines.
        ...(text === "" ? {} : { gutter: colorOf(hunk, staged) }),
        toolbar: await toolbarOf(follow, hunk, staged, { copy: text !== "", compare: true, navigation: EDITOR_NAVIGATION }),
        layout: {
          type: "column",
          children: text === "" ? [] : [{ type: "editor", buffer: baseline, key: "baseline" }],
        },
      });
      if (previous !== null) await disposePopup(previous, previous.editor === editor);
      // A raced edit closes the popup anyway, so a stale revision just leaves the words unpainted.
      await editor
        .setDecorations(
          words.added.map(({ range, color }) => ({ range, decoration: { color, style: "background" as const } })),
          { ifRevision: words.revision },
        )
        .catch(() => {});
    } catch (error) {
      if (follow.popup?.baseline !== baseline) await Promise.resolve(baseline[Symbol.asyncDispose]()).catch(() => {});
      throw error;
    }
  }

  /** The editor view of `document` in the tab, not looking inside editors. */
  function editorOf(node: ViewNodeInfo, document: DocumentId): ViewNodeInfo | null {
    if (node.kind === "editor") return node.document === document ? node : null;
    for (const child of node.children) {
      const found = editorOf(child, document);
      if (found !== null) return found;
    }
    return null;
  }

  /** Shows the toolbar zone of the hunk at the caret, moves it, or closes it where none is. */
  async function showToolbar(toolbar: DiffToolbar) {
    const { follow, editor, base } = toolbar;
    const compared = textOf(follow, base);
    const hunk = await (async () => {
      if (compared === null) return null;
      const { hunks } = await diff(compared, follow.buffer);
      const line = await follow.buffer.lineAt((await editor.selection()).caret);
      return hunkAt(hunks, line, (await follow.buffer.lineCount()) - 1);
    })();
    if (hunk === null) {
      if (toolbar.shown !== null) await editor.closeZone(POPUP);
      toolbar.shown = null;
      return;
    }
    // Against the staged text nothing is staged: the hunk is the buffer's change from it.
    const [staged = false] = base === "index" ? [false] : await stagedOf(follow, [hunk]);
    const items = await toolbarOf(follow, hunk, staged, { copy: false, compare: false, badge: base === "head", navigation: DIFF_NAVIGATION });
    const shown = JSON.stringify([hunk, items]);
    if (toolbar.shown === shown) return;
    await editor.openZone(POPUP, { line: Math.min(hunk.new.start, await follow.buffer.lineCount()), toolbar: items, layout: { type: "column", children: [] } });
    toolbar.shown = shown;
  }

  async function dropToolbar(view: ViewNodeTarget) {
    const toolbar = toolbars.get(view);
    if (toolbar === undefined) return;
    toolbars.delete(view);
    for (const listener of toolbar.listeners) await listener[Symbol.asyncDispose]().catch(() => {});
    await toolbar.editor.closeZone(POPUP).catch(() => {});
    await toolbar.editor[Symbol.asyncDispose]().catch(() => {});
  }

  /** Brings the diff toolbars up to the open diffs and the followed documents' hunks. */
  async function syncNow() {
    const wanted = new Map<ViewNodeTarget, { follow: Follow; base: Base }>();
    const shownWindows = await windows.list();
    for (const { document, tab, base } of fileDiffs.views()) {
      const follow = follows.get(document);
      if (follow === undefined || follow.closed) continue;
      for (const window of shownWindows) {
        const found = windows.findView(window, tab);
        const view = found === null ? null : editorOf(found.view, document);
        if (view !== null) wanted.set(view.target, { follow, base });
      }
    }
    for (const view of [...toolbars.keys()]) {
      if (!wanted.has(view)) await dropToolbar(view);
    }
    for (const [view, { follow, base }] of wanted) {
      try {
        let toolbar = toolbars.get(view);
        if (toolbar === undefined) {
          const editor = await workbench.editor(view);
          const created: DiffToolbar = { follow, base, editor, listeners: [], shown: null };
          toolbars.set(view, created);
          toolbar = created;
          created.listeners.push(
            await editor.onDidChangeSelection(() => syncToolbars()),
            await editor.onDidCloseZone(({ zone }) => {
              if (zone === POPUP) created.shown = null;
            }),
          );
        }
        toolbar.base = base;
        await showToolbar(toolbar);
      } catch (error) {
        if (!isBufferGone(error)) throw error;
        await dropToolbar(view);
      }
    }
  }

  /** Runs one synchronization at a time; requests that arrive meanwhile run after it. */
  function syncToolbars() {
    syncing = syncing.then(syncNow).catch(() => {});
  }

  /** The focused view of the command's target, which a popup needs. */
  function viewOf({ target }: CommandContext): PopupView {
    return target.focusedView ?? commands.unavailable();
  }

  /** The follow, buffer, and hunk of the clicked mark, or of the caret. */
  async function hunkOf(context: CommandContext) {
    const { editor, buffer, arguments: given } = context;
    if (editor === null || buffer === null) commands.unavailable();
    const follow = [...follows.values()].find((candidate) => candidate.buffer === buffer);
    if (follow === undefined) commands.unavailable();
    // A diff tab against the staged text takes its hunks from the staged text.
    const view = context.target.focusedView;
    const base = (view === null ? undefined : toolbars.get(view))?.base ?? "head";
    const baseline = textOf(follow, base);
    if (baseline === null) commands.unavailable();
    const range = (given as { range?: { startByteOffset?: number } } | null)?.range;
    const offset = typeof range?.startByteOffset === "number" ? range.startByteOffset : (await editor.selection()).caret;
    const { hunks, newRevision } = await diff(baseline, buffer);
    const hunk = hunkAt(hunks, await buffer.lineAt(offset), (await buffer.lineCount()) - 1);
    if (hunk === null) commands.unavailable();
    return { follow, buffer, hunk, baseline, revision: newRevision! };
  }

  /** Opens the popup of the clicked mark's hunk, or of the hunk at the caret; closes it if that hunk's is open. */
  const showHunk = async (context: CommandContext) => {
    const { follow, hunk, buffer } = await hunkOf(context);
    // A diff shows the baseline lines itself: its toolbar zone follows the caret.
    if (toolbars.has(viewOf(context))) {
      const { startByteOffset } = await buffer.lineRange(Math.min(hunk.new.start, (await buffer.lineCount()) - 1));
      await context.editor!.setSelection({ anchor: startByteOffset, caret: startByteOffset });
      return;
    }
    if (follow.popup !== null && JSON.stringify(follow.popup.hunk) === JSON.stringify(hunk)) {
      await closePopup(follow);
      return;
    }
    await openPopup(follow, viewOf(context), hunk);
  };

  /** Closes the hunk popup of the focused editor's document. */
  const closeHunk = async ({ buffer }: CommandContext) => {
    const follow = [...follows.values()].find((candidate) => candidate.buffer === buffer);
    if (follow === undefined || follow.popup === null) commands.unavailable();
    await closePopup(follow);
  };

  /** Replaces the hunk's current lines with its baseline lines. */
  const discardHunk = async (context: CommandContext) => {
    const { buffer, hunk, baseline, revision } = await hunkOf(context);
    await buffer.applyEdits([await discardEdit(baseline, hunk, buffer)], { ifRevision: revision });
  };

  /**
   * Runs the backend's stage or unstage action on the hunk at the caret, then
   * moves the caret to the next hunk.
   */
  const stageHunk = (staging: boolean) => async (context: CommandContext) => {
    const { follow, buffer, hunk } = await hunkOf(context);
    const [staged = false] = await stagedOf(follow, [hunk]);
    if (staged === staging) commands.unavailable();
    const line = Math.min(hunk.new.start, (await buffer.lineCount()) - 1);
    const action = (await hunkActionsOf(follow, staged, line))[0];
    if (action === undefined) commands.unavailable();
    await commands.invoke(action.command, action.arguments);
    await go("next")(context).catch(() => {});
  };

  /** Copies the baseline's lines that the hunk replaced. */
  const copyHunk = async (context: CommandContext) => {
    const { hunk, baseline } = await hunkOf(context);
    const text = baselineText(baseline, hunk);
    if (text === "") commands.unavailable();
    await workbench.writeClipboardText(text);
  };

  /** Moves the caret of the focused editor to the next or previous hunk, and the open popup with it. */
  const go = (direction: Direction) => async (context: CommandContext) => {
    const { editor, buffer } = context;
    if (editor === null || buffer === null) commands.unavailable();
    const follow = [...follows.values()].find((candidate) => candidate.buffer === buffer);
    if (follow === undefined || follow.baseline === null) commands.unavailable();
    const { hunks } = await diff(follow.baseline, buffer);
    const { caret } = await editor.selection();
    const line = targetLine(hunks, await buffer.lineAt(caret), direction);
    if (line === null) commands.unavailable();
    const { startByteOffset } = await buffer.lineRange(Math.min(line, (await buffer.lineCount()) - 1));
    await editor.setSelection({ anchor: startByteOffset, caret: startByteOffset }, { reveal: "center", jump: true });
    if (follow.popup === null || toolbars.has(viewOf(context))) return;
    const hunk = hunkAt(hunks, line, (await buffer.lineCount()) - 1);
    if (hunk !== null) await openPopup(follow, viewOf(context), hunk);
  };

  /** Shows the blame of the caret line even when `vcs.blame.currentLine` is off. */
  const showBlame = async ({ buffer }: CommandContext) => {
    const follow = [...follows.values()].find((candidate) => candidate.buffer === buffer);
    if (follow === undefined || follow.baseline === null) commands.unavailable();
    await currentLine.show(follow.id);
  };

  /** Shows the blame of every line in a column of the editor, or hides it. */
  const toggleBlame = async ({ buffer, target }: CommandContext) => {
    const follow = [...follows.values()].find((candidate) => candidate.buffer === buffer);
    if (follow === undefined || target.focusedView === null) commands.unavailable();
    await column.toggle(target.focusedView, follow.id);
  };

  /** Opens the diff of the focused file's baseline against it, at the clicked mark or the caret. */
  const showChanges = async (context: CommandContext) => {
    const { editor, buffer, arguments: given } = context;
    if (editor === null || buffer === null) commands.unavailable();
    const follow = [...follows.values()].find((candidate) => candidate.buffer === buffer);
    if (follow === undefined || follow.baseline === null) commands.unavailable();
    const arguments_ = given as { range?: { startByteOffset?: number }; base?: unknown } | null;
    const range = arguments_?.range;
    const offset = typeof range?.startByteOffset === "number" ? range.startByteOffset : (await editor.selection()).caret;
    const line = await buffer.lineAt(offset);
    const base: Base = arguments_?.base === "head" || arguments_?.base === "index" ? arguments_.base : await configuredBase();
    const { hunks } = await diff(textOf(follow, base)!, buffer);
    if (hunks.length === 0) {
      await workbench.showMessage(base === "index" ? "No changes from the staged text." : "No changes from the last commit.");
      return;
    }
    const { repository, uri } = follow;
    if (repository === null || uri === null) commands.unavailable();
    await fileDiffs.show({
      repository,
      file: uri,
      preview: true,
      target: context.target.windowTarget,
      line,
      ...(arguments_?.base === "head" || arguments_?.base === "index" ? { base: arguments_.base } : {}),
    });
  };

  /** Restores the focused file to its baseline after a confirmation, and reloads its document. */
  const discardFile = async ({ buffer }: CommandContext) => {
    const follow = [...follows.values()].find((candidate) => candidate.buffer === buffer);
    if (follow === undefined || follow.uri === null || follow.repository === null) commands.unavailable();
    const { backend, root } = follow.repository;
    const name = decodeURIComponent(follow.uri.slice(follow.uri.lastIndexOf("/") + 1));
    const document = await documents.get(follow.id);
    const answer = await workbench.showConfirmation({
      title: `Discard ${name}?`,
      message:
        document?.dirty === true
          ? "Its changes, including unsaved edits, are discarded and cannot be recovered."
          : "Its changes are discarded and cannot be recovered.",
      confirmLabel: "Discard",
    });
    if (answer.kind !== "confirmed") return;
    try {
      await backendOf(backend).discard({ repository: root, path: follow.uri });
    } catch (error) {
      if (!isGone(error)) throw error;
      return;
    }
    await documents.reload(follow.id);
  };

  /** Writes the focused buffer's text as its file's staged text, or resets the staged text to the baseline. */
  const stageCommand = (staging: boolean) => async ({ buffer }: CommandContext) => {
    const follow = [...follows.values()].find((candidate) => candidate.buffer === buffer);
    if (buffer === null || follow === undefined || follow.uri === null || follow.repository === null) commands.unavailable();
    const { backend, root } = follow.repository;
    // The backend compares with the index itself: the staged text read here may predate a write it just made.
    let wrote: boolean;
    try {
      const client = backendOf(backend);
      wrote = staging
        ? await client.stage({ repository: root, path: follow.uri, text: (await buffer.snapshot()).text })
        : await client.unstage({ repository: root, path: follow.uri });
    } catch (error) {
      if (!isGone(error)) throw error;
      throw new Error(`The version control backend ${backend} is gone; the file was not ${staging ? "staged" : "unstaged"}.`);
    }
    if (!wrote) await workbench.showMessage(staging ? "Nothing to stage." : "Nothing to unstage.");
  };

  await icons.define("vcs.previousHunk", { lucide: "arrow-up" });
  await icons.define("vcs.nextHunk", { lucide: "arrow-down" });
  await icons.define("vcs.discardHunk", { lucide: "undo-2" });
  await icons.define("vcs.copyHunk", { lucide: "copy" });
  await icons.define("vcs.compare", { lucide: "git-compare" });
  await icons.define("vcs.compareStaged", { lucide: "layers" });
  await icons.define("vcs.openFile", { lucide: "square-pen" });
  const navigation = [
    await commands.register(SHOW_HUNK, showHunk, {
      title: "Show Hunk",
      description: "Show the version control baseline's lines for the hunk at the cursor.",
    }),
    await commands.register(DISCARD_HUNK, discardHunk, {
      title: "Discard Hunk",
      keywords: ["revert"],
      description: "Replace the hunk at the cursor with its version control baseline.",
    }),
    await commands.register(STAGE_HUNK, stageHunk(true), {
      title: "Stage Hunk",
      when: ["!git.busy"],
      description: "Stage the hunk at the cursor and move to the next one.",
    }),
    await commands.register(UNSTAGE_HUNK, stageHunk(false), {
      title: "Unstage Hunk",
      when: ["!git.busy"],
      description: "Unstage the hunk at the cursor and move to the next one.",
    }),
    await commands.register(CLOSE_HUNK, closeHunk, {
      title: "Close Hunk",
      description: "Close the hunk popup.",
    }),
    await commands.register(COPY_HUNK, copyHunk, {
      title: "Copy Hunk",
      description: "Copy the version control baseline's lines for the hunk at the cursor.",
    }),
    await commands.register(SHOW_CHANGES, showChanges, {
      title: "Show Diff",
      keywords: ["compare"],
      description: "Open the file's differences from its version control baseline, or from its staged text.",
    }),
    await commands.register(DISCARD_FILE, discardFile, {
      title: "Discard File",
      when: ["!git.busy"],
      keywords: ["revert"],
      description: "Restore the file to its version control baseline, discarding its changes.",
    }),
    await commands.register(STAGE_FILE, stageCommand(true), {
      title: "Stage File",
      when: ["!git.busy"],
      description: "Stage the file as the editor shows it.",
    }),
    await commands.register(UNSTAGE_FILE, stageCommand(false), {
      title: "Unstage File",
      when: ["!git.busy"],
      description: "Reset the file's staged changes to its version control baseline.",
    }),
    await commands.registerForView(TREE_ID, STAGE_FILE, changes.stageSelected("stage")),
    await commands.registerForView(TREE_ID, UNSTAGE_FILE, changes.stageSelected("unstage")),
    await commands.register(SHOW_BLAME, showBlame, {
      title: "Show Inline Blame",
      keywords: ["annotate", "author"],
      description: "Show who last changed the line at the cursor, after the line, until the cursor moves.",
    }),
    await commands.register(TOGGLE_BLAME, toggleBlame, {
      title: "Toggle Blame",
      keywords: ["annotate", "author", "gutter"],
      description: "Show who last changed each line in a column beside the line numbers, or hide it.",
    }),
    await menus.add("content", { command: TOGGLE_BLAME, view: "editor", group: "5_vcs", order: 0 }),
    await commands.register(NEXT_HUNK, go("next"), {
      title: "Go to Next Hunk",
      description: "Move the cursor to the next hunk from the version control baseline.",
    }),
    await commands.register(PREVIOUS_HUNK, go("previous"), {
      title: "Go to Previous Hunk",
      description: "Move the cursor to the previous hunk from the version control baseline.",
    }),
  ];
  // Escape from the text closes the popup, which a zone does not do on its own.
  keymaps.bind("escape", CLOSE_HUNK, { view: "editor", context: `zone:${POPUP}` });
  keymaps.bind("alt-f5", NEXT_HUNK, { view: "editor" });
  keymaps.bind("alt-shift-f5", PREVIOUS_HUNK, { view: "editor" });
  const mod = platform === "macos" ? "cmd" : "ctrl";
  const editor = { view: "editor" } as const;
  keymaps.bind(`${mod}-alt-a`, STAGE_FILE, editor);
  keymaps.bind(`${mod}-alt-shift-a`, UNSTAGE_FILE, editor);
  keymaps.bind(`${mod}-alt-a`, STAGE_FILE, { view: TREE_ID });
  keymaps.bind(`${mod}-alt-shift-a`, UNSTAGE_FILE, { view: TREE_ID });
  keymaps.bind(`${mod}-alt-z`, DISCARD_HUNK, editor);
  keymaps.bind(platform === "macos" ? "cmd-y" : "ctrl-alt-y", STAGE_HUNK, editor);
  keymaps.bind(platform === "macos" ? "cmd-shift-y" : "ctrl-alt-shift-y", UNSTAGE_HUNK, editor);

  const observation = await workbench.observe((event) => {
    if (event.type === "workspaceChanged" || event.type === "windowOpened") {
      resolveAll();
      void panel.render().catch(() => {});
    }
    else if (event.type === "activeTargetChanged") refs.refresh();
    if (event.type === "presentationsChanged" || event.type === "windowClosed") syncToolbars();
    if (event.type === "windowClosed") log.closed(event.window);
  });

  return {
    async [Symbol.asyncDispose]() {
      await observation[Symbol.asyncDispose]();
      await currentLine[Symbol.asyncDispose]();
      await column[Symbol.asyncDispose]();
      await syncing;
      for (const view of [...toolbars.keys()]) await dropToolbar(view);
      for (const command of navigation) await command[Symbol.asyncDispose]();
      await tracker[Symbol.asyncDispose]();
      await statuses[Symbol.asyncDispose]();
      await panel[Symbol.asyncDispose]();
      await log[Symbol.asyncDispose]();
      await changes[Symbol.asyncDispose]();
      await fileDiffs[Symbol.asyncDispose]();
      await output[Symbol.asyncDispose]();
      await refs[Symbol.asyncDispose]();
      await served[Symbol.asyncDispose]();
    },
  };
}
