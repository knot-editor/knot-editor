// What the commit panel shows for a repository: a header naming it and its
// ref, a message editor, the backend's options as checkboxes, and a Commit
// button.
import type { CompositeGroup, ExtensionBuffer } from "knot";
import { keyOf, repositoryName, type Repository } from "./repositories.js";

export const COMMIT = "vcs.commit";
export const MESSAGE_HISTORY = "vcs.commitMessageHistory";
export const TOGGLE_OPTION = "vcs.commit.toggleOption";
export const CHOOSE_REPOSITORY = "vcs.commit.chooseRepository";

export type Option = { readonly id: string; readonly label: string; readonly tooltip?: string };

export type PanelState = {
  readonly repository: Repository;
  /** The label of its ref, or null. */
  readonly label: string | null;
  /** The window's repositories as `choiceOf` gives them; one is no choice. */
  readonly choices: readonly Choice[];
  /** It has earlier messages. */
  readonly history: boolean;
  /** Holds the message. */
  readonly buffer: ExtensionBuffer;
  /** The message is blank. */
  readonly empty: boolean;
  readonly available: readonly Option[];
  /** The IDs of the options that are on. */
  readonly options: readonly string[];
  readonly committing: boolean;
  /** The modifier of the key that commits, as the placeholder shows it. */
  readonly modifier: string;
};

export const messageKey = (repository: Repository) => `message:${keyOf(repository)}`;

/** A repository's folder as a path, with the folder `home` shown as `~`. */
export function folderOf(root: string, home: string | null): string {
  const pathOf = (uri: string) => decodeURI(uri.replace(/\/+$/, "").replace(/^file:\/\//, ""));
  const folder = pathOf(root);
  if (home === null) return folder;
  const top = pathOf(home);
  if (folder === top) return "~";
  return folder.startsWith(`${top}/`) ? `~${folder.slice(top.length)}` : folder;
}

/** A repository with the ref `label` as a choice of the header's dropdown or the picker. */
export function choiceOf(repository: Repository, label: string | null, current: Repository, home: string | null) {
  return {
    id: keyOf(repository),
    label: repositoryName(repository.root),
    ...(label === null ? {} : { description: label }),
    detail: folderOf(repository.root, home),
    ...(keyOf(current) === keyOf(repository) ? { selected: true } : {}),
  };
}

export type Choice = ReturnType<typeof choiceOf>;

/** "Commit to name on ref", a button for the message history, disabled while it
 * is empty, and a dropdown of the repositories when there are several. */
function headerOf({ repository, label, choices, history }: PanelState) {
  const strong = { color: "text", fontWeight: 700 } as const;
  const several = choices.length > 1;
  return {
    type: "controls",
    items: [
      {
        type: "label" as const,
        text: [
          { text: "Commit to " },
          { text: repositoryName(repository.root), ...strong, ...(several ? { command: CHOOSE_REPOSITORY, options: choices } : {}) },
          ...(label === null ? [] : [{ text: " on " }, { text: label, color: "text" }]),
        ],
      },
      {
        type: "button" as const,
        label: "Commit Message History…",
        icon: "vcs.commit.history",
        disabled: !history,
        command: MESSAGE_HISTORY,
      },
      ...(several
        ? [
            {
              type: "dropdown" as const,
              label: "Choose Repository",
              icon: "vcs.commit.repository",
              command: CHOOSE_REPOSITORY,
              options: choices,
            },
          ]
        : []),
    ],
  } as const;
}

/** The part of the Changes tool window under its tree. */
export function commitArea(state: PanelState): CompositeGroup {
  const { repository, buffer, empty, available, options, committing, modifier } = state;
  return {
    type: "column",
    size: "fit",
    dividers: false,
    children: [
      headerOf(state),
      {
        type: "editor",
        key: messageKey(repository),
        buffer,
        placeholder: `Commit message (${modifier}⏎ to commit)`,
        size: { pixels: 96 },
        resize: "commit-message",
        focused: true,
        frame: true,
      },
      {
        type: "controls",
        items: [
          ...available.map((option) => ({
            type: "checkbox" as const,
            label: option.label,
            checked: options.includes(option.id),
            command: TOGGLE_OPTION,
            arguments: { backend: repository.backend, repository: repository.root, option: option.id },
            ...(option.tooltip === undefined ? {} : { tooltip: option.tooltip }),
          })),
          {
            type: "button" as const,
            label: committing ? "Committing…" : "Commit",
            primary: true,
            disabled: committing || (empty && !options.includes("amend")),
            command: COMMIT,
          },
        ],
      },
    ],
  };
}
