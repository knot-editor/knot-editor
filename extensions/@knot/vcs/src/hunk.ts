// What a hunk means for the popup: which hunk a line belongs to, its baseline text, and the edit that discards it.
import type { Buffer, ByteRange, DiffHunk } from "knot";

/** The buffer reads the discard edit needs. */
export type Lines = Pick<Buffer, "lineCount" | "lineRange">;

/** The hunk whose new lines contain `line`, else the removal at it. */
export function hunkAt(hunks: readonly DiffHunk[], line: number, lastLine: number): DiffHunk | null {
  const containing = hunks.find((hunk) => hunk.new.start <= line && line < hunk.new.end);
  if (containing !== undefined) return containing;
  // A removal after the last line of a text without a final newline sits at
  // the end of that line.
  return hunks.find((hunk) => hunk.new.end === hunk.new.start && Math.min(hunk.new.start, lastLine) === line) ?? null;
}

/** The lines of `text`, each with its terminator; hunks index these lines. */
function splitLines(text: string): string[] {
  return text.match(/[^\n]*\n|[^\n]+$/g) ?? [];
}

/** The baseline's lines that the hunk replaced, terminators included. */
export function baselineText(baseline: string, { old }: DiffHunk): string {
  return splitLines(baseline).slice(old.start, old.end).join("");
}

/**
 * The edit that discards a hunk: the byte range of its current lines, with
 * their terminators, and the baseline text to put there. A removal has an
 * empty range where the lines were.
 */
export async function discardEdit(
  baseline: string,
  hunk: DiffHunk,
  buffer: Lines,
): Promise<{ range: ByteRange; text: string }> {
  const count = await buffer.lineCount();
  const last = count - 1;
  const { start, end } = hunk.new;
  const startByteOffset = start > last
    ? (await buffer.lineRange(last)).endByteOffset
    : (await buffer.lineRange(start)).startByteOffset;
  const endByteOffset = end === start
    ? startByteOffset
    : end > last
    ? (await buffer.lineRange(last)).endByteOffset
    : (await buffer.lineRange(end)).startByteOffset;
  return { range: { startByteOffset, endByteOffset }, text: baselineText(baseline, hunk) };
}

/** The stronger backgrounds over the words a replacement hunk changed. */
export type WordHighlights = {
  /** Over the popup's baseline text, which starts at the hunk's first baseline line. */
  readonly removed: { range: ByteRange; color: string }[];
  /** Over the document's text. */
  readonly added: { range: ByteRange; color: string }[];
};

/**
 * The changed words of `hunk`, computed with `inline`, as colored ranges: the
 * removed ones shifted to start at the hunk's first baseline line, which is
 * where the popup's text begins.
 */
export function wordHighlights(baseline: string, hunk: DiffHunk, staged: boolean): WordHighlights {
  const suffix = staged ? ".staged" : "";
  const first = splitLines(baseline).slice(0, hunk.old.start).join("");
  const shift = [...first].reduce((bytes, char) => bytes + (char.codePointAt(0)! < 0x80 ? 1 : char.codePointAt(0)! < 0x800 ? 2 : char.codePointAt(0)! < 0x10000 ? 3 : 4), 0);
  return {
    removed: (hunk.oldRanges ?? []).map(({ startByteOffset, endByteOffset }) => ({
      range: { startByteOffset: startByteOffset - shift, endByteOffset: endByteOffset - shift },
      color: `diff.removed.inline${suffix}`,
    })),
    added: (hunk.newRanges ?? []).map((range) => ({ range, color: `diff.added.inline${suffix}` })),
  };
}
