import { nativeLayout } from "./composites.js";
import { errorStack } from "./errors.js";
import { nativeBindings } from "./native.js";
import { disposableHandle, ownership } from "./ownership.js";
import { callable, inTurn, registerCallable, request, whenRegistered } from "./requests.js";
import { withSurfaceCallback } from "./surfaces.js";
import { optionalWindowAuthority, windowTarget } from "./targets.js";
import { expectFunction, type Fn, type Opts, record, string } from "./values.js";

const treeProviders = new Map<number, { provider: { getChildren: Fn }; columns: number }>();
type TreeSelectionEntry = { listeners: Set<Fn>; watching: Promise<unknown> | null; turn?: Promise<unknown> };
/** The selection listeners of each view, by registration. */
const treeSelections = new Map<number, TreeSelectionEntry>();
type ViewShownEntry = { listeners: Map<Fn, Set<unknown>>; turn?: Promise<unknown> };
/** The `onDidChangeShown` listeners of each view, by registration, each with
 * the windows it was last told show the view. */
const viewsShown = new Map<number, ViewShownEntry>();
/** The trees of `registerView` with `embedded`, by registration object. */
export const embeddedViews = new WeakMap<object, { id: string; owned: { assertActive(): void } }>();

export async function registerView(contribution: unknown) {
  const { id, title, content, placement, actions, newTab, drop, dropFiles, openSelection, embedded }: Opts =
    record(contribution, "workbench.registerView requires a contribution object");
  let provider: { getChildren: Fn } | null = null;
  let columns = 0;
  if (content?.kind === "tree") {
    const candidate = record(content.provider, "tree content requires a provider object");
    expectFunction(candidate.getChildren, "tree provider requires a getChildren method");
    provider = candidate as { getChildren: Fn };
    columns = content.columns?.length ?? 0;
  }
  const registration = await registerCallable(
    (registration: number) => { if (provider !== null) treeProviders.set(registration, { provider, columns }); },
    () => request("registerView", { id, title, content, placement, actions, newTab, drop, dropFiles, openSelection, embedded }));
  const selection: TreeSelectionEntry = { listeners: new Set(), watching: null };
  treeSelections.set(registration, selection);
  const shown: ViewShownEntry = { listeners: new Map() };
  viewsShown.set(registration, shown);
  const owned = ownership(() => {
    treeProviders.delete(registration);
    treeSelections.delete(registration);
    selection.listeners.clear();
    viewsShown.delete(registration);
    shown.listeners.clear();
  }, () => request("unregisterView", { registration }));
  const view = Object.freeze({
    id,
    async show(window: unknown) {
      owned.assertActive();
      await owned.track(request("showView", { registration, window: optionalWindowAuthority(window) }));
    },
    async hide(window: unknown) {
      owned.assertActive();
      await owned.track(request("hideView", { registration, window: optionalWindowAuthority(window) }));
    },
    async focus(window: unknown, options?: Opts) {
      owned.assertActive();
      const member = options?.member;
      await owned.track(request("focusView", { registration, window: optionalWindowAuthority(window), member }));
    },
    async toggle(window: unknown) {
      owned.assertActive();
      await owned.track(request("toggleView", { registration, window: optionalWindowAuthority(window) }));
    },
    async setBadge(badge: Native) {
      owned.assertActive();
      await owned.track(request("setViewBadge", { registration, badge }));
    },
    async setActions(actions: Native) {
      owned.assertActive();
      await owned.track(request("setViewActions", { registration, actions }));
    },
    async invalidate(parentId: Native, window: unknown, key: Native) {
      owned.assertActive();
      await owned.track(request("invalidateView", { registration, parentId, window: optionalWindowAuthority(window), key }));
    },
    async reveal(idPath: Native, window: unknown, key: Native) {
      owned.assertActive();
      await owned.track(request("revealViewItem", { registration, idPath, window: optionalWindowAuthority(window), key }));
    },
    async onDidChangeSelection(listener: unknown) {
      expectFunction(listener, "onDidChangeSelection requires a listener");
      owned.assertActive();
      await owned.track(registerCallable(() => selection.listeners.add(listener), async () => {
        selection.watching ??= request("watchTreeSelection", { registration });
        try { await selection.watching; } catch (error) { selection.watching = null; throw error; }
        owned.assertActive();
      }));
      return disposableHandle({ dispose: async () => { selection.listeners.delete(listener); } });
    },
    async onDidChangeShown(given: unknown) {
      expectFunction(given, "onDidChangeShown requires a listener");
      owned.assertActive();
      // Its own function, so that a listener given twice has two states.
      const listener = (event: unknown) => given(event);
      // Before the request, whose notification reports the first windows.
      shown.listeners.set(listener, new Set());
      try { await owned.track(request("watchViewShown", { registration })); }
      catch (error) { shown.listeners.delete(listener); throw error; }
      return disposableHandle({ dispose: async () => { shown.listeners.delete(listener); } });
    },
    async editLabel(id: Native, options?: Opts) {
      owned.assertActive();
      return owned.track(editTree(registration, false, id, options));
    },
    async editNewItem(parentId: Native, options?: Opts) {
      owned.assertActive();
      return owned.track(editTree(registration, true, parentId, options));
    },
    async update(changes: unknown, options: unknown) {
      owned.assertActive();
      const { layout, toolbar }: Opts = record(changes, "view update must be an object");
      const { window }: Opts = options == null ? {} : record(options, "view update options must be an object");
      await owned.track(request("updateView", {
        registration, layout: nativeLayout(layout), toolbar, window: optionalWindowAuthority(window),
      }));
    },
    [Symbol.asyncDispose]: () => owned.dispose(),
  });
  if (embedded) embeddedViews.set(view, { id, owned });
  return view;
}

// An inline edit passes each value to `validate`, whose message is shown
// under the field.
async function editTree(registration: number, newRow: boolean, id: Native, options?: Opts) {
  const { value, selection, icon, validate }: Opts = options == null ? {} : record(options, "edit options must be an object");
  if (validate != null) expectFunction(validate, "edit validate must be a function");
  const edit = (session?: number) => request("editTreeItem", { registration, newRow, id, value, selection, icon, session });
  const result = validate == null ? await edit() : await withSurfaceCallback(
    async (current: unknown) => nativeBindings.encodeAnswer("fieldFeedback", { message: await validate(current) }), edit);
  return Object.freeze(result);
}

export async function dispatchTreeSelection(registration: number) {
  const entry = treeSelections.get(registration);
  if (!entry) return;
  return inTurn(entry, "turn", async () => {
    await whenRegistered(() => entry.listeners.size > 0);
    // Acknowledge first, so changes during the listeners queue one more turn.
    const changes = await request("acknowledgeTreeSelection", { registration });
    const calls: Promise<unknown>[] = [];
    for (const { window, instance, key, lead, ids } of changes as Native[]) {
      const event = Object.freeze({ window: windowTarget({ window }), instance, key, lead, ids: Object.freeze(ids) });
      for (const listener of [...entry.listeners]) calls.push(Promise.resolve().then(() => listener(event)));
    }
    const results = await Promise.allSettled(calls);
    const failure = results.find((result) => result.status === "rejected");
    if (failure) throw failure.reason;
  });
}

export async function dispatchViewShown(registration: number) {
  const entry = viewsShown.get(registration);
  if (!entry) return;
  return inTurn(entry, "turn", async () => {
    // Acknowledge first, so changes during the listeners queue one more turn.
    const windows = await request("acknowledgeViewShown", { registration }) as { window: string; shown: boolean }[];
    const calls: Promise<unknown>[] = [];
    for (const [listener, known] of [...entry.listeners]) {
      const run = async () => {
        for (const { window, shown } of windows) {
          if (shown === known.has(window) || !entry.listeners.has(listener)) continue;
          if (shown) known.add(window);
          else known.delete(window);
          await listener(Object.freeze({ window: windowTarget({ window }), shown }));
        }
      };
      calls.push(run());
    }
    const results = await Promise.allSettled(calls);
    const failure = results.find((result) => result.status === "rejected");
    if (failure) throw failure.reason;
  });
}

/** A provider's answer as a page: a plain iterable is all the children. */
function treePage(answer: unknown): { items: unknown[]; more: unknown } {
  const page = answer !== null && typeof answer === "object" && !(Symbol.iterator in answer) && "items" in answer;
  const { items, more } = page ? answer as { items: unknown; more?: unknown } : { items: answer, more: false };
  if (items == null || typeof items === "string" ||
      typeof (items as Partial<Iterable<unknown>>)[Symbol.iterator] !== "function") {
    throw new TypeError("provider result must be an iterable of items");
  }
  return { items: Array.from(items as Iterable<unknown>), more };
}

globalThis.__knotRequestTreeChildren = async (registration, window, instance, parentId, after, count, key) => {
  const tree = treeProviders.get(registration)
    ?? await callable(treeProviders, registration);
  if (!tree) {
    return { error: "tree data provider is disposed" };
  }
  try {
    const answer = await tree.provider.getChildren(parentId, Object.freeze({
      window: windowTarget({ window }),
      instance: string(instance, "view instance must be text"),
      key,
      after,
      count,
    }));
    nativeBindings.answerTree({ ...treePage(answer), columns: tree.columns });
  } catch (error) {
    return { error: errorStack(error) };
  }
};
