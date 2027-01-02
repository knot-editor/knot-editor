import type { Disposable, ViewRegistration, WindowTarget } from "knot";

export interface ExplorerState {
  view: ViewRegistration | null;
  /** The folder rows each window has loaded, by row ID. */
  readonly loaded: Map<WindowTarget, Set<string>>;
  /** Each window's chain folders, by URI: the folder rows that built a chain
   * through it, and the folder the chain continued into from it (null for the
   * deepest). */
  readonly chains: Map<WindowTarget, Map<string, ChainLink>>;
  /** The folders, by URI, whose chains each window's user split: they never
   * join a chain nor start one. */
  readonly split: Map<WindowTarget, Set<string>>;
  /** The index feed of each root URI that some window shows. */
  readonly watches: Map<string, Disposable>;
  /** The latest reveal each window started; an earlier one still resolving
   * its rows gives way to it. */
  readonly reveals: Map<WindowTarget, number>;
  /** What Copy or Cut last took, which Paste duplicates or moves. */
  taken: { readonly uris: readonly string[]; readonly cut: boolean } | null;
}

export interface ChainLink {
  readonly parents: Set<string>;
  next: string | null;
}

export function createState(): ExplorerState {
  return { view: null, loaded: new Map(), chains: new Map(), split: new Map(), watches: new Map(), reveals: new Map(), taken: null };
}

export function loadedIn(state: ExplorerState, window: WindowTarget): Set<string> {
  let ids = state.loaded.get(window);
  if (ids === undefined) {
    ids = new Set();
    state.loaded.set(window, ids);
  }
  return ids;
}
