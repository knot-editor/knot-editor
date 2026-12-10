// The Recent Files section of the welcome surface: the files of the window's
// roots that were active last, each opening in the window.
import { recentIn } from "./recent.js";

export const SECTION = "recent-files";
export const TITLE = "Recent Files";
/** The command a row runs, with `{ uri }`. */
export const OPEN_FILE = "workspace.open-file";

/** At most `limit` rows for a window with these `roots`: the file's name, and its folder below the root. */
export async function welcomeRows(roots: readonly string[], limit: number) {
  const recent = (await recentIn(roots, null)).slice(0, limit);
  return recent.map((file) => {
    const cut = file.path.lastIndexOf("/");
    return {
      label: file.path.slice(cut + 1),
      detail: cut < 0 ? null : file.path.slice(0, cut),
      icon: { file: file.path.slice(cut + 1) },
      command: OPEN_FILE,
      arguments: { uri: file.uri },
    };
  });
}
