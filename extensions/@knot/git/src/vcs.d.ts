// The part of `@knot/vcs`'s contracts the Git backend uses. A bundled package
// compiles alone, so it cannot import the provider's TypeScript source for its
// types; this declaration restates the shapes the provider's schemas check on
// every call (see vcs/src/contract.ts).
declare module "@knot/vcs" {
  import type { Disposable } from "knot";
  import type { Contract, ContractCallback as Callback, FnSchema } from "knot/contract";

  /** A backend, whose functions `@knot/vcs` calls. */
  type Backend = {
    id: string;
    repositories: Callback<string, readonly string[]>;
    repositoryOf: Callback<string, string | null>;
    baseline: Callback<{ repository: string; file: string }, { text: string; staged?: string } | null>;
    blame: Callback<
      { repository: string; file: string },
      {
        runs: readonly { start: number; end: number; commit: string }[];
        commits: readonly {
          id: string;
          author: string;
          email: string;
          date: number;
          summary: string;
          message: string;
        }[];
      } | null
    >;
    status: Callback<
      string,
      {
        readonly files: readonly {
          file: string;
          status: "added" | "modified" | "deleted" | "renamed" | "untracked" | "conflicted";
        }[];
        readonly groups: readonly {
          id: string;
          label: string;
          files: readonly string[];
          actions: readonly {
            label: string;
            icon?: string;
            command: string;
            on: readonly ("group" | "folder" | "file")[];
            menuOnly?: boolean;
            group?: string;
            order?: number;
            showOnHover?: boolean;
            multiple?: boolean;
            role?: "stage" | "unstage";
          }[];
        }[];
        readonly ref: {
          label: string;
          tooltip?: string;
          command?: { name: string; arguments?: import("knot").JsonValue };
        } | null;
      }
    >;
    discard: Callback<{ repository: string; path: string }, void>;
    stage: Callback<{ repository: string; path: string; text: string }, boolean>;
    unstage: Callback<{ repository: string; path: string }, boolean>;
    commitOptions: Callback<string, readonly { id: string; label: string; tooltip?: string }[]>;
    commitMessage: Callback<{ repository: string; options: readonly string[] }, string | null>;
    commit: Callback<
      { repository: string; message: string; options: readonly string[] },
      { summary: string } | null
    >;
    hunkActions: Callback<
      string,
      readonly { label: string; icon: string; command: string; on: readonly ("staged" | "unstaged")[] }[]
    >;
    refs: Callback<
      string,
      {
        head: { commit: string; ref: string | null } | null;
        refs: readonly { id: string; name: string; kind: "branch" | "remote" | "tag"; commit: string }[];
      }
    >;
    log: Callback<
      {
        repository: string;
        ref?: string;
        file?: string;
        message?: string;
        author?: string;
        cursor?: string;
        count: number;
      },
      {
        commits: readonly {
          id: string;
          parents: readonly string[];
          author: string;
          email: string;
          date: number;
          summary: string;
          file?: string;
        }[];
        cursor: string | null;
      }
    >;
    commitDetails: Callback<
      { repository: string; commit: string },
      {
        message: string;
        parent: string | null;
        files: readonly { file: string; status: "added" | "modified" | "deleted" | "renamed"; oldFile?: string }[];
      }
    >;
    textAt: Callback<{ repository: string; commit: string; file: string }, string | null>;
  };

  export const vcs: Contract<{
    register: FnSchema<Backend, Disposable>;
    changed: FnSchema<{ backend: string; repository: string }, void>;
    statusChanged: FnSchema<{ backend: string; repository: string }, void>;
    repositoriesChanged: FnSchema<{ backend: string }, void>;
    log: FnSchema<{ backend: string; repository: string; command: string; output: string; failed: boolean }, void>;
    trace: FnSchema<{ backend: string; repository: string; message: string }, void>;
    busy: FnSchema<{ backend: string; repository: string; label: string | null }, void>;
  }>;
}
