// What is checked out: the branch name, or the short commit ID when HEAD is
// detached, with how far the branch is ahead of and behind its upstream. A
// branch with no commit yet still has a name.
import { git } from "./git.js";

export type Ref = {
  readonly label: string;
  readonly tooltip?: string;
  readonly command: { readonly name: string; readonly arguments: { readonly repository: string } };
};

/** The commits HEAD is ahead of and behind its upstream, or null when it has none. */
async function divergence(repository: string): Promise<{ ahead: number; behind: number; upstream: string } | null> {
  const counts = await git(repository, ["rev-list", "--left-right", "--count", "@{u}...HEAD"]);
  if (counts?.exitCode !== 0) return null;
  const [behind = 0, ahead = 0] = counts.stdout.trim().split(/\s+/).map(Number);
  if (ahead === 0 && behind === 0) return null;
  const name = await git(repository, ["rev-parse", "--abbrev-ref", "@{u}"]);
  return { ahead, behind, upstream: name?.exitCode === 0 ? name.stdout.trim() : "its upstream" };
}

/** The ref of `repository`, or null when it has none to show. */
export async function ref(repository: string): Promise<Ref | null> {
  const command = { name: "git.menu", arguments: { repository } };
  const branch = await git(repository, ["symbolic-ref", "--short", "-q", "HEAD"]);
  const name = branch?.exitCode === 0 ? branch.stdout.trim() : "";
  if (name !== "") {
    const far = await divergence(repository);
    if (far === null) return { label: name, tooltip: `Branch ${name}`, command };
    const arrows = [far.ahead > 0 ? `↑${far.ahead}` : "", far.behind > 0 ? `↓${far.behind}` : ""];
    const counts = [far.ahead > 0 ? `${far.ahead} ahead` : "", far.behind > 0 ? `${far.behind} behind` : ""];
    return {
      label: `${name} ${arrows.filter(Boolean).join(" ")}`,
      tooltip: `Branch ${name}, ${counts.filter(Boolean).join(", ")} of ${far.upstream}`,
      command,
    };
  }
  const commit = await git(repository, ["rev-parse", "--short", "HEAD"]);
  const id = commit?.exitCode === 0 ? commit.stdout.trim() : "";
  return id === "" ? null : { label: id, tooltip: `Detached at ${id}`, command };
}
