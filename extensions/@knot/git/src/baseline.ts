// The baseline of a file is its text in HEAD as the working tree would have
// it, which `cat-file --filters` produces: line-ending and other smudge
// filters apply, so a file compares cleanly with its checked-out form. A file
// the index holds but HEAD lacks has an empty baseline and shows as added. The
// staged text is the index entry's, read the same way.
import { git } from "./git.js";
import { headPath } from "./status.js";
import { relative } from "./uri.js";

/** Text with a NUL is binary, which has no baseline. */
function textOf(output: string): string | null {
  return output.includes("\0") ? null : output;
}

/** The index entry of `path` as the working tree would have it, or null when it has none or is binary. */
async function indexText(repository: string, path: string): Promise<string | null> {
  const index = await git(repository, ["cat-file", "--filters", `:${path}`]);
  return index !== null && index.exitCode === 0 ? textOf(index.stdout) : null;
}

/** The baseline of `file` in the HEAD of `repository` and its staged text, or null when it has no baseline. */
export async function baseline(repository: string, file: string): Promise<{ text: string; staged?: string } | null> {
  const path = relative(repository, file);
  if (path === null) return null;
  let head = await git(repository, ["cat-file", "--filters", `HEAD:${path}`]);
  if (head === null) return null;
  let mode = "";
  if (head.exitCode !== 0) {
    // Not in HEAD, or no HEAD yet: a file the index lacks too has no baseline.
    const entry = await git(repository, ["ls-files", "--stage", "--", path]);
    if (entry === null || entry.exitCode !== 0 || entry.stdout === "") return null;
    mode = entry.stdout.slice(0, 6);
    // A staged rename compares against the old path.
    const origin = await headPath(repository, path);
    if (origin !== path) head = (await git(repository, ["cat-file", "--filters", `HEAD:${origin}`])) ?? head;
  }
  const added = head.exitCode !== 0;
  if (added && !mode.startsWith("100")) return null;
  const text = added ? "" : textOf(head.stdout);
  if (text === null) return null;
  const staged = await indexText(repository, path);
  // An added file whose index entry is binary has no baseline either.
  if (added && staged === null) return null;
  return staged === null || staged === text ? { text } : { text, staged };
}
