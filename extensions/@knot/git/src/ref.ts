// What is checked out: the branch name, or the short commit ID when HEAD is
// detached, with how far the branch is ahead of and behind its upstream. A
// branch with no commit yet still has a name.
import { git } from "./git.js";

export type Ref = {
  readonly label: string;
  readonly tooltip?: string;
  readonly command: { readonly name: string; readonly arguments: { readonly repository: string } };
};

/** What HEAD is: a branch `name`, else the commit `id`, and how far it is from its `upstream`. */
type Head = { name: string; id: string; upstream: string; ahead: number; behind: number };

/** The ref showing `head`, or null when HEAD is neither a branch nor a commit. */
function describe(repository: string, { name, id, upstream, ahead, behind }: Head): Ref | null {
  const command = { name: "git.menu", arguments: { repository } };
  if (name === "") return id === "" ? null : { label: id, tooltip: `Detached at ${id}`, command };
  if (ahead === 0 && behind === 0) return { label: name, tooltip: `Branch ${name}`, command };
  const arrows = [ahead > 0 ? `↑${ahead}` : "", behind > 0 ? `↓${behind}` : ""];
  const counts = [ahead > 0 ? `${ahead} ahead` : "", behind > 0 ? `${behind} behind` : ""];
  return {
    label: `${name} ${arrows.filter(Boolean).join(" ")}`,
    tooltip: `Branch ${name}, ${counts.filter(Boolean).join(", ")} of ${upstream || "its upstream"}`,
    command,
  };
}

/**
 * The ref of `repository` from the `# branch.*` headers of
 * `git status --porcelain=v2 -z --branch` output, or null when it has none.
 */
export function refIn(repository: string, output: string): Ref | null {
  const head: Head = { name: "", id: "", upstream: "", ahead: 0, behind: 0 };
  for (const entry of output.split("\0")) {
    if (!entry.startsWith("# branch.")) break;
    const [key = "", ...rest] = entry.slice("# branch.".length).split(" ");
    const value = rest.join(" ");
    if (key === "head" && value !== "(detached)") head.name = value;
    else if (key === "oid" && value !== "(initial)") head.id = value.slice(0, 7);
    else if (key === "upstream") head.upstream = value;
    else if (key === "ab") {
      head.ahead = Math.abs(Number(rest[0] ?? 0)) || 0;
      head.behind = Math.abs(Number(rest[1] ?? 0)) || 0;
    }
  }
  return describe(repository, head);
}

/** The ref of `repository`, or null when it has none to show, without scanning the working tree. */
export async function ref(repository: string): Promise<Ref | null> {
  const head: Head = { name: "", id: "", upstream: "", ahead: 0, behind: 0 };
  const branch = await git(repository, ["symbolic-ref", "--short", "-q", "HEAD"]);
  head.name = branch?.exitCode === 0 ? branch.stdout.trim() : "";
  if (head.name !== "") {
    const counts = await git(repository, ["rev-list", "--left-right", "--count", "@{u}...HEAD"]);
    if (counts?.exitCode === 0) [head.behind = 0, head.ahead = 0] = counts.stdout.trim().split(/\s+/).map(Number);
    if (head.ahead > 0 || head.behind > 0) {
      const upstream = await git(repository, ["rev-parse", "--abbrev-ref", "@{u}"]);
      if (upstream?.exitCode === 0) head.upstream = upstream.stdout.trim();
    }
  } else {
    const commit = await git(repository, ["rev-parse", "--short", "HEAD"]);
    head.id = commit?.exitCode === 0 ? commit.stdout.trim() : "";
  }
  return describe(repository, head);
}
