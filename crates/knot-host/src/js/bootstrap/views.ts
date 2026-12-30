import { nativeLayout } from "./composites.js";
import { errorStack } from "./errors.js";
import { nativeBindings } from "./native.js";
import { disposableHandle, ownership } from "./ownership.js";
import { callable, inTurn, registerCallable, request, whenRegistered } from "./requests.js";
import { withSurfaceCallback } from "./surfaces.js";
import { optionalWindowAuthority, windowTarget } from "./targets.js";
import {
  arrayItems, expectFunction, expectRecord, flag, type Fn, iconRef, iterableItems, optionalText, type Opts, type Rec,
  record, safeInteger, string, styledText, token, validateJsonValue,
} from "./values.js";

function treeActionOrder(value: unknown) {
  if (typeof value !== "number" || !Number.isInteger(value)) throw new TypeError("tree action order must be an integer");
  return value;
}
function treeAction(value: unknown) {
  expectRecord(value, "tree action must be an object");
  return {
    label: string(value.label, "tree action label must be text"),
    command: string(value.command, "tree action command must be text"),
    icon: iconRef(value.icon),
    menuOnly: value.menuOnly == null ? false : flag(value.menuOnly, "tree action menuOnly must be a boolean"),
    group: value.group == null ? null : string(value.group, "tree action group must be text"),
    order: value.order == null ? 0 : treeActionOrder(value.order),
    showOnHover: value.showOnHover == null ? false : flag(value.showOnHover, "tree action showOnHover must be a boolean"),
    toggled: value.toggled == null ? false : flag(value.toggled, "tree action toggled must be a boolean"),
    arguments: value.arguments === undefined ? null : validateJsonValue(value.arguments),
  };
}
function treeActions(value: unknown) {
  return value == null ? [] : arrayItems(value, treeAction);
}
function treeResource(value: unknown) {
  if (value == null) return null;
  expectRecord(value, "tree item resource must be an object");
  const kind = token(value.kind, ["file", "folder"]);
  if (kind === null) throw new TypeError("tree item resource kind is required");
  return { uri: string(value.uri, "tree item resource URI must be text"), kind };
}
function treeGraphLine(value: unknown) {
  expectRecord(value, "tree graph line must be an object");
  return {
    from: safeInteger(value.from),
    to: safeInteger(value.to),
    color: string(value.color, "tree graph line color must be a theme color key"),
  };
}
function treeGraph(value: unknown) {
  if (value == null) return null;
  expectRecord(value, "tree item graph must be an object");
  expectRecord(value.dot, "tree graph dot must be an object");
  return {
    dot: {
      lane: safeInteger(value.dot.lane),
      color: string(value.dot.color, "tree graph dot color must be a theme color key"),
    },
    above: value.above == null ? [] : arrayItems(value.above, treeGraphLine),
    below: value.below == null ? [] : arrayItems(value.below, treeGraphLine),
  };
}
function treePill(value: unknown) {
  expectRecord(value, "tree item pill must be an object");
  return {
    text: string(value.text, "tree item pill text must be text"),
    color: string(value.color, "tree item pill color must be a theme color key"),
  };
}
const DECORATION_FIELDS = ["color", "badge", "tooltip"];
function treeDecoration(value: unknown) {
  if (value == null) return null;
  const entry = record(value, "tree item decoration must be an object");
  for (const field of Object.keys(entry)) {
    if (!DECORATION_FIELDS.includes(field)) throw new TypeError(`unknown decoration field: ${field}`);
  }
  let badge: Rec | null = null;
  if (entry.badge != null) {
    const given = record(entry.badge, "decoration badge must be { icon } or { text }");
    const keys = Object.keys(given);
    if (keys.length !== 1 || (keys[0] !== "icon" && keys[0] !== "text")) {
      throw new TypeError("decoration badge must be { icon } or { text }");
    }
    const name = string(given[keys[0]], `decoration badge ${keys[0]} must be text`);
    if (keys[0] === "icon") {
      if (name.length === 0) throw new TypeError("decoration badge icon must be nonempty");
    } else {
      const length = [...new Intl.Segmenter().segment(name)].length;
      if (length < 1 || length > 2) throw new TypeError("decoration badge text must be one or two characters");
    }
    badge = { [keys[0]]: name };
  }
  return { color: optionalText(entry.color), badge, tooltip: optionalText(entry.tooltip) };
}
// An item of a tree that declares `columns` columns.
function treeItem(value: unknown, columns: number) {
  expectRecord(value, "tree item must be an object");
  const collapsibleState = token(value.collapsibleState, ["none", "collapsed", "expanded"]);
  if (collapsibleState === null) throw new TypeError("collapsibleState is required");
  const kind = token(value.kind, ["item", "group"]);
  const groupStyle = token(value.groupStyle, ["caps", "bold"]);
  const decorationColor = token(value.decorationColor, ["label", "badge"]);
  const cells = value.cells == null ? []
    : arrayItems(value.cells, (cell) => string(cell, "tree item cell must be text"));
  if (cells.length > columns) throw new RangeError("tree item has more cells than its view has columns");
  return {
    id: string(value.id, "tree item ID must be text"),
    label: styledText(value.label, "tree item label"),
    description: optionalText(value.description),
    tooltip: optionalText(value.tooltip),
    detail: optionalText(value.detail),
    detailMaxLines: value.detailMaxLines == null ? null : safeInteger(value.detailMaxLines),
    icon: iconRef(value.icon),
    collapsibleState,
    command: optionalText(value.command),
    arguments: value.arguments === undefined ? null : validateJsonValue(value.arguments),
    kind: kind === null ? "item" : kind,
    groupStyle: groupStyle === null ? "caps" : groupStyle,
    selectable: value.selectable == null ? true : flag(value.selectable, "tree item selectable must be a boolean"),
    header: value.header == null ? false : flag(value.header, "tree item header must be a boolean"),
    muted: value.muted == null ? false : flag(value.muted, "tree item muted must be a boolean"),
    bold: value.bold == null ? false : flag(value.bold, "tree item bold must be a boolean"),
    loading: value.loading == null ? false : flag(value.loading, "tree item loading must be a boolean"),
    statusText: optionalText(value.statusText),
    keys: optionalText(value.keys),
    iconColor: optionalText(value.iconColor),
    badge: optionalText(value.badge),
    pills: value.pills == null ? [] : arrayItems(value.pills, treePill),
    graph: treeGraph(value.graph),
    cells,
    actions: treeActions(value.actions),
    draggable: value.draggable == null ? false : flag(value.draggable, "tree item draggable must be a boolean"),
    dropTarget: value.dropTarget == null ? false : flag(value.dropTarget, "tree item dropTarget must be a boolean"),
    resource: treeResource(value.resource),
    decoration: treeDecoration(value.decoration),
    decorationColor: decorationColor === null ? "label" : decorationColor,
  };
}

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
  const { id, title, content, placement, actions, newTab, drop, embedded }: Opts =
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
    () => request("registerView", { id, title, content, placement, actions, newTab, drop, embedded }));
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
    for (const { window, instance, key, id } of changes as Native[]) {
      const event = Object.freeze({ window: windowTarget({ window }), instance, key, id });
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
function treePage(answer: unknown): { items: unknown; more: boolean } {
  if (answer === null || typeof answer !== "object" || Symbol.iterator in answer || !("items" in answer)) {
    return { items: answer, more: false };
  }
  const { items, more } = answer as { items: unknown; more?: unknown };
  return { items, more: flag(more, "a tree page's more must be a boolean") };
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
    const page = treePage(answer);
    return { items: iterableItems(page.items, (item) => treeItem(item, tree.columns)), more: page.more };
  } catch (error) {
    return { error: errorStack(error) };
  }
};
