// The package's in-memory state and its durable writes. Records are the
// source of truth; the state mirrors the last committed registry and sessions.
import { recovery, storage } from "knot";
import type { CaptureId, DocumentInfo, WindowInfo, WindowTarget } from "knot";
import {
  RECORD_KEY,
  displayName,
  emptyRegistry,
  registryFromJson,
  sameRoots,
  selected,
  type Project,
  type Registry,
} from "./registry.js";
import { describe, report } from "./report.js";
import { capturesOf, sessionFromJson, sessionKey, type Session } from "./session.js";
import { windowRoots } from "./layout.js";

export type ProjectsState = {
  registry: Registry;
  /** Why the registry could not be read, while the last good state is kept. */
  loadFailure: string | null;
  /** Last durable session record per project ID. */
  sessions: Map<string, Session>;
  /** Projects whose session record has an unknown schema. */
  unreadable: Set<string>;
  /** Project ID per bound window. */
  bindings: Map<WindowTarget, string>;
  /** Unbound windows already offered a restore, so a failed one is not retried. */
  restoreTried: Set<WindowTarget>;
  /** Whether startup windows are committed; tracking waits for them. */
  launched: boolean;
  /** The toolbar widget, once registered. A preview shows another color for
   * one window until the next sync. */
  toolbar: { sync(preview?: { window: WindowTarget; color: number }): Promise<void> } | null;
};

export function createState(): ProjectsState {
  return {
    registry: emptyRegistry(),
    loadFailure: null,
    sessions: new Map(),
    unreadable: new Set(),
    bindings: new Map(),
    restoreTried: new Set(),
    launched: false,
    toolbar: null,
  };
}

/** Reloads the shared record, retaining the last good state on failure. */
export async function reload(state: ProjectsState) {
  try {
    const result = await storage.read(RECORD_KEY);
    state.registry = result.found ? registryFromJson(result.value) : emptyRegistry();
    state.loadFailure = null;
  } catch (error) {
    state.loadFailure = describe(error);
  }
}

/** The registry as stored now. */
export async function reloadedRegistry(state: ProjectsState) {
  await reload(state);
  return state.registry;
}

/** Brings each window's widget, title, and accent up to date. */
export async function refreshWidget(state: ProjectsState) {
  await state.toolbar?.sync();
}

export async function commit(state: ProjectsState, next: Registry) {
  await storage.write(RECORD_KEY, next);
  state.registry = next;
  state.loadFailure = null;
  await refreshWidget(state);
}

/** Records the project as the recent selection; failure is reported only. */
export async function recordSelection(state: ProjectsState, project: Project) {
  const next = selected(state.registry, project.id, Date.now());
  try {
    await storage.write(RECORD_KEY, next);
    state.registry = next;
  } catch (error) {
    await report(`opened ${displayName(project)}, but recording the selection failed: ${describe(error)}`);
  }
}

export async function release(captures: Iterable<CaptureId>) {
  for (const capture of captures) {
    try {
      await recovery.release(capture);
    } catch {
      // An unreleased capture stays listed and is reconciled at activation.
    }
  }
}

export async function loadSessions(state: ProjectsState) {
  state.sessions.clear();
  state.unreadable.clear();
  for (const project of state.registry.projects) {
    const result = await storage.read(sessionKey(project.id));
    if (!result.found) continue;
    const session = sessionFromJson(result.value);
    if (session === "unreadable") state.unreadable.add(project.id);
    else state.sessions.set(project.id, session);
  }
}

/**
 * Durably replaces a session record, then releases the captures the previous
 * record referenced and the new one does not.
 */
export async function writeSession(
  state: ProjectsState,
  id: string,
  next: Session,
  options: { keepCaptures?: boolean } = {},
) {
  const previous = state.sessions.get(id) ?? null;
  await storage.write(sessionKey(id), next);
  state.sessions.set(id, next);
  if (options.keepCaptures) return;
  const kept = capturesOf(next);
  await release([...capturesOf(previous)].filter((capture) => !kept.has(capture)));
}

export function isActive(state: ProjectsState, project: Project) {
  return state.sessions.get(project.id)?.state === "active";
}

/** Windows bound to the project, in listing order. */
export function boundWindows(state: ProjectsState, project: Project, list: readonly WindowInfo[]) {
  return list.filter((window) => state.bindings.get(window.target) === project.id);
}

/** Windows whose roots equal the project's, in listing order. */
export function matchingWindows(project: Project, list: readonly WindowInfo[]) {
  return list.filter((window) => sameRoots(windowRoots(window), project.roots));
}

const queues = new WeakMap<ProjectsState, Promise<unknown>>();

/**
 * Runs `run` after every earlier exclusive run has finished. Commands and
 * application events each read and rewrite the registry and the windows from
 * what the one before left, so they take turns. A run must not wait for
 * another exclusive run, such as by invoking a Projects command, or neither
 * finishes.
 */
export function exclusive<T>(state: ProjectsState, run: () => Promise<T>): Promise<T> {
  const result = (queues.get(state) ?? Promise.resolve()).then(run);
  queues.set(state, result.catch(() => {}));
  return result;
}
