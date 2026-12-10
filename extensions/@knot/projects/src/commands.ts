import { commands, documents, files, keymaps, platform, settings, storage, windows, workbench, workspaces } from "knot";
import type { CommandContext, CommandOptions, WindowTarget } from "knot";
import { adopt } from "./adopt.js";
import { syncBindings } from "./bindings.js";
import { repositoryRoot, windowWithRoot } from "./inference.js";
import { documentsById, isReusable, selectedDocument } from "./layout.js";
import { ACTIONS, OPEN_FOLDER, SECTIONS, colorRows, projectRows } from "./picker.js";
import {
  displayName,
  projectById,
  recolored,
  renamed,
  rootsLabel,
  withoutProject,
  type Project,
} from "./registry.js";
import { OPEN_IN_NEW_WINDOW } from "./prune.js";
import { describe, report } from "./report.js";
import { capturesOf, sessionKey } from "./session.js";
import { commit, exclusive, refreshWidget, release, reload, type ProjectsState } from "./state.js";
import { switchTo } from "./switch.js";

/** A typed name, or null when it is blank or just the inferred name. */
function explicitName(typed: string, inferred: string | null) {
  const name = typed.trim();
  return name.length === 0 || name === inferred ? null : name;
}

export async function registerCommands(state: ProjectsState) {
  // A command cancelled while it waits for its turn does nothing.
  const inTurn = (handler: (context: CommandContext) => unknown) => (context: CommandContext) =>
    exclusive(state, async () => {
      if (!context.signal.aborted) await handler(context);
    });
  const serial = {
    register: (name: string, handler: (context: CommandContext) => unknown, options?: CommandOptions) =>
      commands.register(name, inTurn(handler), options),
  };
  await serial.register("projects.open", ({ target }) => openProjects(state, target.windowTarget), {
    title: "Projects…",
    icon: "folder.open",
    description: "Open, switch, rename, recolor, and forget projects.",
  });
  keymaps.bind(`${platform === "macos" ? "cmd" : "ctrl"}-alt-o`, "projects.open");

  // A window opened with the project's roots binds to it like any other window
  // with those roots.
  await serial.register("projects.new-window", async ({ target }) => {
    await reload(state);
    await syncBindings(state, await windows.list());
    const id = state.bindings.get(target.windowTarget);
    const project = id === undefined ? null : projectById(state.registry, id);
    if (project === null) {
      await report("this window is not part of a project");
      return;
    }
    try {
      await windows.open({ roots: project.roots });
    } catch (error) {
      await report(`cannot open a window for ${displayName(project)}: ${describe(error)}`);
    }
  }, { title: "Open Project in New Window", description: "Open another window on this window's project." });

  // The repository of the active document, as automatic adoption would infer
  // it, for windows it never adopts automatically: a rooted one keeps its
  // project and the repository opens beside it.
  await serial.register("projects.open-containing-repository", async ({ target }) => {
    await reload(state);
    const list = await windows.list();
    const window = list.find((window) => window.target === target.windowTarget);
    const id = window === undefined ? null : selectedDocument(window);
    const document = id === null ? null : await documents.get(id);
    if (window === undefined || document === null) {
      await report("there is no document to find a repository for");
      return;
    }
    const root = await repositoryRoot(document.resourceUri);
    if (root === null) {
      await report(`${document.title} is not inside a Git repository`);
      return;
    }
    try {
      const open = windowWithRoot(root, list);
      if (open !== undefined) {
        await documents.present(document.id, { target: open.target });
        await windows.focus(open.target);
      } else {
        await adopt(state, root, window, document.id);
      }
    } catch (error) {
      await report(`cannot open ${root}: ${describe(error)}`);
    }
  }, {
    title: "Open Containing Repository as Project",
    description: "Open the Git repository that contains this document as a project.",
  });

  // What a Recent Projects row of the welcome surface runs.
  await serial.register("projects.open-project", async ({ target, arguments: given }) => {
    await reload(state);
    await syncBindings(state, await windows.list());
    const id = (given as { id?: unknown } | null)?.id;
    const project = typeof id === "string" ? projectById(state.registry, id) : null;
    if (project === null) {
      await report("this project is no longer known");
      return;
    }
    await openProject(state, project, target.windowTarget);
  }, { title: "Open Project", description: "Open a known project.", palette: false });

  await serial.register("projects.rename-current", async ({ target }) => {
    const project = await currentProject(state, target.windowTarget);
    if (project !== null) await renameProject(state, project);
  }, { title: "Rename Current Project…", description: "Rename the project this window shows." });

  await serial.register("projects.color-current", async ({ target }) => {
    const project = await currentProject(state, target.windowTarget);
    if (project !== null) await changeColor(state, project, target.windowTarget);
  }, { title: "Change Current Project Color…", description: "Choose the color of this window's project." });

  await serial.register("projects.forget-current", async ({ target }) => {
    const project = await currentProject(state, target.windowTarget);
    if (project !== null) await forgetProject(state, project);
  }, { title: "Forget Project…", description: "Forget this window's project; open documents and folders stay open." });

  await serial.register("projects.list", async () => {
    await reload(state);
    await workbench.writeClipboardText(
      JSON.stringify({
        schema: state.registry.schema,
        recentProjectId: state.registry.recentProjectId,
        failure: state.loadFailure,
        projects: state.registry.projects,
        sessions: Object.fromEntries(state.sessions),
      }),
    );
  }, { title: "Developer: Copy Projects Record", description: "Copy the stored projects and sessions as JSON." });
}

/** The project the window is bound to, or null after saying there is none. */
async function currentProject(state: ProjectsState, window: WindowTarget): Promise<Project | null> {
  await reload(state);
  await syncBindings(state, await windows.list());
  const id = state.bindings.get(window);
  const project = id === undefined ? null : projectById(state.registry, id);
  if (project === null) await report("this window is not part of a project");
  return project;
}

async function renameProject(state: ProjectsState, project: Project) {
  const named = await workbench.showInput({ title: "Rename project", value: displayName(project) });
  if (named.kind === "dismissed") return;
  const name = explicitName(named.value, rootsLabel(project));
  try {
    await commit(state, renamed(state.registry, project.id, name));
  } catch (error) {
    await report(`cannot rename project: ${describe(error)}`);
  }
}

/** Forgets a project after confirming; open documents and folders stay open. */
async function forgetProject(state: ProjectsState, project: Project) {
  const session = state.sessions.get(project.id) ?? null;
  const captures = capturesOf(session);
  const discarded =
    session?.state === "suspended" && captures.size > 0
      ? ` ${captures.size} unsaved ${captures.size === 1 ? "document" : "documents"} in its suspended session will be discarded.`
      : "";
  const confirmed = await workbench.showConfirmation({
    title: `Forget ${displayName(project)}?`,
    message: `Open documents and folders stay open.${discarded}`,
    confirmLabel: "Forget",
    cancelLabel: "Cancel",
  });
  if (confirmed.kind !== "confirmed") return;
  try {
    await commit(state, withoutProject(state.registry, project.id));
    await storage.delete(sessionKey(project.id));
  } catch (error) {
    await report(`cannot forget project: ${describe(error)}`);
    return;
  }
  // Captures are released only after both deletes are durable.
  state.sessions.delete(project.id);
  await release(captures);
}

/**
 * Chooses a color for the project. Moving through the list previews each
 * color on the window's widget when it shows this project; dismissing
 * restores the earlier one.
 */
async function changeColor(state: ProjectsState, project: Project, window: WindowTarget) {
  const shown = state.bindings.get(window) === project.id;
  const picked = await workbench.showPicker({
    title: "Project color",
    items: colorRows(project),
    onHighlight: async (id) => {
      if (shown && id !== null) await state.toolbar?.sync({ window, color: Number(id) });
    },
  });
  if (picked.kind !== "selected") {
    if (shown) await refreshWidget(state);
    return;
  }
  try {
    await commit(state, recolored(state.registry, project.id, Number(picked.id)));
  } catch (error) {
    await report(`cannot change the project's color: ${describe(error)}`);
  }
}

/** Projects whose roots no longer exist. */
async function missingProjects(state: ProjectsState): Promise<Set<string>> {
  const missing = new Set<string>();
  await Promise.all(
    state.registry.projects.map(async (project) => {
      for (const root of project.roots) {
        try {
          if ((await files.stat(root)) === null) {
            missing.add(project.id);
            return;
          }
        } catch {
          // A root that cannot be checked is treated as present.
        }
      }
    }),
  );
  return missing;
}

/** Opens the project in the window, or focuses or opens beside it when another window has it. */
async function openProject(state: ProjectsState, project: Project, origin: WindowTarget, beside = false) {
  if (state.bindings.get(origin) === project.id) return;
  const bound = [...state.bindings.values()].includes(project.id);
  await switchTo(state, project, origin, beside || bound ? { origin: "keep" } : {});
}

async function openProjects(state: ProjectsState, origin: WindowTarget) {
  let query = "";
  for (;;) {
    await reload(state);
    const list = await windows.list();
    await syncBindings(state, list);
    const missing = await missingProjects(state);
    const picked = await workbench.showPicker({
      title: "Projects",
      sections: SECTIONS,
      actions: ACTIONS,
      items: projectRows({
        registry: state.registry,
        bindings: state.bindings,
        windows: list.map((window) => window.target),
        origin,
        missing,
      }),
      query,
    });
    if (picked.kind !== "selected" && picked.kind !== "action") return;
    if (picked.kind === "selected" && picked.id === OPEN_FOLDER) {
      await openFolder(origin);
      return;
    }
    const project = projectById(state.registry, picked.id);
    if (project === null) return;
    if (picked.kind === "selected") {
      // Enter follows the setting; the alternate accept does the opposite.
      const openInNew = (await settings.get(OPEN_IN_NEW_WINDOW)) ?? true;
      const alternate = picked.alternate === true;
      await openProject(state, project, origin, alternate ? !openInNew : openInNew);
      return;
    }
    query = picked.query;
    switch (picked.action) {
      case "open":
        await switchTo(state, project, origin);
        return;
      case "focus":
      case "new-window":
        await switchTo(state, project, origin, { origin: "keep" });
        return;
      case "rename":
        await renameProject(state, project);
        break;
      case "color":
        await changeColor(state, project, origin);
        break;
      case "forget":
        await forgetProject(state, project);
        break;
    }
  }
}

async function openFolder(origin: WindowTarget) {
  try {
    const folder = await workspaces.pickFolder({ target: origin });
    if (folder.kind !== "selected") return;
    if (((await settings.get(OPEN_IN_NEW_WINDOW)) ?? true) && !(await reusableOrigin(origin, folder.uri))) {
      await windows.open({ roots: [folder.uri] });
      return;
    }
    await workspaces.openFolder(folder.uri, { target: origin });
  } catch (error) {
    await report(`cannot open the folder: ${describe(error)}`);
  }
}

/** Whether the folder can open in the origin window: rootless, or already
 * showing just it, with nothing beyond one clean, empty untitled document. */
async function reusableOrigin(origin: WindowTarget, uri: string): Promise<boolean> {
  const [list, docs] = await Promise.all([windows.list(), documents.list()]);
  const window = list.find((window) => window.target === origin) ?? null;
  return window !== null && isReusable(window, documentsById(docs), [uri]);
}
