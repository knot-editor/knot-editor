// Commands, key bindings, application events, terminals, and processes.
import type * as Knot from "knot";
import { buffer } from "./buffers.js";
import { drainDeliveries } from "./chrome.js";
import { documentInfo, fakeWindow, rootTarget, windowInfo } from "./documents.js";
import { disposers, faked, hostError, neverAborts, notFaked, state, type FakeBinding, type FakeComposite, type KnotApi } from "./state.js";
import { compositeTargets } from "./views.js";

const realSetTimeout = globalThis.setTimeout;
const realClearTimeout = globalThis.clearTimeout;
const BOUND_MS = 5000;

/** Fails a step of a test that never settles, naming it, instead of hanging. */
async function bounded<T>(step: string, work: Promise<T>): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const expired = new Promise<never>((_, reject) => {
    timer = realSetTimeout(
      () => reject(new Error(`${step} did not settle within ${BOUND_MS} ms: a deadlock between a handler and an observer`)),
      BOUND_MS,
    );
  });
  try {
    return await Promise.race([work, expired]);
  } finally {
    realClearTimeout(timer);
  }
}

/** Makes `commands.list` report `key` for `command`, as listed for a view when `forView` is true. */
export function bindKey(command: string, key: string, forView = true) {
  state.commandKeys.set(`${forView ? "view" : ""}:${command}`, key);
}

/** The `when` terms a command was registered with; empty without a condition. */
export function commandWhen(command: string): readonly string[] {
  return state.commandOptions.get(command)?.when ?? [];
}

/** The `terminals.open` calls so far. */
export function terminalOpens(): readonly Knot.TerminalOptions[] {
  return state.terminalOpens;
}

class InvalidArguments extends Error {}
class Unavailable extends Error {}

/** Every `bind` and `bindText` call so far, in order. */
export function bindings(): readonly FakeBinding[] {
  return state.bindings;
}

function context(
  window: Knot.WindowTarget,
  args: Knot.JsonValue,
  tool: string | null,
  composite?: FakeComposite,
): Knot.CommandContext {
  const signal = neverAborts();
  const selected = fakeWindow(window).tabs[fakeWindow(window).selected];
  const tab = tool === null ? selected : undefined;
  const target = {
    window: "window",
    windowTarget: window,
    focusedView: tab === undefined ? null : rootTarget(fakeWindow(window), tab),
    viewTarget: composite === undefined ? (tab?.target ?? null) : (compositeTargets.get(composite) ?? null),
    viewChain: [],
    activeEditor: selected === undefined ? null : rootTarget(fakeWindow(window), selected),
    view: null,
    tool,
  } as unknown as Knot.CommandTarget;
  const presented =
    tab === undefined ? undefined : (state.documents.get(tab.document) ?? state.bufferDocuments.get(tab.document));
  const resources: Knot.CommandResource[] = tool !== null
    ? state.selectedTreeResources
    : presented?.resourceUri == null ? [] : [{ uri: presented.resourceUri, kind: "file" }];
  return {
    target,
    buffer: presented === undefined ? null : buffer(presented),
    editor: presented === undefined ? null : faked<Knot.Editor>("editor", {}),
    resource: resources.length === 1 ? resources[0]! : null,
    resources,
    arguments: args,
    signal,
  };
}

/**
 * Runs a command as if invoked in `window`, through the view-claimed handler
 * when `view` names one, and otherwise in the window's selected document
 * editor, if any; `composite` runs it with that composite's tab as the
 * command's tab. Resolves with "unavailable" when the handler reports it;
 * other handler errors propagate to the test.
 */
export async function run(
  name: string,
  options: { window?: Knot.WindowTarget; arguments?: Knot.JsonValue; view?: string; composite?: FakeComposite } = {},
): Promise<"completed" | "unavailable"> {
  const window = options.window ?? state.windows[0]?.target;
  if (window === undefined) throw new Error("run needs a window");
  const viewHandler =
    options.view === undefined ? undefined : state.viewCommands.get(`${options.view}:${name}`);
  const handler = viewHandler ?? state.commands.get(name);
  if (handler === undefined) throw new Error(`no command ${name}`);
  try {
    await bounded(`command ${name}`, Promise.resolve(handler(context(window, options.arguments ?? null, options.view ?? null, options.composite))));
  } catch (error) {
    if (error instanceof Unavailable) return "unavailable";
    throw error;
  } finally {
    await drainDeliveries();
  }
  return "completed";
}

/** Delivers an application event to every observer, awaiting each in turn. */
export async function emit(change: Knot.ApplicationChange) {
  state.sequence += 1;
  for (const listener of state.listeners) {
    await bounded(`observer of ${change.type}`, Promise.resolve(listener({ ...change, sequence: state.sequence })));
  }
  await drainDeliveries();
}

/** Marks startup complete and delivers the launched event. */
export async function launch() {
  state.launched = true;
  await emit({ type: "launched" });
}

export const commandsApi: KnotApi["commands"] = {
  register: async (name, handler, options) => {
    if (state.commands.has(name)) throw hostError("CommandNameInUse");
    state.commandOptions.set(name, options ?? {});
    state.commands.set(name, handler);
    return {
      ...disposers(async () => {
        state.commands.delete(name);
        state.commandOptions.delete(name);
      }),
    };
  },
  registerForView: async (viewKind, name, handler) => {
    state.viewCommands.set(`${viewKind}:${name}`, handler);
    return {
      ...disposers(async () => {
        state.viewCommands.delete(`${viewKind}:${name}`);
      }),
    };
  },
  list: async (view) =>
    [...state.commands.keys()]
      .filter((name) => state.commandOptions.get(name)?.palette !== false)
      .map((name) => {
        const options = state.commandOptions.get(name);
        return {
          name,
          title: options?.title ?? name,
          description: options?.description ?? null,
          keywords: options?.keywords ?? [],
          icon: options?.icon ?? null,
          key: state.commandKeys.get(`${view === undefined ? "" : "view"}:${name}`) ?? null,
          opens: options?.opens ?? false,
        };
      })
      .sort((left, right) => left.title.localeCompare(right.title)),
  invoke: async (name, args = null) => {
    const handler = state.commands.get(name);
    const window = state.windows[0]?.target;
    if (handler === undefined || window === undefined) return { kind: "unavailable" };
    try {
      await handler(context(window, args, null));
      return { kind: "completed" };
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      if (error instanceof Unavailable) return { kind: "unavailable" };
      return error instanceof InvalidArguments
        ? { kind: "invalidArgument", message }
        : { kind: "handlerFailure", message };
    }
  },
  invalidArguments: (message) => {
    throw new InvalidArguments(message);
  },
  unavailable: () => {
    throw new Unavailable("command unavailable");
  },
};

// The fake records bindings without resolving or validating them, selects
// no preset, and does not know the native Knot preset's bindings.
export const keymapsApi: KnotApi["keymaps"] = {
  bind: (key, command, options) => {
    state.bindings.push({ key, command, view: options?.view ?? null, context: options?.context ?? null });
  },
  unbind: notFaked("keymaps.unbind"),
  bindText: (command, options) => {
    state.bindings.push({ key: null, command, view: options?.view ?? null, context: options?.context ?? null });
  },
  unbindText: notFaked("keymaps.unbindText"),
  registerPreset: async (definition) => {
    if (definition.name === "knot") throw new TypeError("the knot keymap preset cannot be replaced");
    state.keymapPresets.push(definition);
    return {
      ...disposers(async () => {
        state.keymapPresets = state.keymapPresets.filter((candidate) => candidate !== definition);
      }),
    };
  },
  // Later registrations win, as in the native registry.
  getPreset: async (name) => {
    if (name === "knot") return notFaked("keymaps.getPreset(\"knot\")")();
    const definition = [...state.keymapPresets].reverse().find((candidate) => candidate.name === name);
    return definition === undefined
      ? null
      : {
        name: definition.name,
        title: definition.title ?? definition.name,
        bindings: definition.bindings.map((binding) => ({
          key: binding.key,
          command: binding.command === null
            ? null
            : typeof binding.command === "string"
            ? { name: binding.command, arguments: null }
            : { name: binding.command.name, arguments: binding.command.arguments ?? null },
          view: binding.view ?? null,
          context: binding.context ?? null,
        })),
      };
  },
  listPresets: async () => {
    const byName = new Map([["knot", "Knot"]]);
    for (const definition of state.keymapPresets) byName.set(definition.name, definition.title ?? definition.name);
    return [...byName]
      .map(([name, title]) => ({ name, title }))
      .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  },
};

export const terminalsApi: KnotApi["terminals"] = {
  open: async (options = {}) => {
    state.terminalOpens.push(options);
    return undefined as never;
  },
};

export const processesApi: KnotApi["processes"] = {
  run: notFaked("processes.run"),
  spawn: notFaked("processes.spawn"),
};

/** What this file fakes of `workbench`. */
export const commandsWorkbench = {
  observe: async (listener) => {
    state.listeners.push(listener);
    return {
      snapshot: {
        documents: [...state.documents.values()].map(documentInfo),
        windows: state.windows.map(windowInfo),
        activeWindow: state.focused,
        activeTarget:
          state.windows.find((window) => window.target === state.focused)?.tabs[
            state.windows.find((window) => window.target === state.focused)!.selected
          ]?.target ?? null,
        notifications: [...state.notices],
        launched: state.launched,
      },
      watermark: state.sequence,
      ...disposers(async () => {
        state.listeners = state.listeners.filter((candidate) => candidate !== listener);
      }),
    };
  },
  openExternal: async (url) => {
    if (typeof url !== "string" || !/^(https?|mailto):/i.test(url)) {
      throw new TypeError("url must be an http, https, or mailto URL");
    }
  },
} satisfies Partial<KnotApi["workbench"]>;
