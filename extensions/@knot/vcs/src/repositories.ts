// Finding the repository of a file across every registered backend. A backend
// is asked for the repositories covering each window root; a file under none
// of them is looked up from its own directory. The deepest repository root
// that contains the file wins, and the backend registered first wins a tie.
import { errorCode } from "knot";
import type { Backend } from "./contract.js";

/** The repository a file belongs to, and the backend that owns it. */
export type Repository = { readonly backend: string; readonly root: string };

/** Identifies a repository; its root may be spelled with or without a trailing slash. */
export const keyOf = (repository: Repository) => `${repository.backend}\0${repository.root.replace(/\/+$/, "")}`;

/** The folder name of a repository root URI. */
export function repositoryName(root: string): string {
  const trimmed = root.replace(/\/+$/, "");
  return decodeURIComponent(trimmed.slice(trimmed.lastIndexOf("/") + 1));
}

/** Whether `file` is `root` or lies below it, at a path boundary. */
export function contains(root: string, file: string): boolean {
  const base = root.endsWith("/") ? root : `${root}/`;
  return file === root || file.startsWith(base);
}

/** The directory of a file URI, as a URI. */
export function directoryOf(file: string): string {
  const cut = file.lastIndexOf("/");
  return cut <= 0 ? file : file.slice(0, cut);
}

/** What asking a backend that is not registered throws. */
export class BackendGone extends Error {
  readonly code = "ContractNotFound";
  constructor(id: string) {
    super(`The version control backend ${id} is gone.`);
  }
}

/** Whether a backend was not registered, or stopped before it answered. */
export function isContractNotFound(error: unknown): boolean {
  return errorCode(error) === "ContractNotFound";
}

export type Discovery = {
  /** Every repository covering one of the window roots. */
  covering(roots: readonly string[]): Promise<Repository[]>;
  /** The repository of `file` given the window roots, or null. */
  find(file: string, roots: readonly string[]): Promise<Repository | null>;
  /** Forgets what a backend answered, or every backend's answers. */
  invalidate(backend?: string): void;
};

/** `backends` lists the registered backends in registration order. */
export function createDiscovery(backends: () => readonly Backend[]): Discovery {
  const covering = new Map<string, Promise<string[]>>();
  const nearest = new Map<string, Promise<string | null>>();

  /** Answers of one call, cached on success; a failed backend yields `fallback`. */
  async function ask<T>(
    cache: Map<string, Promise<T>>,
    key: string,
    call: () => Promise<T>,
    fallback: T,
  ): Promise<T> {
    let answer = cache.get(key);
    if (answer === undefined) {
      answer = call();
      cache.set(key, answer);
    }
    try {
      return await answer;
    } catch {
      cache.delete(key);
      return fallback;
    }
  }

  /** Every repository covering one of `roots`, once each, in backend registration order. */
  async function coveringAll(roots: readonly string[]): Promise<Repository[]> {
    const found: Repository[] = [];
    for (const backend of backends()) {
      for (const root of roots) {
        const repositories = await ask(
          covering,
          `${backend.id}\0${root}`,
          async () => backend.repositories(root),
          [],
        );
        for (const repository of repositories) {
          if (!found.some((known) => known.backend === backend.id && known.root === repository)) {
            found.push({ backend: backend.id, root: repository });
          }
        }
      }
    }
    return found;
  }

  return {
    covering: coveringAll,
    async find(file, roots) {
      const found = (await coveringAll(roots)).filter((repository) => contains(repository.root, file));
      if (found.length === 0) {
        const directory = directoryOf(file);
        for (const backend of backends()) {
          const repository = await ask(
            nearest,
            `${backend.id}\0${directory}`,
            async () => backend.repositoryOf(directory),
            null,
          );
          if (repository !== null && contains(repository, file)) found.push({ backend: backend.id, root: repository });
        }
      }
      let best: Repository | null = null;
      for (const candidate of found) {
        if (best === null || candidate.root.length > best.root.length) best = candidate;
      }
      return best;
    },
    invalidate(backend) {
      for (const cache of [covering, nearest] as Map<string, unknown>[]) {
        for (const key of [...cache.keys()]) {
          if (backend === undefined || key.startsWith(`${backend}\0`)) cache.delete(key);
        }
      }
    },
  };
}
