// The syntax tree's objects of the editor's document, read through the host.
import { documents } from "knot";
import type { State } from "./normal.js";
import type { BufferLines } from "./lines.js";
import type { Position } from "./motions.js";
import type { Span, Syntax, SyntaxMatch, TreeObject } from "./objects.js";

/** The tree objects of the state's document, or null for a buffer outside
 * document identity. */
export function syntaxOf(state: State, lines: BufferLines): Syntax | null {
  const id = state.document;
  if (id === null) return null;
  const span = async (range: { startByteOffset: number; endByteOffset: number }): Promise<Span> => ({
    start: await lines.position(range.startByteOffset),
    end: await lines.position(range.endByteOffset),
  });
  return {
    async enclosing(at, object) {
      const offset = await lines.offset(at);
      const found = await documents.textObjects(id, { startByteOffset: offset, endByteOffset: offset }, object);
      if (!found.defined) return null;
      const matches: SyntaxMatch[] = [];
      for (const match of found.matches) {
        matches.push({ outer: await span(match.outer), inner: match.inner === null ? null : await span(match.inner) });
      }
      return matches;
    },
    async nextStart(at, object) {
      const { nextStart } = await documents.textObjectNeighbors(id, await lines.offset(at), object);
      return nextStart === null ? null : lines.position(nextStart);
    },
  };
}

/** The start or end of the function `count` away from `from` in a direction,
 * or null when there is none, or the text has no functions. The end is the
 * position of the function's last character; a repeat that finds no further
 * function stays at the last one found. */
export async function functionMotion(
  state: State,
  lines: BufferLines,
  from: Position,
  motion: "function-next-start" | "function-previous-start" | "function-next-end" | "function-previous-end",
  count: number,
): Promise<Position | null> {
  const id = state.document;
  if (id === null) return null;
  const object: TreeObject = "function";
  const forward = motion.includes("next");
  const start = motion.endsWith("start");
  let offset = await lines.offset(from);
  let moved = false;
  for (let step = 0; step < count; step++) {
    // An end is the offset after the function's last character, which the
    // caret must be before to move on to it.
    const neighbors = await documents.textObjectNeighbors(id, start ? offset : offset + 1, object);
    if (!neighbors.defined) return null;
    const found = forward
      ? (start ? neighbors.nextStart : neighbors.nextEnd)
      : (start ? neighbors.previousStart : neighbors.previousEnd);
    if (found === null) break;
    offset = start ? found : found - 1;
    moved = true;
  }
  return moved ? lines.position(offset) : null;
}
