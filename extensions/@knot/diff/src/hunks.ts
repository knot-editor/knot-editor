// Turning the line hunks of a diff into what the tab shows: bands and gutter
// wedges on each side, the strip between them, and the scroll map.
import type {
  Buffer,
  ByteRange,
  CompositeConnectorLink,
  CompositeScrollLink,
  DiffHunk,
  EditorBlockRows,
  FoldRange,
  ViewDecoration,
} from "knot";

export type Side = "original" | "modified";

const ADDED = "diff.added";
const REMOVED = "diff.removed";
const ADDED_BACKGROUND = "diff.added.background";
const REMOVED_BACKGROUND = "diff.removed.background";
const MODIFIED_BACKGROUND = "diff.modified.background";
const ADDED_INLINE = "diff.added.inline";
const REMOVED_INLINE = "diff.removed.inline";

/** A color key's dimmer form for a hunk whose change the staged text already holds. */
const dimmed = (color: string, staged: boolean | undefined) => (staged === true ? `${color}.staged` : color);

/** Whether two ranges of lines share a line, or an empty one lies within or beside the other. */
function overlap(left: DiffHunk["new"], right: DiffHunk["new"]): boolean {
  if (left.start === left.end || right.start === right.end) return left.start <= right.end && right.start <= left.end;
  return left.start < right.end && right.start < left.end;
}

/**
 * For each of `hunks`, the original's against the modified text, whether it
 * is staged: `unstaged`, the hunks of the staged text against the modified
 * text, has none overlapping its modified lines. A partly staged hunk counts
 * as unstaged.
 */
export function stagedFlags(hunks: readonly DiffHunk[], unstaged: readonly DiffHunk[]): boolean[] {
  return hunks.map((hunk) => !unstaged.some((other) => overlap(hunk.new, other.new)));
}

/** The apply commands the strip's arrows run, each null when its target side is a snapshot. */
export interface ApplyCommands {
  readonly toRight: string | null;
  readonly toLeft: string | null;
}

/**
 * The strip's links: one band per hunk, colored by what the hunk does, with
 * an arrow at each source edge that applies the hunk to an editable side.
 */
export function connectorLinks(
  hunks: readonly DiffHunk[],
  staged: readonly boolean[] = [],
  apply: ApplyCommands = { toRight: null, toLeft: null },
): CompositeConnectorLink[] {
  return hunks.map(({ old, new: now }, index) => ({
    first: old,
    second: now,
    color: dimmed(
      old.start === old.end ? ADDED_BACKGROUND : now.start === now.end ? REMOVED_BACKGROUND : MODIFIED_BACKGROUND,
      staged[index],
    ),
    actions: [
      ...(apply.toRight === null
        ? []
        : [
            {
              edge: "first" as const,
              icon: "diff.applyToRight",
              label: "Apply Hunk to Right",
              command: apply.toRight,
              arguments: { side: "original", line: old.start },
            },
          ]),
      ...(apply.toLeft === null
        ? []
        : [
            {
              edge: "second" as const,
              icon: "diff.applyToLeft",
              label: "Apply Hunk to Left",
              command: apply.toLeft,
              arguments: { side: "modified", line: now.start },
            },
          ]),
    ],
  }));
}

/** The inline layout's rows: each hunk's original lines above the modified line they precede. */
export function blocksOf(
  hunks: readonly DiffHunk[],
  original: Buffer,
  staged: readonly boolean[] = [],
): EditorBlockRows[] {
  return hunks.flatMap(({ old, new: now, oldRanges }, index) =>
    old.start === old.end
      ? []
      : [
          {
            line: now.start,
            source: original,
            lines: old,
            color: dimmed(REMOVED_BACKGROUND, staged[index]),
            highlights: (oldRanges ?? []).map((range) => ({ range, color: dimmed(REMOVED_INLINE, staged[index]) })),
          },
        ],
  );
}

/** The scroll link of the original and modified editors, keyed as the layout is. */
export function scrollLink(hunks: readonly DiffHunk[]): CompositeScrollLink {
  return { first: "original", second: "modified", map: hunks.map(({ old, new: now }) => ({ first: old, second: now })) };
}

/**
 * The bands of one side: a line band over each hunk's lines, with a stronger
 * background over the words the hunk changed, and a wedge at the boundary
 * where the side has none. Reads line ranges of the buffer's
 * current text, so the caller sets them at the revision it diffed.
 */
export async function decorationsOf(
  buffer: Buffer,
  hunks: readonly DiffHunk[],
  side: Side,
  staged: readonly boolean[] = [],
): Promise<ViewDecoration[]> {
  if (hunks.length === 0) return [];
  const last = (await buffer.lineCount()) - 1;
  const items: ViewDecoration[] = [];
  for (const [index, { old, new: now, oldRanges: old_ranges, newRanges: new_ranges }] of hunks.entries()) {
    const [lines, other] = side === "original" ? [old, now] : [now, old];
    if (lines.start === lines.end) {
      // After the last line of a text without a final newline, the wedge sits at the end of the text.
      const offset =
        lines.start > last
          ? (await buffer.lineRange(last)).endByteOffset
          : (await buffer.lineRange(lines.start)).startByteOffset;
      items.push({
        range: { startByteOffset: offset, endByteOffset: offset },
        gutter: { color: dimmed(side === "original" ? ADDED : REMOVED, staged[index]), style: "deletion" },
      });
      continue;
    }
    const first = await buffer.lineRange(Math.min(lines.start, last));
    const final = await buffer.lineRange(Math.min(lines.end - 1, last));
    const color =
      other.start !== other.end ? MODIFIED_BACKGROUND : side === "original" ? REMOVED_BACKGROUND : ADDED_BACKGROUND;
    items.push({
      range: { startByteOffset: first.startByteOffset, endByteOffset: final.endByteOffset },
      decoration: { color: dimmed(color, staged[index]), style: "line" },
    });
    const words = (side === "original" ? old_ranges : new_ranges) ?? [];
    const inline = dimmed(side === "original" ? REMOVED_INLINE : ADDED_INLINE, staged[index]);
    for (const range of words) items.push({ range, decoration: { color: inline, style: "background" } });
  }
  return items;
}

/**
 * The line a move from `caretLine` lands on: the first line of the nearest
 * hunk after (or before) it on `side`, or null when there is none. A removal's
 * line is the one that followed the removed lines, or the last of the side's
 * `lineCount` lines when none did.
 */
export function targetLine(
  hunks: readonly DiffHunk[],
  side: Side,
  lineCount: number,
  caretLine: number,
  direction: "next" | "previous",
): number | null {
  const starts = hunks.map((hunk) => Math.min(linesOf(hunk, side).start, lineCount - 1));
  const beyond = starts.filter((start) => (direction === "next" ? start > caretLine : start < caretLine));
  return beyond.at(direction === "next" ? 0 : -1) ?? null;
}

/** The first line of the first or last hunk on `side`, or null without hunks. */
export function endLine(hunks: readonly DiffHunk[], side: Side, end: "first" | "last"): number | null {
  const hunk = hunks.at(end === "first" ? 0 : -1);
  return hunk === undefined ? null : linesOf(hunk, side).start;
}

const linesOf = (hunk: DiffHunk, side: Side) => (side === "original" ? hunk.old : hunk.new);

/**
 * The lines of `side` to hide: each unchanged run longer than
 * `2 × context + 3` loses all but `context` lines next to a hunk, and the
 * first and last runs keep none at the text's own ends. Nothing hides without
 * hunks.
 */
export function collapsedRuns(hunks: readonly DiffHunk[], side: Side, lineCount: number, context: number): FoldRange[] {
  if (hunks.length === 0) return [];
  const runs: FoldRange[] = [];
  for (let index = 0; index <= hunks.length; index++) {
    const start = index === 0 ? 0 : linesOf(hunks[index - 1]!, side).end;
    const end = index === hunks.length ? lineCount : linesOf(hunks[index]!, side).start;
    if (end - start <= 2 * context + 3) continue;
    const from = index === 0 ? start : start + context;
    const to = index === hunks.length ? end : end - context;
    runs.push({ start: from, end: to - 1 });
  }
  return runs;
}

/**
 * Where `folds` of `from` lie on the other side: an unchanged run has the same
 * lines on both, shifted by what the hunks before it add or remove. A fold
 * that is not within one run has no counterpart.
 */
export function mirroredFolds(hunks: readonly DiffHunk[], from: Side, folds: readonly FoldRange[]): FoldRange[] {
  const to: Side = from === "original" ? "modified" : "original";
  return folds.flatMap(({ start, end }) => {
    let shift = 0;
    for (const hunk of hunks) {
      const own = linesOf(hunk, from);
      if (own.end <= start) shift = linesOf(hunk, to).end - own.end;
      else if (own.start <= end) return [];
      else break;
    }
    return [{ start: start + shift, end: end + shift }];
  });
}

/** Whether a fold of `side` has a line of a hunk, or a hunk's boundary inside it. */
export function foldOverlapsHunk(hunks: readonly DiffHunk[], side: Side, fold: FoldRange): boolean {
  return hunks.some((hunk) => {
    const lines = linesOf(hunk, side);
    return fold.start < lines.end && lines.start <= fold.end;
  });
}

/** The lines of `text`, each with its terminator; hunks index these lines. */
const splitLines = (text: string): string[] => text.match(/[^\n]*\n|[^\n]+$/g) ?? [];

/** The UTF-8 length of `text`. */
const byteLength = (text: string) =>
  [...text].reduce((bytes, char) => {
    const code = char.codePointAt(0)!;
    return bytes + (code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4);
  }, 0);

/**
 * The hunk containing `line` of `side`, else the empty range at that line (a
 * pure insertion or removal), else null. An empty range past the last of the
 * side's `lineCount` lines is also at that last line, where a caret reaches it.
 */
export function hunkAtLine(hunks: readonly DiffHunk[], side: Side, lineCount: number, line: number): DiffHunk | null {
  const inside = hunks.find((hunk) => linesOf(hunk, side).start <= line && line < linesOf(hunk, side).end);
  if (inside !== undefined) return inside;
  const empty = hunks.filter((hunk) => linesOf(hunk, side).start === linesOf(hunk, side).end);
  return (
    empty.find((hunk) => linesOf(hunk, side).start === line) ??
    empty.find((hunk) => Math.min(linesOf(hunk, side).start, lineCount - 1) === line) ??
    null
  );
}

/**
 * The edit of `target` that gives the hunk's lines there the text of the
 * `from` side's lines: the byte range of the target's lines, terminators
 * included, and the source lines to put in it. The source's missing final
 * newline comes along, and an insertion after a final line that lacks one
 * starts with the newline it needs.
 */
export function hunkEdit(
  hunk: DiffHunk,
  from: Side,
  source: string,
  target: string,
): { range: ByteRange; text: string } {
  const into = linesOf(hunk, from === "original" ? "modified" : "original");
  const own = linesOf(hunk, from);
  const targetLines = splitLines(target);
  const before = byteLength(targetLines.slice(0, into.start).join(""));
  const replaced = byteLength(targetLines.slice(into.start, into.end).join(""));
  let text = splitLines(source).slice(own.start, own.end).join("");
  if (replaced === 0 && text !== "" && target !== "" && !target.endsWith("\n") && into.start >= targetLines.length) {
    text = `\n${text}`;
  }
  return { range: { startByteOffset: before, endByteOffset: before + replaced }, text };
}
