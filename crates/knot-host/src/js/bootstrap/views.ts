import { decorationFields, TREE_DECORATION_FIELDS } from "./chrome.js";
import { compositeLayoutJson, compositeToolbar } from "./composites.js";
import { errorStack } from "./errors.js";
import { nativeBindings } from "./native.js";
import { disposableHandle, ownership } from "./ownership.js";
import { callable, inTurn, registerCallable, request, whenRegistered } from "./requests.js";
import { withSurfaceCallback } from "./surfaces.js";
import { optionalWindowAuthority, windowTarget } from "./targets.js";
import {
  arrayItems, expectFunction, expectRecord, flag, type Fn, iconRef, iterableItems, optionalText, type Opts, record,
  safeInteger, string, styledText, textRange, token, validateJsonValue,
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
// The width of a tree column, which its registration sends.
function treeColumn(value: unknown) {
  expectRecord(value, "tree column must be an object");
  const { width } = value;
  if (typeof width !== "number" || !Number.isFinite(width) || width <= 0) {
    throw new RangeError("tree column width must be a positive number");
  }
  return width;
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
    decoration: value.decoration == null ? null : decorationFields(value.decoration, "tree item decoration", TREE_DECORATION_FIELDS),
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
/** The views of `registerView` with `embedded`, by registration object. */
export const embeddedViews = new WeakMap<object, { id: string; content: string; owned: { assertActive(): void } }>();

export async function registerView(contribution: unknown) {
  const value = record(contribution, "workbench.registerView requires a contribution object");
  const id = string(value.id, "view id must be text");
  if (id.length === 0 || id.startsWith("knot.") || /\s/.test(id)
      || ["editor", "terminal"].includes(id)) {
    throw new TypeError("view id must be a unique, non-reserved namespaced string");
  }
  const title = string(value.title, "view title must be text");
  // A view without content is a container: a tool window for tabs opened
  // into it.
  const content = value.content === undefined
    ? { kind: "container" }
    : record(value.content, "view content must be an object");
  let provider: { getChildren: Fn } | null = null;
  let density = "standard";
  let columns: number[] = [];
  let resourceMenu = true;
  if (content.kind === "container" && value.content !== undefined) {
    throw new TypeError("view content kind must be \"tree\" or \"layout\"");
  }
  if (content.kind === "tree") {
    const candidate = record(content.provider, "tree content requires a provider object");
    if (typeof candidate.getChildren !== "function") {
      throw new TypeError("tree provider requires a getChildren method");
    }
    provider = candidate as { getChildren: Fn };
    if (content.density !== undefined) {
      density = string(content.density, "tree density must be text");
      if (density !== "standard" && density !== "comfortable") {
        throw new TypeError("tree density must be \"standard\" or \"comfortable\"");
      }
    }
    if (content.columns !== undefined) columns = arrayItems(content.columns, treeColumn);
    if (content.resourceMenu !== undefined) {
      if (typeof content.resourceMenu !== "boolean") {
        throw new TypeError("tree resourceMenu must be a boolean");
      }
      resourceMenu = content.resourceMenu;
    }
  } else if (content.kind !== "layout" && content.kind !== "container") {
    throw new TypeError("view content kind must be \"tree\" or \"layout\"");
  }
  const newTab = optionalText(value.newTab);
  if (newTab !== null && content.kind !== "container") {
    throw new TypeError("view newTab applies only to a container");
  }
  const drop = optionalText(value.drop);
  if (drop !== null && content.kind !== "tree") {
    throw new TypeError("view drop applies only to a tree");
  }
  const actions = treeActions(value.actions);
  let embedded = false;
  if (value.embedded !== undefined) {
    if (typeof value.embedded !== "boolean") throw new TypeError("view embedded must be a boolean");
    if (content.kind !== "tree") {
      throw new TypeError("view embedded applies only to tree content");
    }
    embedded = value.embedded;
  }
  let location = "leftTop";
  let order = null;
  let visible = true;
  if (value.placement !== undefined) {
    const placement = record(value.placement, "view placement must be an object");
    if (placement.location !== undefined) {
      location = string(placement.location, "view placement location must be text");
      if (
        !["leftTop", "leftBottom", "rightTop", "rightBottom", "bottomLeft", "bottomRight", "emptyCenter"]
          .includes(location)
      ) {
        throw new TypeError("view placement location is invalid");
      }
    }
    if (location === "emptyCenter") {
      if (content.kind !== "layout") {
        throw new TypeError("the emptyCenter placement applies only to layout content");
      }
      if (placement.order !== undefined || placement.visible !== undefined) {
        throw new TypeError("the emptyCenter placement has no order or visibility");
      }
    }
    if (placement.order !== undefined) {
      order = safeInteger(placement.order);
    }
    if (placement.visible !== undefined) {
      if (typeof placement.visible !== "boolean") {
        throw new TypeError("view visible must be a boolean");
      }
      visible = placement.visible;
    }
  }
  const registration = await registerCallable(
    (registration: number) => { if (provider !== null) treeProviders.set(registration, { provider, columns: columns.length }); },
    () => request(
    "registerView",
    id,
    title,
    location,
    order,
    visible ? 1 : 0,
    content.kind,
    actions,
    newTab,
    drop,
    embedded ? 1 : 0,
    density,
    resourceMenu ? 1 : 0,
    columns,
  ));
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
  }, () => request("unregisterView", registration));
  const view = Object.freeze({
    id,
    async show(window: unknown) {
      owned.assertActive();
      await owned.track(request("showView", registration, optionalWindowAuthority(window)));
    },
    async hide(window: unknown) {
      owned.assertActive();
      await owned.track(request("hideView", registration, optionalWindowAuthority(window)));
    },
    async focus(window: unknown, options: unknown) {
      owned.assertActive();
      const member = (options as { member?: unknown } | null | undefined)?.member;
      if (member != null && typeof member !== "string") {
        throw new TypeError("focus member must be a string");
      }
      await owned.track(request("focusView", registration, optionalWindowAuthority(window),
        member ?? null));
    },
    async toggle(window: unknown) {
      owned.assertActive();
      await owned.track(request("toggleView", registration, optionalWindowAuthority(window)));
    },
    async setBadge(badge: unknown) {
      owned.assertActive();
      if (badge !== null && badge !== "info" && badge !== "warning" && badge !== "error") {
        throw new TypeError("view badge must be info, warning, error, or null");
      }
      await owned.track(request("setViewBadge", registration, badge));
    },
    async setActions(actions: unknown) {
      owned.assertActive();
      await owned.track(request("setViewActions", registration, treeActions(actions)));
    },
    async invalidate(parentId: unknown, window: unknown, key: unknown) {
      owned.assertActive();
      const parent = optionalText(parentId);
      await owned.track(request(
        "invalidateView",
        registration,
        parent,
        optionalWindowAuthority(window),
        optionalText(key),
      ));
    },
    async reveal(idPath: unknown, window: unknown, key: unknown) {
      owned.assertActive();
      const path = arrayItems(idPath, (id: unknown) => string(id, "reveal IDs must be text"));
      await owned.track(request("revealViewItem", registration, path, optionalWindowAuthority(window), optionalText(key)));
    },
    async onDidChangeSelection(listener: unknown) {
      expectFunction(listener, "onDidChangeSelection requires a listener");
      owned.assertActive();
      await owned.track(registerCallable(() => selection.listeners.add(listener), async () => {
        selection.watching ??= request("watchTreeSelection", registration);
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
      try { await owned.track(request("watchViewShown", registration)); }
      catch (error) { shown.listeners.delete(listener); throw error; }
      return disposableHandle({ dispose: async () => { shown.listeners.delete(listener); } });
    },
    async editLabel(id: unknown, options?: Opts) {
      owned.assertActive();
      return owned.track(editTree(registration, false, string(id, "tree item ID must be text"), options));
    },
    async editNewItem(parentId: unknown, options?: Opts) {
      owned.assertActive();
      return owned.track(editTree(registration, true, string(parentId, "tree item ID must be text"), options));
    },
    async update(changes: unknown, options: unknown) {
      owned.assertActive();
      const given = record(changes, "view update must be an object");
      const window = options == null ? undefined : record(options, "view update options must be an object").window;
      const layout = given.layout === undefined ? null : compositeLayoutJson(given.layout);
      if (window === undefined && layout !== null && /"type":"web"/.test(layout)) {
        throw new TypeError("a layout with a web view must name a window");
      }
      await owned.track(request(
        "updateView",
        registration,
        layout,
        given.toolbar === undefined ? null : compositeToolbar(given.toolbar),
        optionalWindowAuthority(window),
      ));
    },
    [Symbol.asyncDispose]: () => owned.dispose(),
  });
  if (embedded) embeddedViews.set(view, { id, content: content.kind as string, owned });
  return view;
}

// An inline edit passes each value to `validate`, whose message is shown
// under the field.
async function editTree(registration: number, newRow: unknown, id: unknown, options?: Opts) {
  const fields = options == null ? {} : record(options, "edit options must be an object");
  const value = optionalText(fields.value) ?? "";
  const selection = fields.selection == null ? null : textRange(fields.selection);
  const validate = fields.validate;
  if (validate != null && typeof validate !== "function") {
    throw new TypeError("edit validate must be a function");
  }
  const edit = (session: number | null) => request(
    "editTreeItem", registration, newRow ? 1 : 0, id, value, selection,
    iconRef(fields.icon), session, null,
  );
  const result = validate == null ? await edit(null) : await withSurfaceCallback(async (current: unknown) => {
    const message = await validate(current);
    return nativeBindings.encodeAnswer("fieldFeedback", {
      message: message == null ? null : string(message, "edit validate must return text or nothing"),
    });
  }, edit);
  return Object.freeze(result);
}

export async function dispatchTreeSelection(registration: number) {
  const entry = treeSelections.get(registration);
  if (!entry) return;
  return inTurn(entry, "turn", async () => {
    await whenRegistered(() => entry.listeners.size > 0);
    // Acknowledge first, so changes during the listeners queue one more turn.
    const changes = await request("acknowledgeTreeSelection", registration);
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
    const windows = await request("acknowledgeViewShown", registration) as { window: string; shown: boolean }[];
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
