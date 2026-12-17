// The Changes tool window and its commit panel: the tree of changes over a
// header naming the repository and its ref, a message editor, the backend's
// options as checkboxes, and a Commit button, for the repository the window's
// last chosen file or the header's dropdown picked (or its first). Each
// repository has one draft, a persisted buffer cleared by a commit.
import { buffers, commands, history, homeUri, icons, keymaps, platform, settings, windows, workbench } from "knot";
import type {
  CommandContext,
  CompositeGroup,
  Disposable,
  ExtensionBuffer,
  ViewRegistration,
  WindowInfo,
  WindowTarget,
} from "knot";
import { backendContract } from "./contract.js";
import { OUTPUT_VIEW, SHOW_OUTPUT, TOGGLE_OUTPUT } from "./output.js";
import { isGone, type Repository } from "./repositories.js";
import { VIEW_ID } from "./rows.js";
import { repositoryName } from "./ref.js";
import { keyOf } from "./status.js";

export const COMMIT = "vcs.commit";
const COMMIT_FROM_MESSAGE = "vcs.commit.fromMessage";
export const FOCUS_MESSAGE = "vcs.focusCommitMessage";
export const MESSAGE_HISTORY = "vcs.commitMessageHistory";
const MESSAGE_HISTORY_FROM_MESSAGE = "vcs.commitMessageHistory.fromMessage";
export const TOGGLE_OPTION = "vcs.commit.toggleOption";
export const CHOOSE_REPOSITORY = "vcs.commit.chooseRepository";

type Option = { readonly id: string; readonly label: string; readonly tooltip?: string };

/** What a repository's commit panel holds. */
type Draft = {
  readonly repository: Repository;
  readonly buffer: ExtensionBuffer;
  readonly available: readonly Option[];
  /** The ids of the options that are on. */
  options: string[];
  /** The message the options last suggested, which the buffer then holds. */
  suggestion: string | null;
  /** The user's text, kept while a suggestion replaces it. */
  saved: string;
  empty: boolean;
  /** Follows the buffer to notice when it empties or fills. */
  listener: Disposable | null;
};

export type PanelDeps = {
  /** The embedded Changes tree. */
  readonly tree: ViewRegistration;
  /** The repositories covering the roots of a window. */
  covering(roots: readonly string[]): Promise<Repository[]>;
  /** A backend whose contract no longer binds. */
  gone(backend: string): void;
  /** A repository's files changed, so its status must be read again. */
  changed(repository: Repository): void;
  /** The command that toggles the tree between folders and a list. */
  readonly toggleLayout: string;
  /** What the backend shows for a repository's checked-out ref, or null. */
  refLabel(repository: Repository): Promise<string | null>;
};

export type Panel = Disposable & {
  /** A file of the repository was chosen in the window's tree. */
  select(window: WindowTarget, repository: Repository): void;
  /** Lays every window out again. */
  render(): Promise<void>;
  /** The refs may have changed; lays the windows out again if a shown one did. */
  refreshRefs(): Promise<void>;
};

const isInvalidTarget = (error: unknown) => (error as { code?: string }).code === "InvalidTarget";

/** The notice's Show Output action. */
const showOutput = { title: "Show Output", command: { name: SHOW_OUTPUT } } as const;

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** A repository's folder as a path, with the home folder shown as `~`. */
function folderOf(root: string): string {
  const pathOf = (uri: string) => decodeURI(uri.replace(/\/+$/, "").replace(/^file:\/\//, ""));
  const folder = pathOf(root);
  if (homeUri === null) return folder;
  const home = pathOf(homeUri);
  if (folder === home) return "~";
  return folder.startsWith(`${home}/`) ? `~${folder.slice(home.length)}` : folder;
}

export async function createPanel(deps: PanelDeps): Promise<Panel> {
  const drafts = new Map<string, Promise<Draft>>();
  const chosen = new Map<WindowTarget, Repository>();
  /** The repositories whose commit is running. */
  const committing = new Set<string>();
  /** The ref label each window's header last showed, by repository key. */
  const refsShown = new Map<string, { repository: Repository; label: string | null }>();
  let view: ViewRegistration | null = null;
  let rendering: Promise<unknown> = Promise.resolve();

  const textOf = async (buffer: ExtensionBuffer) => (await buffer.snapshot()).text;

  async function replaceText(draft: Draft, text: string) {
    const { range, revision } = await draft.buffer.snapshot();
    await draft.buffer.applyEdits([{ range, text }], { ifRevision: revision });
  }

  function draftOf(repository: Repository): Promise<Draft> {
    const key = keyOf(repository);
    let draft = drafts.get(key);
    if (draft === undefined) {
      draft = (async () => {
        const client = await backendContract(repository.backend).client();
        const available = await client.commitOptions(repository.root);
        const buffer = await buffers.create({ persist: `commit:${key}` });
        const created: Draft = {
          repository,
          buffer,
          available,
          options: [],
          suggestion: null,
          saved: "",
          empty: (await textOf(buffer)).trim() === "",
          listener: null,
        };
        created.listener = await buffer.onDidChange(async () => {
          const empty = (await textOf(buffer)).trim() === "";
          if (empty === created.empty) return;
          created.empty = empty;
          await render();
        });
        return created;
      })();
      drafts.set(key, draft);
      draft.catch(() => drafts.delete(key));
    }
    return draft;
  }

  /** The repository a window's panel commits, or null when it has none. */
  async function targetOf(window: WindowInfo): Promise<Repository | null> {
    const repositories = await deps.covering(window.workspace.roots.map((root) => root.uri));
    const wanted = chosen.get(window.target);
    return repositories.find((one) => wanted !== undefined && keyOf(one) === keyOf(wanted)) ?? repositories[0] ?? null;
  }

  /** The repository's earlier messages, newest first, kept by the host. */
  const historyOf = (repository: Repository) => `commit-messages:${keyOf(repository)}`;

  const messageKey = (repository: Repository) => `message:${keyOf(repository)}`;

  const labelOf = (repository: Repository) => deps.refLabel(repository).catch(() => null);

  /** A repository's ref label, remembered so a change to it lays the panel out again. */
  async function shownLabelOf(repository: Repository) {
    const label = await labelOf(repository);
    refsShown.set(keyOf(repository), { repository, label });
    return label;
  }

  /** A repository as a choice of the header's dropdown or the picker. */
  async function choiceOf(repository: Repository, current: Repository) {
    const description = await shownLabelOf(repository);
    return {
      id: keyOf(repository),
      label: repositoryName(repository.root),
      ...(description === null ? {} : { description }),
      detail: folderOf(repository.root),
      ...(keyOf(current) === keyOf(repository) ? { selected: true } : {}),
    };
  }

  /** "Commit to name on ref", a button for the message history, disabled while it
   * is empty, and a dropdown of `repositories` when there are several. */
  async function headerOf(repository: Repository, repositories: readonly Repository[]) {
    const label = await shownLabelOf(repository);
    const earlier = await history.recent(historyOf(repository));
    const strong = { color: "text", fontWeight: 700 } as const;
    const several = repositories.length > 1;
    const options = several ? await Promise.all(repositories.map((one) => choiceOf(one, repository))) : [];
    return {
      type: "controls",
      items: [
        {
          type: "label" as const,
          text: [
            { text: "Commit to " },
            { text: repositoryName(repository.root), ...strong, ...(several ? { command: CHOOSE_REPOSITORY, options } : {}) },
            ...(label === null ? [] : [{ text: " on " }, { text: label, color: "text" }]),
          ],
        },
        {
          type: "button" as const,
          label: "Commit Message History…",
          icon: "vcs.commit.history",
          disabled: earlier.length === 0,
          command: MESSAGE_HISTORY,
        },
        ...(several
          ? [
              {
                type: "dropdown" as const,
                label: "Choose Repository",
                icon: "vcs.commit.repository",
                command: CHOOSE_REPOSITORY,
                options,
              },
            ]
          : []),
      ],
    } as const;
  }

  async function layoutOf(window: WindowInfo): Promise<CompositeGroup> {
    const tree = { type: "tree", key: "changes", view: deps.tree } as const;
    const repository = await targetOf(window);
    if (repository === null) return { type: "column", children: [tree] };
    const draft = await draftOf(repository);
    const repositories = await deps.covering(window.workspace.roots.map((root) => root.uri));
    const key = keyOf(repository);
    return {
      type: "column",
      children: [
        tree,
        {
          type: "column",
          size: "fit",
          dividers: false,
          children: [
            await headerOf(repository, repositories),
            {
              type: "editor",
              key: messageKey(repository),
              buffer: draft.buffer,
              placeholder: `Commit message (${platform === "macos" ? "⌘" : "Ctrl+"}⏎ to commit)`,
              size: { pixels: 96 },
              resize: "commit-message",
              focused: true,
              frame: true,
            },
            {
              type: "controls",
              items: [
                ...draft.available.map((option) => ({
                  type: "checkbox" as const,
                  label: option.label,
                  checked: draft.options.includes(option.id),
                  command: TOGGLE_OPTION,
                  arguments: { backend: repository.backend, repository: repository.root, option: option.id },
                  ...(option.tooltip === undefined ? {} : { tooltip: option.tooltip }),
                })),
                {
                  type: "button" as const,
                  label: committing.has(key) ? "Committing…" : "Commit",
                  primary: true,
                  disabled: committing.has(key) || (draft.empty && !draft.options.includes("amend")),
                  command: COMMIT,
                },
              ],
            },
          ],
        },
      ],
    };
  }

  const toolbar = [
    { label: "Toggle Tree and List", icon: "vcs.changes.layout", command: deps.toggleLayout },
    { label: "Toggle Version Control Output", icon: "vcs.output", command: TOGGLE_OUTPUT, toggled: { view: OUTPUT_VIEW } },
  ];

  async function renderNow() {
    if (view === null) return;
    refsShown.clear();
    for (const window of await windows.list()) {
      try {
        await view.update({ layout: await layoutOf(window), toolbar }, { window: window.target });
      } catch (error) {
        if (!isInvalidTarget(error) && (error as { code?: string }).code !== "ViewNotFound") throw error;
      }
    }
    for (const known of [...chosen.keys()]) {
      if ((await windows.get(known).catch(() => null)) === null) chosen.delete(known);
    }
  }

  /** Renders one after another, so an update never overtakes an earlier one. */
  function render(): Promise<void> {
    const run = rendering.then(() => renderNow());
    rendering = run.catch(() => {});
    return run;
  }

  async function windowOf(context: CommandContext) {
    const window = await windows.get(context.target.windowTarget);
    if (window === null) commands.unavailable();
    return window;
  }

  async function toggleOption({ arguments: args }: CommandContext) {
    const { backend, repository, option } = (args ?? {}) as Partial<Record<string, string>>;
    if (backend === undefined || repository === undefined || option === undefined) commands.unavailable();
    const draft = await draftOf({ backend, root: repository });
    draft.options = draft.options.includes(option) ? draft.options.filter((id) => id !== option) : [...draft.options, option];
    try {
      const suggested = await (await backendContract(backend).client()).commitMessage({
        repository,
        options: draft.options,
      });
      if (suggested !== draft.suggestion) {
        if (suggested !== null) {
          if (draft.suggestion === null) draft.saved = await textOf(draft.buffer);
          await replaceText(draft, suggested);
        } else {
          await replaceText(draft, draft.saved);
        }
        draft.suggestion = suggested;
      }
    } catch (error) {
      if (isGone(error)) deps.gone(backend);
      else throw error;
    }
    await render();
  }

  async function commit(context: CommandContext) {
    const window = await windowOf(context);
    const repository = await targetOf(window);
    if (repository === null) commands.unavailable();
    const draft = await draftOf(repository);
    const amending = draft.options.includes("amend");
    const text = await textOf(draft.buffer);
    const notice = (options: { message: string; severity?: "error" }) =>
      workbench.showNotice({ title: "Version Control", target: window.target, actions: [showOutput], ...options });
    if (text.trim() === "" && !amending) {
      await workbench.showMessage("Enter a commit message.", { target: window.target });
      return;
    }
    if ((await commands.invoke("file.save-all")).kind !== "completed") {
      await notice({ message: "Commit failed: saving the modified files failed.", severity: "error" });
      return;
    }
    let result: { summary: string } | null;
    let failure: unknown = null;
    const key = keyOf(repository);
    committing.add(key);
    void render().catch(() => {});
    try {
      result = await (await backendContract(repository.backend).client()).commit({
        repository: repository.root,
        message: text,
        options: draft.options,
      });
    } catch (error) {
      result = null;
      failure = error;
    }
    committing.delete(key);
    if (result === null) {
      await render();
      if (failure === null) return;
      if (isGone(failure)) deps.gone(repository.backend);
      await notice({ message: `Commit failed: ${message(failure)}`, severity: "error" });
      return;
    }
    draft.options = [];
    draft.suggestion = null;
    draft.saved = "";
    await replaceText(draft, "");
    await draft.buffer.clearPersisted();
    draft.empty = true;
    if (text.trim() !== "") await history.record(historyOf(repository), text.trimEnd());
    deps.changed(repository);
    await render();
    await workbench.showMessage(`Committed ${result.summary}`, { target: window.target });
  }

  /** Picks the repository the window's panel commits, among those covering
   * it: the header dropdown's `choice`, else one from a picker. */
  async function chooseRepository(context: CommandContext) {
    const window = await windowOf(context);
    const repositories = await deps.covering(window.workspace.roots.map((root) => root.uri));
    const current = await targetOf(window);
    if (repositories.length < 2 || current === null) commands.unavailable();
    let choice = (context.arguments as { choice?: unknown } | null)?.choice;
    if (typeof choice !== "string") {
      const items = await Promise.all(repositories.map((one) => choiceOf(one, current)));
      const picked = await workbench.showPicker({ title: "Commit to Repository", items });
      if (picked.kind !== "selected") return;
      choice = picked.id;
    }
    const repository = repositories.find((one) => keyOf(one) === choice);
    if (repository !== undefined) select(window.target, repository);
  }

  function select(window: WindowTarget, repository: Repository) {
    const previous = chosen.get(window);
    chosen.set(window, repository);
    if (previous === undefined || keyOf(previous) !== keyOf(repository)) void render().catch(() => {});
  }

  /** Cmd+Enter is bound in every editor; only the panel's own message commits. */
  async function commitFromMessage(context: CommandContext) {
    if (context.target.tool !== VIEW_ID) commands.unavailable();
    await commit(context);
  }

  async function pickMessage(context: CommandContext) {
    const repository = await targetOf(await windowOf(context));
    if (repository === null) commands.unavailable();
    const earlier = await history.recent(historyOf(repository));
    if (earlier.length === 0) {
      await workbench.showMessage("No earlier commit messages.");
      return;
    }
    const picked = await workbench.showPicker({
      title: "Commit Message History",
      items: earlier.map((text) => {
        const [subject = "", ...rest] = text.split("\n");
        return { id: text, label: subject, ...(rest.some((line) => line.trim() !== "") ? { description: "…" } : {}) };
      }),
    });
    if (picked.kind !== "selected") return;
    await replaceText(await draftOf(repository), picked.id);
  }

  /** Ctrl+M is bound in every editor; only the panel's own message recalls. */
  async function pickMessageFromMessage(context: CommandContext) {
    if (context.target.tool !== VIEW_ID) commands.unavailable();
    await pickMessage(context);
  }

  async function focusMessage(context: CommandContext) {
    const repository = await targetOf(await windowOf(context));
    await view!.focus(
      context.target.windowTarget,
      repository === null ? undefined : { member: messageKey(repository) },
    );
  }

  await icons.define("vcs.changes.layout", { lucide: "list-tree" });
  await icons.define("vcs.commit.repository", { lucide: "chevrons-up-down" });
  await icons.define("vcs.commit.history", { lucide: "rotate-ccw-clock" });
  await icons.define(`tool.${VIEW_ID}`, { lucide: "git-pull-request-arrow" });
  view = await workbench.registerView({
    id: VIEW_ID,
    title: "Changes",
    content: { kind: "layout" },
    placement: { location: "leftTop", order: 1 },
  });
  await settings.set("editor.gutter", false, { view: VIEW_ID });
  await settings.set("editor.rulers", [72], { view: VIEW_ID });
  const registrations: Disposable[] = [
    view,
    await commands.register(COMMIT, commit, {
      title: "Commit",
      description: "Commit the staged changes with the message of the Changes panel.",
      when: ["!git.busy"],
    }),
    await commands.register(COMMIT_FROM_MESSAGE, commitFromMessage, { palette: false, when: ["!git.busy"] }),
    await commands.register(FOCUS_MESSAGE, focusMessage, {
      title: "Focus Commit Message",
      description: "Show the Changes panel and move to its commit message.",
    }),
    await commands.register(MESSAGE_HISTORY, pickMessage, {
      title: "Commit Message History…",
      description: "Replace the commit message with an earlier one of the repository.",
    }),
    await commands.register(MESSAGE_HISTORY_FROM_MESSAGE, pickMessageFromMessage, { palette: false }),
    await commands.register(TOGGLE_OPTION, toggleOption, { palette: false }),
    await commands.register(CHOOSE_REPOSITORY, chooseRepository, {
      title: "Choose Commit Repository…",
      description: "Pick which of the window's repositories the Changes panel commits to.",
    }),
  ];
  const mod = platform === "macos" ? "cmd" : "ctrl";
  keymaps.bind(`${mod}-alt-c`, FOCUS_MESSAGE);
  keymaps.bind("ctrl-m", MESSAGE_HISTORY_FROM_MESSAGE, { view: "editor" });
  keymaps.bind(`${mod}-enter`, COMMIT_FROM_MESSAGE, { view: "editor" });

  return {
    select,
    render,
    async refreshRefs() {
      for (const shown of [...refsShown.values()]) {
        if ((await labelOf(shown.repository)) !== shown.label) return render();
      }
    },
    async [Symbol.asyncDispose]() {
      for (const registration of registrations.reverse()) await registration[Symbol.asyncDispose]().catch(() => {});
      for (const draft of drafts.values()) {
        const ready = await draft.catch(() => null);
        await ready?.listener?.[Symbol.asyncDispose]().catch(() => {});
        await Promise.resolve(ready?.buffer[Symbol.asyncDispose]()).catch(() => {});
      }
    },
  };
}
