// Hunks and buffers for the pure tests.
import type { ByteRange, DiffHunk } from "knot";

export const hunk = (old: [number, number], now: [number, number]): DiffHunk => ({
  old: { start: old[0], end: old[1] },
  new: { start: now[0], end: now[1] },
});

/** A buffer over `text`, with lines split at `\n` as `Buffer` does. */
export function lines(text: string) {
  const ranges: ByteRange[] = [];
  let start = 0;
  for (const line of text.split("\n")) {
    ranges.push({ startByteOffset: start, endByteOffset: start + line.length });
    start += line.length + 1;
  }
  return { lineCount: async () => ranges.length, lineRange: async (line: number) => ranges[line]! };
}
