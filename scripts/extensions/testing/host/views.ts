// Registered views with their trees, composite views, and web views.
import type * as Knot from "knot";
import { bufferDocuments } from "./buffers.js";
import { closeTab, destinationWindow, fakeWindow, present } from "./documents.js";
import { disposers, hostError, notFaked, state, type FakeComposite, type FakeDocument, type FakePage, type FakeView, type KnotApi } from "./state.js";
import { editTree } from "./transient.js";

function hasView(layout: Knot.CompositeLayout): boolean {
  if (layout.type === "connector" || layout.type === "controls") return false;
  return "children" in layout ? layout.children.some(hasView) : true;
}

function hasWebView(layout: Knot.CompositeLayout): boolean {
  return layout.type === "web" || ("children" in layout && layout.children.some(hasWebView));
}

/** Throws a TypeError for a connector that does not join two different editor members by key. */
function checkConnectors(layout: Knot.CompositeLayout) {
  const editors = new Set<string>();
  const connectors: Knot.CompositeConnector[] = [];
  const walk = (node: Knot.CompositeLayout) => {
    if (node.type === "connector") {
      if ("key" in node || "focused" in node) throw new TypeError("a composite connector has no key or focus");
      connectors.push(node);
    } else if ("children" in node) {
      if (node.type === "tabs" && node.children.some((child) => child.type === "connector")) {
        throw new TypeError("a composite connector is not in tabs");
      }
      node.children.forEach(walk);
    } else if (node.type === "editor" && node.key !== undefined) {
      editors.add(node.key);
    }
  };
  walk(layout);
  for (const { first, second } of connectors) {
    if (first === second || !editors.has(first) || !editors.has(second)) {
      throw new TypeError("a composite connector joins two editors of the layout by key");
    }
  }
}

/** The fake's web views, live until disposed. The fake has no page: tests
 * read what the package posts with `pagePosts` and stand in for the page
 * with `postFromPage`; links never arrive. */
const webViews = new WeakMap<Knot.ExtensionWebView, boolean>();
const webPages = new WeakMap<Knot.ExtensionWebView, FakePage>();

function page(view: Knot.ExtensionWebView): FakePage {
  const found = webPages.get(view);
  if (found === undefined) throw new Error("not a web view of web.create");
  return found;
}

/** The options `view` was created with. */
export function pageOptions(view: Knot.ExtensionWebView): Knot.CreateWebViewOptions {
  return page(view).options;
}

/** The messages the package posted to `view`'s page, oldest first. */
export function pagePosts(view: Knot.ExtensionWebView): readonly Knot.JsonValue[] {
  return page(view).posts;
}

/** Posts `message` from `view`'s page to the package, as the page's script
 * would, and runs its listeners. */
export async function postFromPage(view: Knot.ExtensionWebView, message: Knot.JsonValue) {
  for (const listener of [...page(view).listeners]) await listener(message);
}

/** Throws a TypeError for a tree member whose view was not registered with `embedded`. */
function checkEmbedded(layout: Knot.CompositeLayout, views: Map<string, FakeView>) {
  if ("children" in layout) {
    for (const child of layout.children) checkEmbedded(child, views);
  } else if (layout.type === "controls") {
    for (const name of ["key", "size", "focused"]) {
      if (name in layout) throw new TypeError("composite controls have no key, size, or focus");
    }
  } else if (layout.type === "spacer") {
    for (const name of ["key", "focused", "title"]) {
      if (name in layout) throw new TypeError("a composite spacer has no key, focus, or title");
    }
    if ((layout.size as unknown) === "fit") throw new TypeError("a composite spacer is not fit");
  } else if (layout.type === "web") {
    if (!(webViews.get(layout.view) ?? false)) throw new TypeError("composite web view must be a live view of web.create");
  } else if (layout.type !== "editor" && layout.type !== "connector" && views.get(layout.view.id)?.contribution.embedded !== true) {
    throw new TypeError(`composite ${layout.type} must be a ${layout.type} view registered with embedded`);
  }
}

/** The composite views opened, oldest first, closed ones included. */
export function composites(): readonly FakeComposite[] {
  return state.composites;
}

/** The documents of the extension buffers a layout's editors show, in layout order. */
function editorBuffers(layout: Knot.CompositeLayout): FakeDocument[] {
  if (layout.type === "editor") {
    const shown = layout.buffer === undefined ? undefined : bufferDocuments.get(layout.buffer);
    return shown === undefined ? [] : [shown];
  }
  return "children" in layout ? layout.children.flatMap(editorBuffers) : [];
}

/** The tab a composite whose layout holds an extension buffer's editor shows as. */
const compositeTabs = new WeakMap<FakeComposite, Knot.ViewTarget>();

/** The other composites, by target: no window lists them as tabs, but
 * `windows.findView` finds them until they close. */
export const unlistedComposites = new WeakMap<object, FakeComposite>();

/** The target of each composite's tab, listed or not. */
export const compositeTargets = new WeakMap<FakeComposite, Knot.ViewTarget>();

function closeCompositeTab(composite: FakeComposite) {
  composite.closed = true;
  const target = compositeTabs.get(composite);
  compositeTabs.delete(composite);
  if (target !== undefined && state.windows.some((window) => window.tabs.some((tab) => tab.target === target))) {
    closeTab(target);
  }
}

/** Closes a composite view's tab as the user would; its handle then rejects `update`. */
export async function closeComposite(composite: FakeComposite) {
  await closeCompositeTab(composite);
}

/** The instance of the tree view `id` in the layout member keyed `key`. */
const instanceOf = (id: string, key: string | null) => `${id}@${key ?? "window"}` as Knot.ViewId;

/** Selects the rows `ids` of the tree view `viewId` in `window`, given in
 * display order, as the user would, and runs the selection listeners. The last
 * one is the lead. `key` is of the layout member that shows the tree, and
 * `resources` are the rows' ones, which a command run in a tool acts on. */
export async function selectTreeItems(
  viewId: string,
  window: Knot.WindowTarget,
  ids: readonly string[],
  key: string | null = null,
  resources: readonly Knot.CommandResource[] = [],
) {
  state.treeSelection = { lead: ids.at(-1) ?? null, ids: [...ids] };
  state.selectedTreeResources = [...resources];
  const selection = { window, instance: instanceOf(viewId, key), key, ...state.treeSelection };
  for (const listener of [...view(viewId).selectionListeners]) await listener(selection);
}

const shownIn = (view: FakeView, window: Knot.WindowTarget) => view.shownIn.get(window) ?? view.visible;

/** Shows or hides the view in one window or in all, and tells its `onDidChangeShown` listeners. */
async function showView(view: FakeView, shown: boolean, window?: Knot.WindowTarget) {
  if (window === undefined) {
    view.visible = shown;
    view.shownIn.clear();
  } else {
    view.shownIn.set(window, shown);
    if (state.windows.every(({ target }) => shownIn(view, target) === shown)) view.visible = shown;
  }
  await reportShown(view);
}

/** Tells each listener of the windows that differ from what it was last told. */
async function reportShown(view: FakeView) {
  for (const [listener, known] of [...view.shownListeners]) {
    for (const { target } of [...state.windows]) {
      const shown = shownIn(view, target);
      if (shown === known.has(target)) continue;
      if (shown) known.add(target);
      else known.delete(target);
      await listener({ window: target, shown });
    }
  }
}

/** Shows or hides the tool window `viewId` in `window`, as the user would, and
 * runs its `onDidChangeShown` listeners. */
export async function setViewShown(viewId: string, window: Knot.WindowTarget, shown: boolean) {
  await showView(view(viewId), shown, window);
}

export function view(id: string): FakeView {
  const found = state.views.get(id);
  if (found === undefined) throw new Error(`no view ${id}`);
  return found;
}

/**
 * The page of the tree view's children of `parentId` presented to `window`:
 * the first, the one `after` a row, or a refresh of `count` loaded rows.
 * `key` is of the layout member that shows the tree.
 */
export async function treePage(
  id: string,
  window: Knot.WindowTarget,
  parentId: string | null = null,
  { after = null, count = 0, key = null }: { after?: string | null; count?: number; key?: string | null } = {},
): Promise<{ items: Knot.TreeItem[]; more: boolean }> {
  const content = view(id).contribution.content;
  if (content?.kind !== "tree") throw new Error(`${id} is not a tree`);
  const answer = await content.provider.getChildren(parentId, { window, instance: instanceOf(id, key), key, after, count });
  return Symbol.iterator in answer ? { items: [...answer], more: false } : { items: [...answer.items], more: answer.more };
}

/** The tree view's children of `parentId`, as first presented to `window`. */
export async function treeItems(
  id: string,
  window: Knot.WindowTarget,
  parentId: string | null = null,
  key: string | null = null,
): Promise<Knot.TreeItem[]> {
  return (await treePage(id, window, parentId, { key })).items;
}

const LAYOUT: Knot.WindowLayout = {
  version: 3,
  geometry: null,
  center: null,
  tools: [],
  focused: null,
};

export const webApi: KnotApi["web"] = {
  create: async (options) => {
    if (typeof options !== "object" || options === null || typeof options.html !== "string") {
      throw new TypeError("web view html must be text");
    }
    const live = () => { if (!webViews.get(view)) throw hostError("WebViewClosed"); };
    const fake: FakePage = { options, posts: [], listeners: new Set() };
    const view: Knot.ExtensionWebView = Object.freeze({
      setHtml: async (html: string) => {
        if (typeof html !== "string") throw new TypeError("web view html must be text");
        live();
      },
      post: async (message: Knot.JsonValue) => {
        live();
        fake.posts.push(JSON.parse(JSON.stringify(message)));
      },
      onMessage: (listener: (message: Knot.JsonValue) => void | Promise<void>) => {
        fake.listeners.add(listener);
        return disposers(async () => { fake.listeners.delete(listener); });
      },
      onLink: () => disposers(async () => {}),
      [Symbol.asyncDispose]: async () => {
        webViews.set(view, false);
        fake.listeners.clear();
      },
    });
    webViews.set(view, true);
    webPages.set(view, fake);
    return view;
  },
};

/** What this file fakes of `workbench`. */
export const viewsWorkbench = {
  registerComposite: async (contribution) => {
    const id = contribution.id;
    if (id.length === 0 || id.startsWith("knot.") || /\s/.test(id)) throw hostError("InvalidViewId");
    if (state.compositeKinds.has(id)) throw hostError("ViewIdInUse");
    state.compositeKinds.add(id);
    let disposed = false;
    const instances: FakeComposite[] = [];
    return {
      id,
      open: async (options) => {
        if (disposed) throw hostError("OwnershipDisposed");
        if (!hasView(options.layout)) throw new TypeError("composite layout needs a view");
        checkEmbedded(options.layout, state.views);
        checkConnectors(options.layout);
        const window = destinationWindow(options.target);
        const composite: FakeComposite = {
          kind: id,
          options,
          tab: {
            title: options.title,
            icon: options.icon ?? null,
            resource: options.resource ?? null,
            toolbar: options.toolbar ?? [],
          },
          scrollLink: options.scrollLink ?? null,
          layout: options.layout,
          kept: options.preview !== true,
          closed: false,
        };
        state.composites.push(composite);
        instances.push(composite);
        const target = { window: window.target } as unknown as Knot.ViewTarget;
        compositeTargets.set(composite, target);
        // A layout with an editor on an extension buffer shows as a tab of
        // the window, its editor the first such member.
        const shown = editorBuffers(options.layout)[0];
        if (shown !== undefined) {
          present(window.target, shown.id);
          const tab = window.tabs.at(-1)!;
          tab.target = target;
          tab.composite = { window: window.target } as unknown as Knot.ViewNodeTarget;
          compositeTabs.set(composite, target);
        } else {
          unlistedComposites.set(target, composite);
        }
        const close = async () => {
          closeCompositeTab(composite);
          return { kind: "closed" } as const;
        };
        return {
          target,
          update: async (changes) => {
            if (composite.closed) throw hostError("InvalidTarget");
            if (changes.layout !== undefined) {
              if (!hasView(changes.layout)) throw new TypeError("composite layout needs a view");
              checkEmbedded(changes.layout, state.views);
              checkConnectors(changes.layout);
              composite.layout = changes.layout;
            }
            composite.tab = {
              title: changes.title ?? composite.tab.title,
              icon: changes.icon === undefined ? composite.tab.icon : changes.icon,
              resource: changes.resource === undefined ? composite.tab.resource : changes.resource,
              toolbar: changes.toolbar ?? composite.tab.toolbar,
            };
            if (changes.scrollLink !== undefined) composite.scrollLink = changes.scrollLink;
          },
          isOpen: async () => !composite.closed,
          keep: async () => {
            if (composite.closed) throw hostError("InvalidTarget");
            composite.kept = true;
          },
          activate: async () => {
            if (composite.closed) throw hostError("InvalidTarget");
          },
          close,
          [Symbol.asyncDispose]: async () => void (await close()),
        };
      },
      [Symbol.asyncDispose]: async () => {
        disposed = true;
        state.compositeKinds.delete(id);
        for (const instance of instances) instance.closed = true;
      },
    };
  },
  registerView: async (contribution) => {
    if (state.views.has(contribution.id)) throw hostError("ViewIdInUse");
    if (contribution.placement?.location === "emptyCenter") {
      if (contribution.content?.kind !== "layout") {
        throw new TypeError("the emptyCenter placement applies only to layout content");
      }
      if ([...state.views.values()].some((view) => view.contribution.placement?.location === "emptyCenter")) {
        throw hostError("EmptyCenterInUse");
      }
    }
    const registered: FakeView = {
      contribution,
      visible: contribution.placement?.visible ?? true,
      badge: null,
      actions: (contribution as { actions?: readonly Knot.TreeAction[] }).actions ?? [],
      invalidations: 0,
      invalidated: [],
      reveals: [],
      selectionListeners: new Set(),
      shownListeners: new Map(),
      shownIn: new Map(),
      focuses: [],
      layout: null,
      toolbar: [],
      updates: [],
    };
    state.views.set(contribution.id, registered);
    return {
      id: contribution.id,
      show: (window) => showView(registered, true, window),
      hide: (window) => showView(registered, false, window),
      focus: async (window, options) => {
        registered.focuses.push(options?.member ?? null);
        await showView(registered, true, window);
      },
      toggle: (window) => showView(registered, !(window === undefined ? registered.visible : shownIn(registered, window)), window),
      setBadge: async (badge) => {
        registered.badge = badge;
      },
      setActions: async (actions) => {
        registered.actions = [...actions];
      },
      invalidate: async (parent, window, key) => {
        registered.invalidations += 1;
        registered.invalidated.push({ parent: parent ?? null, window, ...(key === undefined ? {} : { key }) });
      },
      reveal: async (idPath) => {
        registered.reveals.push([...idPath]);
      },
      onDidChangeSelection: async (listener) => {
        if (contribution.content?.kind !== "tree") throw hostError("ContentKindMismatch");
        registered.selectionListeners.add(listener);
        return disposers(async () => {
          registered.selectionListeners.delete(listener);
        });
      },
      onDidChangeShown: async (given) => {
        if (contribution.embedded === true || contribution.placement?.location === "emptyCenter") {
          throw hostError("ContentKindMismatch");
        }
        const listener = (change: Knot.ViewShown) => given(change);
        registered.shownListeners.set(listener, new Set());
        await reportShown(registered);
        return disposers(async () => {
          registered.shownListeners.delete(listener);
        });
      },
      editLabel: (id, options) => editTree("editLabel", id, options),
      editNewItem: (parentId, options) => editTree("editNewItem", parentId, options),
      update: async (changes, options) => {
        if (contribution.content?.kind !== "layout") throw hostError("ContentKindMismatch");
        if (changes.layout !== undefined) {
          if (!hasView(changes.layout)) throw new TypeError("composite layout needs a view");
          checkEmbedded(changes.layout, state.views);
          checkConnectors(changes.layout);
          if (options?.window === undefined && hasWebView(changes.layout)) {
            throw new TypeError("a layout with a web view must name a window");
          }
        }
        registered.updates.push({ ...changes, window: options?.window });
        if (options?.window === undefined) {
          registered.layout = changes.layout ?? registered.layout;
          registered.toolbar = changes.toolbar ?? registered.toolbar;
        }
      },
      ...disposers(async () => {
        state.views.delete(contribution.id);
        registered.selectionListeners.clear();
        registered.shownListeners.clear();
      }),
    };
  },
  editor: notFaked("workbench.editor"),
  replaceWindows: notFaked("workbench.replaceWindows"),
  // A fixed layout, which the fake never restores.
  captureLayout: async (target) => {
    fakeWindow(target);
    return LAYOUT;
  },
  lastFocusedDocument: async () => null,
  treeSelection: async () => state.treeSelection,
  close: notFaked("workbench.close"),
  openModal: notFaked("workbench.openModal"),
  setKeyContext: async () => {},
} satisfies Partial<KnotApi["workbench"]>;
