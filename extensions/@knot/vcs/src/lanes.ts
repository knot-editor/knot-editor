// The lanes of a commit graph. Commits come newest first, a page at a time;
// each lane waits for the commit its line leads down to. A commit's dot takes
// the first lane waiting for it, or a free one, and its first parent goes on
// in that lane. A lane's color follows its index, so new commits at the top
// recolor nothing by themselves.
import type { TreeGraph, TreeGraphLine } from "knot";

/** How many `graph.color` keys there are. */
const COLORS = 8;
/** A tree row draws this many lanes, so lines wholly past them are left out. */
const DRAWN = 16;

type Commit = { readonly id: string; readonly parents: readonly string[] };

/** The state after some commits, from which the next page goes on. */
export type Lanes = {
  /** The commit each lane waits for, null for a free lane. */
  readonly waiting: readonly (string | null)[];
  /** The commits laid out so far. */
  readonly listed: ReadonlySet<string>;
};

export const NO_LANES: Lanes = { waiting: [], listed: new Set() };

const colorOf = (lane: number) => `graph.color${lane % COLORS}` as const;

/**
 * Lays out the next `commits`. One already listed is left out. A parent
 * listed before its child, which wrong or equal commit dates cause, gets no
 * line from the child: its row is above.
 */
export function layOut<C extends Commit>(lanes: Lanes, commits: readonly C[]): { lanes: Lanes; rows: { commit: C; graph: TreeGraph }[] } {
  const waiting = [...lanes.waiting];
  const listed = new Set(lanes.listed);
  const rows: { commit: C; graph: TreeGraph }[] = [];

  const free = () => {
    const lane = waiting.indexOf(null);
    return lane < 0 ? waiting.length : lane;
  };

  for (const commit of commits) {
    if (listed.has(commit.id)) continue;
    listed.add(commit.id);
    const above: TreeGraphLine[] = [];
    const below: TreeGraphLine[] = [];
    const draw = (lines: TreeGraphLine[], from: number, to: number, lane: number) => {
      if (Math.min(from, to) < DRAWN) lines.push({ from, to, color: colorOf(lane) });
    };

    const first = waiting.indexOf(commit.id);
    const dot = first < 0 ? free() : first;
    waiting.forEach((awaited, lane) => {
      if (awaited === null) return;
      if (awaited !== commit.id) {
        draw(above, lane, lane, lane);
        draw(below, lane, lane, lane);
        return;
      }
      draw(above, lane, dot, lane);
      waiting[lane] = null;
    });

    [...new Set(commit.parents)].forEach((parent, index) => {
      if (listed.has(parent)) return;
      // Lines to one parent join at its dot, but a merge goes to the lane already leading there.
      const known = index === 0 ? -1 : waiting.indexOf(parent);
      const lane = index === 0 ? dot : known < 0 ? free() : known;
      waiting[lane] = parent;
      draw(below, dot, lane, lane);
    });
    while (waiting.at(-1) === null) waiting.pop();
    rows.push({ commit, graph: { dot: { lane: dot, color: colorOf(dot) }, above, below } });
  }
  return { lanes: { waiting, listed }, rows };
}
