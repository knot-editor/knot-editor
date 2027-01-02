// What `@knot/vcs` defines for version control backends. A backend imports this
// module from "@knot/vcs" and lists `@knot/vcs` in its manifest's `requires`.
// This module is pure schema code, so it imports only "knot/contract".
import { defineContract, s, type Infer } from "knot/contract";

/**
 * What a group offers on its rows. `command` is one of the backend's own
 * commands, run with `{ repository, group, path }` where `path` is the file,
 * the folder, or the repository root for a group header. A `multiple` action
 * takes several rows, of any group and repository: its command always receives
 * an array of those, which can hold both a folder and something inside it.
 */
const action = s.object({
  label: s.string(),
  icon: s.optional(s.string()),
  command: s.string(),
  on: s.array(s.enum(["group", "folder", "file"])),
  menuOnly: s.optional(s.boolean()),
  group: s.optional(s.string()),
  order: s.optional(s.number()),
  showOnHover: s.optional(s.boolean()),
  multiple: s.optional(s.boolean()),
  /** Marks the action that stages or unstages, which the Changes tree runs from its keys on the selected rows. */
  role: s.optional(s.enum(["stage", "unstage"])),
});

/**
 * What a backend adds to the hunk popup's toolbar for a hunk in one of the
 * states `on`. `command` is one of the backend's own commands, run in the
 * editor with `{ repository, file, line }`: the hunk's first current line, or
 * the line at a removal's boundary.
 */
const hunkAction = s.object({
  label: s.string(),
  icon: s.string(),
  command: s.string(),
  on: s.array(s.enum(["staged", "unstaged"])),
});

/**
 * A backend: its ID and the questions `@knot/vcs` asks it, each a function
 * that runs in the backend's package.
 */
const backend = s.object({
  id: s.string(),
  /** The repositories covering a root URI: one containing it and those nested below it, as root URIs. */
  repositories: s.callback(s.string(), s.array(s.string())),
  /** The root URI of the repository of a file URI, or null when it has none. */
  repositoryOf: s.callback(s.string(), s.nullable(s.string())),
  /**
   * The text of a file URI in a repository's baseline, or null when it has
   * none. `staged` is the text between the baseline and the working file,
   * such as Git's index entry; it is omitted when it equals `text` or the
   * backend has no such text.
   */
  baseline: s.callback(
    s.object({ repository: s.string(), file: s.string() }),
    s.nullable(s.object({ text: s.string(), staged: s.optional(s.string()) })),
  ),
  /**
   * Who last changed each line of a file URI's text in the baseline, or null
   * when it has no baseline or the backend cannot tell. `runs` cover the
   * lines that have a commit, in order, as 0-based lines with `end`
   * exclusive; `commit` is the `id` of one of `commits`, whose `date` is in
   * milliseconds since the epoch.
   */
  blame: s.callback(
    s.object({ repository: s.string(), file: s.string() }),
    s.nullable(
      s.object({
        runs: s.array(s.object({ start: s.number(), end: s.number(), commit: s.string() })),
        commits: s.array(
          s.object({
            id: s.string(),
            author: s.string(),
            email: s.string(),
            date: s.number(),
            summary: s.string(),
            message: s.string(),
          }),
        ),
      }),
    ),
  ),
  /**
   * A snapshot of the repository: `files` are those that differ from its
   * baseline, as file URIs (one it does not list is unchanged, ignored files
   * are never listed, and `renamed` is the new path); `groups` are the lists
   * the backend shows them in, in its order. A file can be in several groups.
   * `ref` is what is checked out, or null when the backend has nothing to
   * show; its `command` is one of the backend's own commands, which clicking
   * the ref item runs.
   */
  status: s.callback(
    s.string(),
    s.object({
      files: s.array(
        s.object({
          file: s.string(),
          status: s.enum(["added", "modified", "deleted", "renamed", "untracked", "conflicted"]),
        }),
      ),
      groups: s.array(
        s.object({
          id: s.string(),
          label: s.string(),
          files: s.array(s.string()),
          actions: s.array(action),
        }),
      ),
      ref: s.nullable(
        s.object({
          label: s.string(),
          tooltip: s.optional(s.string()),
          command: s.optional(s.object({ name: s.string(), arguments: s.optional(s.json()) })),
        }),
      ),
    }),
  ),
  /** Restores the path, a file or folder URI, to its baseline on disk, after confirming with the user. */
  discard: s.callback(s.object({ repository: s.string(), path: s.string() }), s.void()),
  /**
   * Writes `text`, the buffer's, as the path's staged text; the path is a
   * file URI. Answers false when the staged text already was `text`.
   */
  stage: s.callback(s.object({ repository: s.string(), path: s.string(), text: s.string() }), s.boolean()),
  /** Resets the path's staged text to its baseline. Answers false when nothing was staged. */
  unstage: s.callback(s.object({ repository: s.string(), path: s.string() }), s.boolean()),
  /** The toggles the commit panel offers for the repository, all off by default. */
  commitOptions: s.callback(
    s.string(),
    s.array(s.object({ id: s.string(), label: s.string(), tooltip: s.optional(s.string()) })),
  ),
  /** The message the options suggest, or null when they suggest none. */
  commitMessage: s.callback(s.object({ repository: s.string(), options: s.array(s.string()) }), s.nullable(s.string())),
  /**
   * Commits with the options on, asking the user for what it needs. Null means
   * the user cancelled; a failure rejects.
   */
  commit: s.callback(
    s.object({ repository: s.string(), message: s.string(), options: s.array(s.string()) }),
    s.nullable(s.object({ summary: s.string() })),
  ),
  /** The actions the hunk popup offers for a repository's hunks. */
  hunkActions: s.callback(s.string(), s.array(hunkAction)),
  /**
   * The repository's branches, remote branches, and tags, each with the commit
   * it names; `id` is unique among them and `name` is what to show. `head` is
   * the commit checked out, with the `id` of its branch or null when it is on
   * none, and is null before the first commit.
   */
  refs: s.callback(
    s.string(),
    s.object({
      head: s.nullable(s.object({ commit: s.string(), ref: s.nullable(s.string()) })),
      refs: s.array(
        s.object({
          id: s.string(),
          name: s.string(),
          kind: s.enum(["branch", "remote", "tag"]),
          commit: s.string(),
        }),
      ),
    }),
  ),
  /**
   * Up to `count` commits, newest first, reachable from `ref` (the `id` of a
   * ref, or of a commit) or, without one, from HEAD and every ref. They can be
   * limited to those that changed `file`, a file URI, followed across renames,
   * and to those whose message or author contains a text in any case. `date` is
   * in milliseconds since the epoch. With `file`, each commit has as its own
   * `file` the one it changed, under the name that has in the commit. A
   * backend may lose a rename when it follows a file without a `ref`.
   *
   * `cursor` is null at the end; else passing it with the same query gives the
   * next page, whatever was committed meanwhile. Wrong or equal commit dates
   * can list a parent before its child, and then a later page can repeat
   * commits of an earlier one. A failure rejects.
   */
  log: s.callback(
    s.object({
      repository: s.string(),
      ref: s.optional(s.string()),
      file: s.optional(s.string()),
      message: s.optional(s.string()),
      author: s.optional(s.string()),
      cursor: s.optional(s.string()),
      count: s.number(),
    }),
    s.object({
      commits: s.array(
        s.object({
          id: s.string(),
          parents: s.array(s.string()),
          author: s.string(),
          email: s.string(),
          date: s.number(),
          summary: s.string(),
          file: s.optional(s.string()),
        }),
      ),
      cursor: s.nullable(s.string()),
    }),
  ),
  /**
   * The full message of a commit, the `id` of its first parent, or null for a
   * root commit, and the files that differ from that parent's, or from nothing,
   * as file URIs. A renamed file has its new path as `file` and its old one as
   * `oldFile`. A failure rejects.
   */
  commitDetails: s.callback(
    s.object({ repository: s.string(), commit: s.string() }),
    s.object({
      message: s.string(),
      parent: s.nullable(s.string()),
      files: s.array(
        s.object({
          file: s.string(),
          status: s.enum(["added", "modified", "deleted", "renamed"]),
          oldFile: s.optional(s.string()),
        }),
      ),
    }),
  ),
  /** The text of a file URI in a commit, or null when the commit has no such file or it is binary. */
  textAt: s.callback(s.object({ repository: s.string(), commit: s.string(), file: s.string() }), s.nullable(s.string())),
});

export type Backend = Infer<typeof backend>;

/** Served by `@knot/vcs`, called by backends. */
export const vcs = defineContract("vcs", {
  /**
   * Registers a backend, in place of any registered with its ID. Disposing the
   * result withdraws it, which the host does when the backend's package stops.
   */
  register: s.fn(backend, s.disposable()),
  /**
   * The baselines and status of the repository, as a URI of its root, changed.
   * The repositories themselves are not looked up again.
   */
  changed: s.fn(s.object({ backend: s.string(), repository: s.string() }), s.void()),
  /**
   * Files in the repository's working tree changed, so its status may have;
   * its baselines did not.
   */
  statusChanged: s.fn(s.object({ backend: s.string(), repository: s.string() }), s.void()),
  /**
   * A repository of the backend may have appeared or gone, so the repositories
   * are found again. Finding them can be slow: call it only when that happened.
   */
  repositoriesChanged: s.fn(s.object({ backend: s.string() }), s.void()),
  /**
   * Appends to the Version Control output a command the user started: its
   * `command` line, the `output` of both its streams, and whether it `failed`.
   */
  log: s.fn(
    s.object({
      backend: s.string(),
      repository: s.string(),
      command: s.string(),
      output: s.string(),
      failed: s.boolean(),
    }),
    s.void(),
  ),
  /**
   * A debug line about `repository`, such as a watch batch arriving. It is
   * timestamped and appended to the output when the `vcs.debug` setting is on.
   */
  trace: s.fn(s.object({ backend: s.string(), repository: s.string(), message: s.string() }), s.void()),
  /**
   * Shows `label`, such as "Pushing…", on the repository's ref item and
   * Changes row while the backend runs an operation; null clears it.
   */
  busy: s.fn(
    s.object({ backend: s.string(), repository: s.string(), label: s.nullable(s.string()) }),
    s.void(),
  ),
  /** The IDs of the registered backends in the order they registered. */
  backends: s.fn(s.void(), s.array(s.string())),
});
