// Compact folders: a chain of folders where each holds only one folder, shown
// as one row that stands for the deepest folder.

/** An entry of a folder as the view shows it. */
export interface ChainEntry {
  readonly uri: string;
  readonly name: string;
  /** Whether a chain may continue into this entry: a folder the view expands. */
  readonly folder: boolean;
}

export interface Chain {
  /** The folders of the chain, from the one it starts at to the deepest. */
  readonly folders: readonly ChainEntry[];
  /** The folder the row stands for. */
  readonly deepest: ChainEntry;
  /** The folder names joined with `/`. */
  readonly label: string;
}

/**
 * Follows the chain from `start`, a folder shown under some parent: while the
 * current folder's only visible entry is a folder, the chain continues into it.
 * `children` lists a folder's visible entries.
 */
export async function followChain(
  start: ChainEntry,
  children: (uri: string) => Promise<readonly ChainEntry[]>,
): Promise<Chain> {
  const folders = [start];
  for (;;) {
    const entries = await children(folders[folders.length - 1]!.uri);
    const only = entries.length === 1 ? entries[0]! : null;
    if (only === null || !only.folder) break;
    folders.push(only);
  }
  return { folders, deepest: folders[folders.length - 1]!, label: chainLabel(folders) };
}

/** The label of a row joining `folders`. */
export function chainLabel(folders: readonly ChainEntry[]): string {
  return folders.map((folder) => folder.name).join("/");
}
