// A backend for the tests, registered with the running `@knot/vcs`.
import type { Disposable } from "knot";
import { type Backend, vcs } from "../src/contract.js";

/** Registers the backend `id`, which has nothing to say but what `methods` answer; returns what withdraws it. */
export async function register(id: string, methods: Partial<Omit<Backend, "id">> = {}): Promise<Disposable> {
  return (await vcs.client()).register({
    id,
    repositories: () => [],
    repositoryOf: () => null,
    baseline: () => null,
    blame: () => null,
    status: () => ({ files: [], groups: [], ref: null }),
    discard: () => {},
    stage: () => true,
    unstage: () => true,
    commitOptions: () => [],
    commitMessage: () => null,
    commit: () => null,
    hunkActions: () => [],
    refs: () => ({ head: null, refs: [] }),
    log: () => ({ commits: [], cursor: null }),
    commitDetails: () => ({ message: "", parent: null, files: [] }),
    textAt: () => null,
    ...methods,
  });
}
