// The diff view: a composite tab of two editors, either side an open document
// (editable) or a read-only snapshot, with a strip joining their changed
// lines. Both sides are compared natively after each edit, debounced, and the
// result paints bands and wedges on each editor, redraws the strip, and links
// the editors' scrolling. The inline layout keeps only the modified editor and
// shows each hunk's original lines above it as block rows.
import { buffers, commands, diff, documents, files, icons, keymaps, settings, windows, workbench } from "knot";
import type {
  Buffer,
  CommandContext,
  CompositeGroup,
  CompositeInstance,
  CompositeLayout,
  ViewNodeInfo,
  ViewTarget,
  CompositeRegistration,
  Disposable,
  DiffHunk,
  DocumentId,
  EditorHandle,
  ExtensionBuffer,
  Fold,
  FoldRange,
  JsonValue,
  ViewNodeTarget,
} from "knot";
import { defineStagedColors } from "./colors.js";
import { diffs } from "./contract.js";
import {
  blocksOf,
  collapsedRuns,
  connectorLinks,
  decorationsOf,
  endLine,
  foldOverlapsHunk,
  mirroredFolds,
  hunkAtLine,
  hunkEdit,
  scrollLink,
  stagedFlags,
  targetLine,
  type Side,
} from "./hunks.js";
import { positionOf, toolbarOf, type OpenerAction } from "./toolbar.js";

/** Milliseconds after the last edit before the sides are compared again. */
const DELAY = 150;

/** The key context of a diff's editors, for bindings that apply only in a diff. */
export const DIFF_CONTEXT = "diff";

declare module "knot" {
  interface Settings {
    /** How a diff tab opens: side by side, or inline above the modified text. */
    "diff.layout": "sideBySide" | "inline";
    /** Whether a diff opens with its long unchanged runs hidden. */
    "diff.collapseUnchanged": boolean;
    /** Whether a diff opens ignoring whitespace-only differences. */
    "diff.ignoreWhitespace": boolean;
    /** Unchanged lines kept beside each change when runs are hidden. */
    "diff.contextLines": number;
  }
}

export const NEXT_HUNK = "diff.nextHunk";
export const PREVIOUS_HUNK = "diff.previousHunk";
export const TOGGLE_LAYOUT = "diff.toggleLayout";
export const TOGGLE_COLLAPSE = "diff.toggleCollapseUnchanged";
export const TOGGLE_IGNORE_WHITESPACE = "diff.toggleIgnoreWhitespace";
export const TOGGLE_SCROLL_LINK = "diff.toggleScrollLink";
export const APPLY_TO_RIGHT = "diff.applyToRight";
export const APPLY_TO_LEFT = "diff.applyToLeft";
export const COMPARE_WITH_SAVED = "diff.compareWithSaved";

type Layout = "sideBySide" | "inline";

type SnapshotSpec = { label: string; text: string; language?: string | undefined };
type DocumentSpec = { label: string; document: string };
type SideSpec = SnapshotSpec | DocumentSpec;

/** One side of an open diff. */
type Part = {
  label: string;
  language: string | null;
  buffer: Buffer;
  /** The snapshot's buffer, which this package disposes; null for a document. */
  owned: ExtensionBuffer | null;
  document: DocumentId | null;
  editor: EditorHandle | null;
  view: ViewNodeTarget | null;
  listener: Disposable | null;
  /** Follows the editor's caret for the toolbar's position. */
  selection: Disposable | null;
  /** Follows the editor's folds, to mirror them onto the other side. */
  folds: Disposable | null;
};

type Direction = "next" | "previous";
type Start = "firstHunk" | "lastHunk";

/** The diff Next or Previous Difference opens past the ends of this one. */
type Step = { label: string; command: string; arguments?: JsonValue | undefined };
type Steps = { previous?: Step | undefined; next?: Step | undefined };

/** An open diff. */
type Open = {
  id: string;
  composite: CompositeInstance;
  parts: [Part, Part];
  layout: Layout;
  /** Whether whitespace-only differences are left out of the comparison. */
  ignoreWhitespace: boolean;
  /** Whether scrolling one side scrolls the other. */
  scrollLinked: boolean;
  hunks: readonly DiffHunk[];
  /** The revisions of the original and modified buffers that `hunks` were compared at. */
  revisions: [number, number];
  /** The text between the sides whose changes are drawn dimmer, null when there is none. */
  staged: string | null;
  /** Whether each hunk is staged. */
  flags: readonly boolean[];
  /** The buttons the opener supplied. */
  actions: readonly OpenerAction[];
  /** Where the hunk commands go past the ends; null when they wrap. */
  steps: Steps | null;
  /** The press that announced a step, and the caret it left; the next one there takes the step. */
  announced: { direction: Direction; side: Side; caret: number } | null;
  /** The tab's tooltip without the side labels, which follow `setText`. */
  path: string | undefined;
  /** The side and line the caret last rested on, which the toolbar's position follows. */
  caret: { side: Side; line: number };
  /** Whether the modified editor hides any unchanged lines. */
  collapsed: boolean;
  /** The hidden folds each side was last left with by this package, so their notifications are not mirrored back. */
  applied: Partial<Record<Side, string>>;
  /** The sides whose fold change waits for the next comparison, which knows where the lines now lie. */
  dirty: Set<Side>;
  /** Fold mirroring runs one change at a time. */
  mirroring: Promise<void>;
  timer: ReturnType<typeof setTimeout> | null;
  running: boolean;
  /** A request arrived while a run was in flight, joined into one more run. */
  pending: boolean;
  /** The unchanged runs are hidden afresh after the next comparison. */
  refold: boolean;
  closed: boolean;
};

const SIDES: readonly Side[] = ["original", "modified"];

const hiddenOf = (folds: readonly Fold[]): FoldRange[] =>
  folds.filter((fold) => fold.hidden).map(({ start, end }) => ({ start, end }));

const foldKey = (folds: readonly FoldRange[]) => JSON.stringify(folds.map(({ start, end }) => [start, end]));

/** Leaves `editor` with exactly the hidden folds `wanted`. */
async function setHidden(editor: EditorHandle, wanted: readonly FoldRange[]) {
  const current = hiddenOf(await editor.folds());
  const has = (list: readonly FoldRange[], fold: FoldRange) =>
    list.some((other) => other.start === fold.start && other.end === fold.end);
  for (const fold of current) if (!has(wanted, fold)) await editor.unfold(fold);
  for (const fold of wanted) if (!has(current, fold)) await editor.fold(fold, { hidden: true });
}

/** Whether each hunk of the sides is staged: `modified` has its lines as the `staged` text does. */
async function flagsOf(hunks: readonly DiffHunk[], staged: string | null, modified: Buffer): Promise<boolean[]> {
  if (staged === null || hunks.length === 0) return hunks.map(() => false);
  return stagedFlags(hunks, (await diff(staged, modified)).hunks);
}

/** The editor views beneath `node`, in layout order; a header's group nests them. */
function editorsOf(node: ViewNodeInfo): ViewNodeInfo[] {
  return node.children.flatMap((child) => (child.kind === "editor" ? [child] : editorsOf(child)));
}

function isGone(error: unknown) {
  const code = (error as { code?: string }).code;
  return code === "BufferClosed" || code === "InvalidTarget" || code === "Cancelled" || code === "OwnershipDisposed";
}

/** Awaits `work`, ignoring a failure: the thing it tears down is gone already. */
async function quietly(work: PromiseLike<unknown> | undefined) {
  try {
    await work;
  } catch {
    // Nothing is left to release.
  }
}

function same(left: readonly unknown[], right: readonly unknown[]) {
  return JSON.stringify(left) === JSON.stringify(right);
}

/** Serves the diff contract and the hunk commands; resolves with what stops both. */
export async function start(): Promise<Disposable> {
  const open = new Map<string, Open>();
  let counter = 0;

  await settings.define({
    key: "diff.layout",
    type: "string",
    default: "sideBySide",
    description:
      'How a diff tab opens: "sideBySide" shows the original and modified texts in two editors, "inline" shows the modified text with the original\'s changed lines above it.',
  });
  await settings.define({
    key: "diff.collapseUnchanged",
    type: "boolean",
    default: true,
    description: "Whether a diff opens with each long run of unchanged lines hidden behind a row that reveals them.",
  });
  await settings.define({
    key: "diff.ignoreWhitespace",
    type: "boolean",
    default: false,
    description: "Whether a diff opens ignoring differences in whitespace; the toolbar's Ignore Whitespace button changes one open tab.",
  });
  await settings.define({
    key: "diff.contextLines",
    type: "integer",
    default: 3,
    description: "Unchanged lines that stay visible on each side of a change when unchanged runs are hidden.",
  });
  await defineStagedColors();
  await icons.define("diff.tab", { lucide: "git-compare" });
  await icons.define("diff.previous", { lucide: "arrow-up" });
  await icons.define("diff.next", { lucide: "arrow-down" });
  await icons.define("diff.applyToLeft", { lucide: "chevron-left" });
  await icons.define("diff.applyToRight", { lucide: "chevron-right" });
  await icons.define("diff.collapse", { lucide: "fold-vertical" });
  await icons.define("diff.expand", { lucide: "unfold-vertical" });
  await icons.define("diff.ignoreWhitespace", { lucide: "space" });
  await icons.define("diff.scrollLink", { lucide: "link" });
  await icons.define("diff.layout.sideBySide", { lucide: "rows-2" });
  await icons.define("diff.layout.inline", { lucide: "columns-2" });
  const registration: CompositeRegistration = await workbench.registerComposite({ id: "diff.view" });

  /** A side's header: its label above its editor. */
  const headed = (label: string, editor: CompositeLayout): CompositeGroup => ({
    type: "column",
    children: [{ type: "controls", items: [{ type: "label", text: label }] }, editor],
  });

  const layout = ({ parts, hunks, flags, layout }: Pick<Open, "parts" | "hunks" | "flags" | "layout">): CompositeGroup => {
    const source = (part: Part) => (part.owned !== null ? { buffer: part.owned } : { document: part.document! });
    const modified = { type: "editor", key: "modified", focused: true, ...source(parts[1]) } as const;
    if (layout === "inline") {
      return {
        type: "column",
        children: [{ type: "controls", items: [{ type: "label", text: titleOf(parts) }] }, modified],
      };
    }
    return {
      type: "row",
      children: [
        headed(parts[0].label, { type: "editor", key: "original", ...source(parts[0]) }),
        {
          type: "connector",
          first: "original",
          second: "modified",
          links: connectorLinks(hunks, flags, {
            toRight: parts[1].owned === null ? APPLY_TO_RIGHT : null,
            toLeft: parts[0].owned === null ? APPLY_TO_LEFT : null,
          }),
        },
        headed(parts[1].label, modified),
      ],
    };
  };

  /** The scroll link of a layout: the inline one has a single editor to link. */
  const link = ({ hunks, layout, scrollLinked = true }: Pick<Open, "hunks" | "layout"> & { scrollLinked?: boolean }) =>
    layout === "inline" || !scrollLinked ? null : scrollLink(hunks);

  /** The tab's toolbar for the diff's current hunks, caret, layout, and actions. */
  const toolbar = (diffView: Pick<Open, "hunks" | "caret" | "layout" | "actions" | "collapsed" | "ignoreWhitespace" | "scrollLinked"> & { parts: [Part, Part] }, style = diffView.layout) =>
    toolbarOf(
      {
        hunks: diffView.hunks,
        position: positionOf(diffView.hunks, diffView.caret.side, diffView.caret.line),
        layout: style,
        collapsed: diffView.collapsed,
        ignoreWhitespace: diffView.ignoreWhitespace,
        scrollLinked: diffView.scrollLinked,
        editable: { original: diffView.parts[0].owned === null, modified: diffView.parts[1].owned === null },
      },
      diffView.actions,
      {
        previous: PREVIOUS_HUNK,
        next: NEXT_HUNK,
        applyToLeft: APPLY_TO_LEFT,
        applyToRight: APPLY_TO_RIGHT,
        layout: TOGGLE_LAYOUT,
        collapse: TOGGLE_COLLAPSE,
        ignoreWhitespace: TOGGLE_IGNORE_WHITESPACE,
        scrollLink: TOGGLE_SCROLL_LINK,
      },
    );

  async function makePart(spec: SideSpec): Promise<Part> {
    if ("document" in spec) {
      const document = await documents.get(spec.document as DocumentId);
      if (document === null) throw new Error(`no open document ${spec.document}`);
      return {
        label: spec.label,
        language: null,
        buffer: document.buffer,
        owned: null,
        document: document.id,
        editor: null,
        view: null,
        listener: null,
        selection: null,
        folds: null,
      };
    }
    const owned = await buffers.create({ text: spec.text, language: spec.language ?? null, readOnly: true });
    return {
      label: spec.label,
      language: spec.language ?? null,
      buffer: owned,
      owned,
      document: null,
      editor: null,
      view: null,
      listener: null,
      selection: null,
      folds: null,
    };
  }

  /** Finds the editors of the diff's tab: both sides, or only the modified one inline. */
  async function locate(diffView: Open) {
    const current = await diffView.composite.currentTarget();
    if (current === null) return;
    for (const window of await windows.list()) {
      const found = windows.findView(window, current);
      if (found === null) continue;
      const editors = editorsOf(found.view);
      const shownParts = diffView.layout === "inline" ? [diffView.parts[1]] : diffView.parts;
      if (diffView.layout === "inline") {
        diffView.parts[0].view = null;
        diffView.parts[0].editor = null;
      }
      for (const [index, part] of shownParts.entries()) {
        const view = editors[index];
        if (view === undefined) continue;
        part.view = view.target;
        part.editor = await workbench.editor(view.target);
        await part.editor.setKeyContext(DIFF_CONTEXT, true);
        await quietly(part.selection?.[Symbol.asyncDispose]());
        const side = SIDES[diffView.parts.indexOf(part)]!;
        part.selection = await part.editor.onDidChangeSelection(async ({ caret }) => {
          // The notice of the move that led to the end can arrive after the press there.
          if (diffView.announced?.side === side && diffView.announced.caret !== caret) diffView.announced = null;
          diffView.caret = { side, line: await part.buffer.lineAt(caret) };
          await showToolbar(diffView);
        });
        await quietly(part.folds?.[Symbol.asyncDispose]());
        part.folds = await part.editor.onDidChangeFolds((folds) => foldsChanged(diffView, side, folds));
      }
      return;
    }
  }

  /** The toolbar last shown, to update the tab only when it changes. */
  const shownToolbars = new WeakMap<Open, string>();

  /** Shows the toolbar for the diff's state when it differs from the one shown. */
  async function showToolbar(diffView: Open) {
    const items = toolbar(diffView);
    const key = JSON.stringify(items);
    if (shownToolbars.get(diffView) === key) return;
    await diffView.composite.update({ toolbar: items });
    shownToolbars.set(diffView, key);
  }

  /** Whether the diff's tab is still shown. */
  async function shown(diffView: Open) {
    return (await diffView.composite.currentTarget()) !== null;
  }

  /** The open diff whose tab is `target`, which stays its name for it after moves. */
  async function diffOf(target: ViewTarget | null) {
    for (const candidate of open.values()) {
      if ((await candidate.composite.currentTarget()) === target) return candidate;
    }
    return undefined;
  }

  async function release(diffView: Open) {
    if (diffView.closed) return;
    diffView.closed = true;
    open.delete(diffView.id);
    if (diffView.timer !== null) clearTimeout(diffView.timer);
    for (const part of diffView.parts) {
      await quietly(part.listener?.[Symbol.asyncDispose]());
      await quietly(part.selection?.[Symbol.asyncDispose]());
      await quietly(part.folds?.[Symbol.asyncDispose]());
      await quietly(part.owned?.[Symbol.asyncDispose]());
    }
  }

  /**
   * Collapses afresh: each side hides its long unchanged runs and nothing else.
   * The modified line `keep` stays visible with its context, so a caret there
   * does not expand a run.
   */
  const collapse = (diffView: Open, keep?: number) => serially(diffView, () => collapseNow(diffView, keep));

  async function collapseNow(diffView: Open, keep?: number) {
    const context = Math.max(0, Math.floor((await settings.get("diff.contextLines")) ?? 3));
    const [original, modified] = diffView.parts;
    // The kept line counts as a change of the modified side, which splits the run it lies in.
    const marked: DiffHunk[] = [...diffView.hunks];
    if (keep !== undefined) {
      const at = marked.findIndex((hunk) => hunk.new.start > keep);
      marked.splice(at < 0 ? marked.length : at, 0, {
        old: { start: 0, end: 0 },
        new: { start: keep, end: keep + 1 },
      });
    }
    const runs = collapsedRuns(marked, "modified", await modified.buffer.lineCount(), context);
    if (modified.editor !== null) await setHidden(modified.editor, runs);
    diffView.applied.modified = foldKey(runs);
    diffView.collapsed = runs.length > 0;
    if (original.editor !== null) {
      const counterparts = mirroredFolds(diffView.hunks, "modified", runs);
      await setHidden(original.editor, counterparts);
      diffView.applied.original = foldKey(counterparts);
    }
    await showToolbar(diffView);
  }

  /** Shows every unchanged line. */
  const expand = (diffView: Open) => serially(diffView, () => expandNow(diffView));

  async function expandNow(diffView: Open) {
    for (const [index, part] of diffView.parts.entries()) {
      if (part.editor === null) continue;
      await setHidden(part.editor, []);
      diffView.applied[SIDES[index]!] = foldKey([]);
    }
    diffView.collapsed = false;
    await showToolbar(diffView);
  }

  /** Shows the lines of any hidden fold that a hunk now touches. */
  const expandTouched = (diffView: Open) => serially(diffView, () => expandTouchedNow(diffView));

  async function expandTouchedNow(diffView: Open) {
    for (const [index, part] of diffView.parts.entries()) {
      if (part.editor === null) continue;
      const side = SIDES[index]!;
      for (const fold of hiddenOf(await part.editor.folds())) {
        if (foldOverlapsHunk(diffView.hunks, side, fold)) await part.editor.unfold(fold);
      }
    }
  }

  /**
   * Runs a change of the editors' folds after the ones before it. A notification of a change reads the
   * folds when its turn comes, so it never sees a change half done.
   */
  function serially<T>(diffView: Open, work: () => Promise<T>): Promise<T> {
    const result = diffView.mirroring.then(work);
    diffView.mirroring = result.then(
      () => {},
      () => {},
    );
    return result;
  }

  /** Leaves the other side with the hidden folds of `side`, where its lines are. */
  function mirror(diffView: Open, side: Side, forced = false) {
    return serially(diffView, async () => {
      const [from, to] = side === "original" ? diffView.parts : [diffView.parts[1], diffView.parts[0]];
      if (from.editor === null || to.editor === null || diffView.closed) return;
      const hidden = hiddenOf(await from.editor.folds());
      if (!forced && diffView.applied[side] === foldKey(hidden)) return;
      // A repeat notification of these folds must not mirror them over a later change of the other side.
      diffView.applied[side] = foldKey(hidden);
      const wanted = mirroredFolds(diffView.hunks, side, hidden);
      await setHidden(to.editor, wanted);
      diffView.applied[side === "original" ? "modified" : "original"] = foldKey(wanted);
    });
  }

  /** Follows a side's folds: the toolbar's fold button, and the other side. */
  async function foldsChanged(diffView: Open, side: Side, folds: readonly Fold[]) {
    if (side === "modified") {
      diffView.collapsed = folds.some((fold) => fold.hidden);
      await showToolbar(diffView);
    }
    // While the sides are compared again the hunks are out of date, so the lines would be mirrored wrongly.
    if (diffView.timer !== null || diffView.running) {
      diffView.dirty.add(side);
      return;
    }
    await mirror(diffView, side);
  }

  /** Paints both editors from the hunks of the revisions compared. */
  async function paint(diffView: Open, revisions: [number, number]) {
    for (const [index, part] of diffView.parts.entries()) {
      // A layout change during the awaits clears the part's editor, so paint the one it had.
      const editor = part.editor;
      if (editor === null) continue;
      const items = await decorationsOf(part.buffer, diffView.hunks, SIDES[index]!, diffView.flags);
      await editor.setDecorations(items, { ifRevision: revisions[index]! });
    }
  }

  /** Shows each hunk's original lines above the modified text inline, and none otherwise. */
  async function showBlocks(diffView: Open) {
    const editor = diffView.parts[1].editor;
    if (editor === null) return;
    const blocks =
      diffView.layout === "inline" ? blocksOf(diffView.hunks, diffView.parts[0].buffer, diffView.flags) : [];
    await editor.setBlocks(blocks);
  }

  /** Compares the sides and shows the result; an edit that raced it is compared again by its own notification. */
  async function refresh(diffView: Open) {
    const [original, modified] = diffView.parts;
    const result = await diff(original.buffer, modified.buffer, {
      ignoreWhitespace: diffView.ignoreWhitespace,
      inline: true,
    });
    const flags = await flagsOf(result.hunks, diffView.staged, modified.buffer);
    const changed = !same(result.hunks, diffView.hunks) || !same(flags, diffView.flags);
    diffView.hunks = result.hunks;
    diffView.revisions = [result.oldRevision!, result.newRevision!];
    diffView.flags = flags;
    if (changed) await expandTouched(diffView);
    if (changed) {
      await diffView.composite.update({ layout: layout(diffView), scrollLink: link(diffView) });
    }
    await showBlocks(diffView);
    if (changed) await showToolbar(diffView);
    try {
      await paint(diffView, [result.oldRevision!, result.newRevision!]);
    } catch (error) {
      if ((error as { code?: string }).code !== "RevisionConflict") throw error;
    }
  }

  async function run(diffView: Open) {
    if (diffView.running) {
      diffView.pending = true;
      return;
    }
    diffView.running = true;
    try {
      do {
        diffView.pending = false;
        try {
          await refresh(diffView);
          if (diffView.pending) continue;
          if (diffView.refold && !diffView.closed) {
            diffView.refold = false;
            await collapse(diffView);
          }
          // A fold change that arrives while this mirrors is noted again, so keep going until none is left
          // or a request to compare again makes the hunks out of date.
          while (diffView.dirty.size > 0 && diffView.timer === null && !diffView.pending && !diffView.closed) {
            const [side] = diffView.dirty;
            diffView.dirty.delete(side!);
            await mirror(diffView, side!);
          }
        } catch (error) {
          // A side's buffer or editor was replaced while comparing; a request that raced it compares again.
          if (isGone(error)) {
            if (!(await shown(diffView))) await release(diffView);
          } else if (!diffView.pending) {
            // With a request waiting, a text changed under the comparison, whose lines no longer hold.
            throw error;
          }
        }
      } while (diffView.pending && !diffView.closed);
    } finally {
      diffView.running = false;
    }
  }

  const kick = (diffView: Open) => void run(diffView).catch(() => {});

  function schedule(diffView: Open) {
    diffView.announced = null;
    if (diffView.timer !== null) clearTimeout(diffView.timer);
    diffView.timer = setTimeout(() => {
      diffView.timer = null;
      kick(diffView);
    }, DELAY);
  }

  async function listen(diffView: Open, part: Part) {
    await quietly(part.listener?.[Symbol.asyncDispose]());
    part.listener = await part.buffer.onDidChange(() => schedule(diffView));
  }

  const titleOf = ([original, modified]: [Part, Part]) => `${original.label} ↔ ${modified.label}`;

  const tooltipOf = (path: string | undefined, parts: [Part, Part]) =>
    [path?.replace(/^file:\/\//, ""), titleOf(parts)].filter((line) => line !== undefined).join("\n");

  const startLine = (hunks: readonly DiffHunk[], start: Start, side: Side = "modified") =>
    endLine(hunks, side, start === "firstHunk" ? "first" : "last");

  /** Puts the caret at the start of `line`, or of the last line when the text is shorter. */
  async function placeCaret(editor: Pick<EditorHandle, "setSelection">, buffer: Buffer, line: number, jump = false) {
    const { startByteOffset } = await buffer.lineRange(Math.min(line, (await buffer.lineCount()) - 1));
    await editor.setSelection({ anchor: startByteOffset, caret: startByteOffset }, { reveal: "center", ...(jump ? { jump } : {}) });
  }

  async function openDiff(options: {
    original: SideSpec;
    modified: SideSpec;
    title?: string | undefined;
    path?: string | undefined;
    line?: number | undefined;
    preview?: boolean | undefined;
    focus?: boolean | undefined;
    staged?: string | undefined;
    actions?: readonly OpenerAction[] | undefined;
    steps?: Steps | undefined;
    start?: Start | undefined;
  }) {
    const parts: [Part, Part] = [await makePart(options.original), await makePart(options.modified)];
    try {
      const ignoreWhitespace = (await settings.get("diff.ignoreWhitespace")) === true;
      const { hunks, oldRevision, newRevision } = await diff(parts[0].buffer, parts[1].buffer, { ignoreWhitespace, inline: true });
      const style: Layout = (await settings.get("diff.layout")) === "inline" ? "inline" : "sideBySide";
      const staged = options.staged ?? null;
      const flags = await flagsOf(hunks, staged, parts[1].buffer);
      const shape = { parts, hunks, flags, layout: style };
      const line = (options.start === undefined ? null : startLine(hunks, options.start)) ?? options.line;
      const state = { parts, hunks, layout: style, collapsed: false, ignoreWhitespace, scrollLinked: true, actions: options.actions ?? [], caret: { side: "modified" as Side, line: line ?? 0 } };
      const scroll = link(shape);
      const composite = await registration.open({
        title: options.title ?? titleOf(parts),
        tooltip: tooltipOf(options.path, parts),
        icon: "diff.tab",
        layout: layout(shape),
        ...(scroll === null ? {} : { scrollLink: scroll }),
        toolbar: toolbar(state),
        ...(options.preview === true ? { preview: true } : {}),
        ...(options.focus === false ? { focus: false } : {}),
      });
      counter += 1;
      const diffView: Open = {
        id: `diff-${counter}`,
        composite,
        parts,
        layout: style,
        ignoreWhitespace,
        scrollLinked: true,
        hunks,
        revisions: [oldRevision!, newRevision!],
        staged,
        flags,
        actions: state.actions,
        steps: options.steps ?? null,
        announced: null,
        path: options.path,
        caret: state.caret,
        collapsed: false,
        applied: {},
        dirty: new Set(),
        mirroring: Promise.resolve(),
        timer: null,
        running: false,
        pending: false,
        refold: false,
        closed: false,
      };
      open.set(diffView.id, diffView);
      await locate(diffView);
      for (const part of parts) await listen(diffView, part);
      const modified = parts[1];
      const kept = line === undefined ? undefined : Math.min(line, (await modified.buffer.lineCount()) - 1);
      if ((await settings.get("diff.collapseUnchanged")) !== false) await collapse(diffView, kept);
      if (line !== undefined && modified.editor !== null) await placeCaret(modified.editor, modified.buffer, line);
      shownToolbars.set(diffView, JSON.stringify(toolbar(diffView)));
      kick(diffView);
      return diffView;
    } catch (error) {
      for (const part of parts) await quietly(part.owned?.[Symbol.asyncDispose]());
      throw error;
    }
  }

  function openOf(id: string) {
    const diffView = open.get(id);
    if (diffView === undefined) throw new Error(`no open diff ${id}`);
    return diffView;
  }

  const served = await diffs.serve({
    async open(options) {
      return (await openDiff(options)).id;
    },
    async setText({ id, side, text, label, refold }) {
      const diffView = openOf(id);
      const again = refold === true && diffView.collapsed;
      if (side === "staged") {
        if (diffView.staged === text) return;
        diffView.staged = text;
        if (again) diffView.refold = true;
        kick(diffView);
        return;
      }
      const part = diffView.parts[SIDES.indexOf(side)]!;
      if (part.owned === null) throw new Error("a document side has no text to replace");
      if (label !== undefined && label !== part.label) {
        part.label = label;
        await diffView.composite.update({ layout: layout(diffView), scrollLink: link(diffView), tooltip: tooltipOf(diffView.path, diffView.parts) });
      }
      // One edit of what differs, so the editor keeps its caret, scroll, and folds.
      await part.owned.setText(text);
      // Only now, or a comparison of the old text already running would take it.
      if (again) diffView.refold = true;
      kick(diffView);
    },
    async setActions({ id, actions }) {
      const diffView = openOf(id);
      diffView.actions = actions;
      await showToolbar(diffView);
    },
    async setSteps({ id, steps }) {
      const diffView = openOf(id);
      // A step that changed is not the one announced.
      if (!same([diffView.steps], [steps ?? null])) diffView.announced = null;
      diffView.steps = steps ?? null;
    },
    async keep(id) {
      await openOf(id).composite.keep();
    },
    async activate({ id, focus, start }) {
      const diffView = openOf(id);
      await diffView.composite.activate(focus === false ? { focus } : {});
      if (start === undefined) return;
      // The hunks may be those of a text just replaced.
      await refresh(diffView);
      // Either side may have the focus, and the hunk commands start from its caret.
      for (const [index, { editor, buffer }] of diffView.parts.entries()) {
        const line = startLine(diffView.hunks, start, SIDES[index]!);
        if (editor !== null && line !== null) await placeCaret(editor, buffer, line);
      }
    },
    async close(id) {
      const diffView = open.get(id);
      if (diffView === undefined) return;
      await quietly(diffView.composite.close());
      await release(diffView);
    },
  });

  /**
   * Moves the caret of the focused side to the next or previous hunk. Past the
   * ends it wraps, or in a diff with steps announces the step there and takes
   * it on the second press.
   */
  const go = (direction: Direction) => async ({ target, editor, buffer }: CommandContext) => {
    if (editor === null || buffer === null) commands.unavailable();
    const diffView = await diffOf(target.viewTarget);
    if (diffView === undefined) commands.unavailable();
    const index = diffView.parts.findIndex((part) => part.view !== null && part.view === target.focusedView);
    const side = SIDES[index < 0 ? 1 : index]!;
    const { caret } = await editor.selection();
    let line = targetLine(diffView.hunks, side, await buffer.lineCount(), await buffer.lineAt(caret), direction);
    if (line === null && diffView.steps !== null) {
      await stepPast(diffView, diffView.steps, { direction, side, caret });
      return;
    }
    line ??= endLine(diffView.hunks, side, direction === "next" ? "first" : "last");
    if (line === null) commands.unavailable();
    diffView.announced = null;
    await placeCaret(editor, buffer, line, true);
  };

  /** Announces the step past the end that `press` reached, or takes it when the last press announced it. */
  async function stepPast(diffView: Open, steps: Steps, press: NonNullable<Open["announced"]>) {
    const step = steps[press.direction];
    const end = press.direction === "next" ? "Last" : "First";
    if (step === undefined) {
      diffView.announced = null;
      await workbench.showMessage(`${end} difference in the ${end.toLowerCase()} file`);
    } else if (diffView.announced !== null && same([diffView.announced], [press])) {
      diffView.announced = null;
      await commands.invoke(step.command, step.arguments ?? null);
    } else {
      diffView.announced = press;
      await workbench.showMessage(`${end} difference. Press again for the ${press.direction} file (${step.label})`);
    }
  }

  /**
   * Copies one hunk's lines from the side the command's name gives to the
   * other, as one edit at the revisions the hunks were compared at. The hunk is
   * the one at the focused caret, or the one at `{ side, line }`.
   */
  const apply = (toward: Side) => async ({ target, editor, buffer, arguments: given }: CommandContext) => {
    const diffView = await diffOf(target.viewTarget);
    if (diffView === undefined) commands.unavailable();
    const asked = given as { side?: unknown; line?: unknown; toward?: unknown } | null | undefined;
    const focusedIndex = diffView.parts.findIndex((part) => part.view !== null && part.view === target.focusedView);
    // `toward` makes the direction relative to the focused side, as in Vim's `dp` and `do`.
    if (asked?.toward === "focused" || asked?.toward === "other") {
      const focused = focusedIndex < 0 ? 1 : focusedIndex;
      toward = SIDES[asked.toward === "focused" ? focused : 1 - focused]!;
    }
    const [from, into] = toward === "modified" ? [0, 1] : [1, 0];
    if (diffView.parts[into]!.owned !== null) commands.unavailable();
    let side: Side;
    let line: number;
    if (asked !== null && asked !== undefined && (asked.side === "original" || asked.side === "modified") && typeof asked.line === "number") {
      ({ side, line } = { side: asked.side, line: asked.line });
    } else {
      if (editor === null || buffer === null) commands.unavailable();
      side = SIDES[focusedIndex < 0 ? 1 : focusedIndex]!;
      line = await buffer.lineAt((await editor.selection()).caret);
    }
    const hunk = hunkAtLine(diffView.hunks, side, await diffView.parts[SIDES.indexOf(side)]!.buffer.lineCount(), line);
    if (hunk === null) commands.unavailable();
    const [source, destination] = [diffView.parts[from]!.buffer, diffView.parts[into]!.buffer];
    const [sourceText, destinationText] = await Promise.all([source.snapshot(), destination.snapshot()]);
    if (sourceText.revision !== diffView.revisions[from] || destinationText.revision !== diffView.revisions[into]) {
      throw new Error("the diff is out of date; try again once it has refreshed");
    }
    await destination.applyEdits([hunkEdit(hunk, SIDES[from]!, sourceText.text, destinationText.text)], {
      ifRevision: destinationText.revision,
    });
  };

  /** Switches the focused diff between side by side and inline. */
  const toggleLayout = async ({ target }: CommandContext) => {
    const diffView = await diffOf(target.viewTarget);
    if (diffView === undefined) commands.unavailable();
    const next: Layout = diffView.layout === "inline" ? "sideBySide" : "inline";
    const shape = { parts: diffView.parts, hunks: diffView.hunks, flags: diffView.flags, layout: next };
    // A failed update changes nothing, so the layout is recorded once it succeeds.
    await diffView.composite.update({ layout: layout(shape), scrollLink: link(shape), toolbar: toolbar(diffView, next) });
    diffView.layout = next;
    shownToolbars.set(diffView, JSON.stringify(toolbar(diffView)));
    await locate(diffView);
    // A returning original editor starts with none of the folds.
    diffView.applied = {};
    await mirror(diffView, "modified", true);
    await showBlocks(diffView);
    kick(diffView);
  };

  /** Switches the focused diff between comparing whitespace and ignoring it. */
  const toggleIgnoreWhitespace = async ({ target }: CommandContext) => {
    const diffView = await diffOf(target.viewTarget);
    if (diffView === undefined) commands.unavailable();
    diffView.ignoreWhitespace = !diffView.ignoreWhitespace;
    await refresh(diffView);
    await showToolbar(diffView);
  };

  /** Switches the focused diff between scrolling both sides together and scrolling them apart. */
  const toggleScrollLink = async ({ target }: CommandContext) => {
    const diffView = await diffOf(target.viewTarget);
    if (diffView === undefined) commands.unavailable();
    const scrollLinked = !diffView.scrollLinked;
    await diffView.composite.update({ scrollLink: link({ ...diffView, scrollLinked }), toolbar: toolbar({ ...diffView, scrollLinked }) });
    diffView.scrollLinked = scrollLinked;
    shownToolbars.set(diffView, JSON.stringify(toolbar(diffView)));
  };

  /** Hides the unchanged runs of the focused diff, or shows them all when some are hidden. */
  const toggleCollapse = async ({ target }: CommandContext) => {
    const diffView = await diffOf(target.viewTarget);
    if (diffView === undefined) commands.unavailable();
    await (diffView.collapsed ? expand(diffView) : collapse(diffView));
  };

  /** The open diff of each document's file on disk, so a second request replaces it. */
  const saved = new Map<DocumentId, string>();

  /** Opens the diff of the document's file on disk against the document, at the caret's line. */
  const compareWithSaved = async ({ editor, buffer }: CommandContext) => {
    if (editor === null || buffer === null) commands.unavailable();
    const document = (await documents.list()).find((candidate) => candidate.buffer === buffer);
    if (document === undefined || document.kind !== "persisted" || document.resourceUri === null) commands.unavailable();
    const text = await files.readText(document.resourceUri);
    const line = await buffer.lineAt((await editor.selection()).caret);
    const previous = saved.get(document.id);
    if (previous !== undefined) {
      saved.delete(document.id);
      const old = open.get(previous);
      if (old !== undefined) {
        await quietly(old.composite.close());
        await release(old);
      }
    }
    if ((await buffer.snapshot()).text === text) {
      await workbench.showMessage("No differences from the file on disk.");
      return;
    }
    const diffView = await openDiff({
      original: { label: "On Disk", text, language: document.language },
      modified: { label: document.title, document: document.id },
      title: `Diff: ${document.title}`,
      path: document.resourceUri,
      line,
      preview: true,
    });
    saved.set(document.id, diffView.id);
  };

  const navigation = [
    await commands.register(COMPARE_WITH_SAVED, compareWithSaved, {
      title: "Compare with Saved",
      keywords: ["diff"],
      when: ["view:editor"],
      description: "Show the differences between the document and its file on disk.",
    }),
    await commands.register(TOGGLE_LAYOUT, toggleLayout, {
      title: "Toggle Diff Layout",
      keywords: ["side by side"],
      description: "Switch the diff between side by side and inline.",
    }),
    await commands.register(TOGGLE_IGNORE_WHITESPACE, toggleIgnoreWhitespace, {
      title: "Toggle Diff Ignore Whitespace",
      description: "Switch the diff between showing and ignoring differences in whitespace.",
    }),
    await commands.register(TOGGLE_SCROLL_LINK, toggleScrollLink, {
      title: "Toggle Diff Scroll Link",
      description: "Switch the diff between scrolling both sides together and scrolling them apart.",
    }),
    await commands.register(TOGGLE_COLLAPSE, toggleCollapse, {
      title: "Toggle Collapse Unchanged",
      description: "Hide the long unchanged stretches of the diff, or show them all when some are hidden.",
    }),
    await commands.register(NEXT_HUNK, go("next"), {
      title: "Go to Next Difference",
      when: [DIFF_CONTEXT],
      description: "Move the cursor to the next changed region of the diff. At the last one, wrap to the first, or press again to open the next file when reviewing a set of changes.",
    }),
    await commands.register(PREVIOUS_HUNK, go("previous"), {
      title: "Go to Previous Difference",
      when: [DIFF_CONTEXT],
      description: "Move the cursor to the previous changed region of the diff. At the first one, wrap to the last, or press again to open the previous file when reviewing a set of changes.",
    }),
    await commands.register(APPLY_TO_RIGHT, apply("modified"), {
      title: "Apply Hunk to Right",
      when: [DIFF_CONTEXT],
      description: "Replace the modified side's lines of the hunk at the cursor with the original's.",
    }),
    await commands.register(APPLY_TO_LEFT, apply("original"), {
      title: "Apply Hunk to Left",
      when: [DIFF_CONTEXT],
      description: "Replace the original side's lines of the hunk at the cursor with the modified's.",
    }),
  ];
  keymaps.bind("alt-f5", NEXT_HUNK, { view: "editor", context: DIFF_CONTEXT });
  keymaps.bind("alt-shift-f5", PREVIOUS_HUNK, { view: "editor", context: DIFF_CONTEXT });
  keymaps.bind("ctrl-alt-shift-right", APPLY_TO_RIGHT, { view: "editor", context: DIFF_CONTEXT });
  keymaps.bind("ctrl-alt-shift-left", APPLY_TO_LEFT, { view: "editor", context: DIFF_CONTEXT });

  // A tab closes without a notice, so each change of the tabs looks for diffs that went.
  const observation = await workbench.observe((event) => {
    if (event.type !== "presentationsChanged" && event.type !== "windowClosed") return;
    for (const diffView of [...open.values()]) {
      void shown(diffView).then((visible) => (visible ? undefined : release(diffView))).catch(() => {});
    }
  });

  return {
    async [Symbol.asyncDispose]() {
      await observation[Symbol.asyncDispose]();
      for (const command of navigation) await command[Symbol.asyncDispose]();
      await served[Symbol.asyncDispose]();
      for (const diffView of [...open.values()]) await release(diffView);
      await registration[Symbol.asyncDispose]();
    },
  };
}
