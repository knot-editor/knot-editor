// Documents, windows with their tabs, and workspaces.
import type * as Knot from "knot";
import { buffer } from "./buffers.js";
import { checkedFileUri } from "./files.js";
import { resolveSetting, settingScope } from "./settings.js";
import { disposers, hostError, maybeFail, nextId, notFaked, state, type FakeDocument, type FakeTab, type FakeWindow, type KnotApi } from "./state.js";
import { prompt } from "./transient.js";
import { unlistedComposites } from "./views.js";

function indentSize(context: ReturnType<typeof settingScope>): number {
  const size = resolveSetting("editor.indentSize", context);
  return typeof size === "number" ? size : (resolveSetting("editor.tabSize", context) as number);
}

export function documentInfo(document: FakeDocument): Knot.DocumentInfo {
  const { text: _text, ...info } = document;
  const context = settingScope({ language: document.language, view: "editor", document: document.id });
  return {
    ...info,
    buffer: buffer(document),
    indentation: {
      style: resolveSetting("editor.insertSpaces", context) === false ? "tabs" : "spaces",
      indentSize: indentSize(context),
      tabSize: resolveSetting("editor.tabSize", context) as number,
    },
  };
}

/** Adds a live document. A URI makes it persisted unless a kind is given. */
export function addDocument(
  options: {
    uri?: string;
    kind?: FakeDocument["kind"];
    dirty?: boolean;
    text?: string;
    language?: string;
  } = {},
): Knot.DocumentId {
  const id = nextId("doc") as Knot.DocumentId;
  const resourceUri = options.uri ?? null;
  state.documents.set(id, {
    id,
    title: resourceUri?.split("/").pop() ?? "Untitled",
    kind: options.kind ?? (resourceUri === null ? "untitled" : "persisted"),
    resourceUri,
    dirty: options.dirty ?? false,
    revision: 0,
    text: options.text ?? "",
    language: options.language ?? "plaintext",
  });
  return id;
}

export function document(id: Knot.DocumentId): FakeDocument {
  const found = state.documents.get(id) ?? state.bufferDocuments.get(id);
  if (found === undefined) throw new Error(`no document ${id}`);
  return found;
}

/** Closes a live document, as its last tab closing does. */
export function closeDocument(id: Knot.DocumentId) {
  state.documents.delete(id);
}

export function documentIds(): Knot.DocumentId[] {
  return [...state.documents.keys()];
}

function rootsFor(uris: readonly string[], previous: Knot.WorkspaceRoot[] = []) {
  const unique = [...new Set(uris)];
  return unique.map(
    (uri) =>
      previous.find((root) => root.uri === uri) ?? { id: nextId("root") as Knot.RootId, uri },
  );
}

/** Opens a window presenting the documents as tabs of one pane, the first selected. */
export function openWindow(
  options: { roots?: readonly string[]; documents?: readonly Knot.DocumentId[] } = {},
): Knot.WindowTarget {
  const target = { id: nextId("window") } as unknown as Knot.WindowTarget;
  const pane = { window: target } as unknown as Knot.PaneTarget;
  const window: FakeWindow = {
    target,
    pane,
    roots: rootsFor(options.roots ?? []),
    generation: 0,
    tabs: [],
    selected: 0,
  };
  state.windows.push(window);
  for (const id of options.documents ?? []) present(target, id);
  return target;
}

export function fakeWindow(target: Knot.WindowTarget): FakeWindow {
  const found = state.windows.find((window) => window.target === target);
  if (found === undefined) throw hostError("InvalidTarget", "window is closed");
  return found;
}

/** The window a document destination names, defaulting to the first window. */
export function destinationWindow(target: Knot.WindowTarget | Knot.PaneTarget | Knot.ViewTarget | undefined): FakeWindow {
  if (target === undefined) {
    const first = state.windows[0];
    if (first === undefined) throw hostError("ContextUnavailable");
    return first;
  }
  const window = state.windows.find((candidate) => candidate.target === target);
  return window ?? fakeWindow((target as unknown as { window: Knot.WindowTarget }).window);
}

/** Selects the document's tab in the window, adding one when it has none. */
function presentIn(
  window: FakeWindow,
  document: FakeDocument,
): Knot.DocumentPresentation {
  let tab = window.tabs.find((candidate) => candidate.document === document.id);
  if (tab === undefined) {
    present(window.target, document.id);
    tab = window.tabs.at(-1)!;
  }
  window.selected = window.tabs.indexOf(tab);
  return {
    document: documentInfo(document),
    presentation: windowInfo(window).panes[0]!.tabs[window.selected]!,
  };
}

/** Adds a tab for the document to the window and selects it. */
export function present(target: Knot.WindowTarget, id: Knot.DocumentId) {
  const window = fakeWindow(target);
  const view = { window: target, pane: window.pane } as unknown as Knot.ViewTarget;
  window.tabs.push({
    target: view,
    document: id,
  });
  window.selected = window.tabs.length - 1;
}

/** Closes one tab. */
export function closeTab(target: Knot.ViewTarget) {
  for (const window of state.windows) {
    const index = window.tabs.findIndex((tab) => tab.target === target);
    if (index < 0) continue;
    window.tabs.splice(index, 1);
    window.selected = Math.max(0, Math.min(window.selected, window.tabs.length - 1));
    return;
  }
  throw hostError("InvalidTarget");
}

/** The view target of the tab at `index` in the window. */
export function tabTarget(window: Knot.WindowTarget, index: number): Knot.ViewTarget {
  const tab = fakeWindow(window).tabs[index];
  if (tab === undefined) throw new Error(`the window has no tab ${index}`);
  return tab.target;
}

/** Closes a window; documents no longer presented anywhere close with it. */
export function closeWindow(target: Knot.WindowTarget) {
  state.windows = state.windows.filter((window) => window.target !== target);
  if (state.focused === target) state.focused = null;
  for (const id of [...state.documents.keys()]) {
    if (!state.windows.some((window) => window.tabs.some((tab) => tab.document === id))) {
      state.documents.delete(id);
    }
  }
}

export function setRoots(target: Knot.WindowTarget, roots: readonly string[]): Knot.WorkspaceInfo {
  const window = fakeWindow(target);
  window.roots = rootsFor(roots, window.roots);
  window.generation += 1;
  return workspaceInfo(window);
}

function isTrusted(uri: string) {
  const folder = checkedFileUri(uri);
  return [...state.trustedFolders].some((trusted) => folder === trusted || folder.startsWith(`${trusted}/`));
}

/** The trust requests packages made, oldest first. */
export function trustRequests(): readonly { uri: string; target: Knot.WindowTarget | undefined }[] {
  return state.trustRequests;
}

/** Trusts `folder` and everything below it, or stops trusting it. */
export function setTrusted(folder: string, trusted: boolean) {
  const key = folder.replace(/\/+$/, "");
  if (trusted) state.trustedFolders.add(key);
  else state.trustedFolders.delete(key);
}

export function windowTargets(): Knot.WindowTarget[] {
  return state.windows.map((window) => window.target);
}

export function rootsOf(target: Knot.WindowTarget): string[] {
  return fakeWindow(target).roots.map((root) => root.uri);
}

export function documentsIn(target: Knot.WindowTarget): Knot.DocumentId[] {
  return fakeWindow(target).tabs.map((tab) => tab.document);
}

export function focusedWindow() {
  return state.focused;
}

function workspaceInfo(window: FakeWindow): Knot.WorkspaceInfo {
  return { window: window.target, roots: [...window.roots], generation: window.generation };
}

const rootTargets = new WeakMap<FakeTab, Knot.ViewNodeTarget>();

export function rootTarget(window: FakeWindow, tab: FakeTab): Knot.ViewNodeTarget {
  let target = rootTargets.get(tab);
  if (target === undefined) {
    target = { window: window.target } as unknown as Knot.ViewNodeTarget;
    rootTargets.set(tab, target);
  }
  return target;
}

function viewPath(node: Knot.ViewNodeInfo, target: Knot.ViewNodeTarget): Knot.ViewNodeInfo[] | null {
  if (node.target === target) return [node];
  for (const child of node.children) {
    const path = viewPath(child, target);
    if (path !== null) return [node, ...path];
  }
  return null;
}

export function windowInfo(window: FakeWindow): Knot.WindowInfo {
  const tabs = window.tabs.map((tab) => {
    const document = state.documents.get(tab.document);
    const target = rootTarget(window, tab);
    const editorNode = {
      target,
      kind: "editor" as const,
      children: [],
      document: tab.document,
      buffer: document === undefined ? null : buffer(document),
      language: document?.language ?? "plaintext",
      readOnly: false,
    };
    if (tab.composite !== undefined) {
      return {
        target: tab.target,
        kind: "composite" as const,
        root: { target: tab.composite, kind: "composite" as const, children: [editorNode] },
        document: null,
        buffer: null,
        tool: null,
        directory: null,
      } as unknown as Knot.PresentationInfo;
    }
    return {
      target: tab.target,
      kind: "document" as const,
      root: editorNode,
      document: tab.document,
      buffer: document === undefined ? null : buffer(document),
      tool: null,
      directory: null,
    };
  });
  const selected = window.tabs[window.selected]?.target ?? null;
  const shown = window.tabs[window.selected];
  const root = shown === undefined ? null : rootTarget(window, shown);
  return {
    target: window.target,
    panes: [{ target: window.pane, tabs, selected: selected as Knot.ViewTarget }],
    currentTarget: selected,
    statusTarget: selected,
    focusedView: root,
    statusView: root,
    modal: null,
    workspace: workspaceInfo(window),
  };
}

/** The title prefix a window was given, or null. */
export function windowTitle(target: Knot.WindowTarget): string | null {
  return state.windowTitles.get(target) ?? null;
}

/** The accent color key a window was given, or null. */
export function windowAccent(target: Knot.WindowTarget): string | null {
  return state.windowAccents.get(target) ?? null;
}

/** The `documents.open` calls so far. */
export function opens(): readonly { uri: string; options: Knot.OpenDocumentOptions }[] {
  return state.opens;
}

export const documentsApi: KnotApi["documents"] = {
  track: async (listener) => {
    type Entry = { info: Knot.DocumentInfo; changed: Set<(...args: any[]) => unknown>; closed: Set<() => unknown> };
    const entries = new Map<string, Entry>();
    const open = async (info: Knot.DocumentInfo) => {
      const entry: Entry = { info, changed: new Set(), closed: new Set() };
      entries.set(info.id, entry);
      const subscribe = <F>(set: Set<F>) => (callback: F) => {
        set.add(callback);
        return disposers(async () => void set.delete(callback));
      };
      await listener(info, { onDidChange: subscribe(entry.changed), onDidClose: subscribe(entry.closed) } as Knot.TrackedDocument);
    };
    const close = async (id: string) => {
      const entry = entries.get(id);
      entries.delete(id);
      for (const callback of entry?.closed ?? []) await callback();
    };
    const handle = async (event: Knot.ApplicationEvent) => {
      if (event.type === "documentOpened" && !entries.has(event.document.id)) await open(event.document);
      else if (event.type === "documentChanged") {
        const entry = entries.get(event.document.id);
        if (entry === undefined) return open(event.document);
        const before = entry.info;
        entry.info = event.document;
        const same = before.kind === event.document.kind && before.resourceUri === event.document.resourceUri &&
          before.dirty === event.document.dirty && before.language === event.document.language;
        if (!same) for (const callback of entry.changed) await callback(event.document, before);
      } else if (event.type === "documentClosed") await close(event.document);
    };
    state.listeners.push(handle);
    for (const document of [...state.documents.values()]) await open(documentInfo(document));
    return disposers(async () => {
      state.listeners = state.listeners.filter((candidate) => candidate !== handle);
      for (const id of [...entries.keys()]) await close(id);
    });
  },
  list: async () => [...state.documents.values()].map(documentInfo),
  get: async (id) => {
    const document = state.documents.get(id);
    return document === undefined ? null : documentInfo(document);
  },
  open: async (uri, options = {}) => {
    maybeFail("documents.open");
    state.opens.push({ uri, options });
    let document = [...state.documents.values()].find((candidate) => candidate.resourceUri === uri);
    document ??= state.documents.get(addDocument({ uri, text: state.files.get(uri) ?? "" }))!;
    return presentIn(destinationWindow(options.target), document);
  },
  load: async (uri) => {
    maybeFail("documents.load");
    let document = [...state.documents.values()].find((candidate) => candidate.resourceUri === uri);
    document ??= state.documents.get(addDocument({ uri, text: state.files.get(uri) ?? "" }))!;
    return documentInfo(document);
  },
  createUntitled: notFaked("documents.createUntitled"),
  reload: notFaked("documents.reload"),
  save: notFaked("documents.save"),
  present: async (id, options = {}) => {
    maybeFail("documents.present");
    const document = state.documents.get(id);
    if (document === undefined) throw hostError("DocumentNotFound");
    return presentIn(destinationWindow(options.target), document);
  },
  setLanguage: async (id, language) => {
    const document = state.documents.get(id);
    if (document === undefined) throw hostError("DocumentNotFound");
    // The fake neither detects nor checks registration.
    document.language = language ?? "plaintext";
  },
  symbols: notFaked("documents.symbols"),
  textObjects: notFaked("documents.textObjects"),
  textObjectNeighbors: notFaked("documents.textObjectNeighbors"),
  onDidChangeSymbols: notFaked("documents.onDidChangeSymbols"),
};

export const windowsApi: KnotApi["windows"] = {
  list: async () => state.windows.map(windowInfo),
  findView: (window, target) => {
    if ((target as { window: unknown }).window !== window.target) return null;
    for (const pane of window.panes) {
      for (const tab of pane.tabs) {
        const path = viewPath(tab.root, target as Knot.ViewNodeTarget);
        if (tab.target === target) return { view: tab.root, parents: [], tab, pane };
        if (path !== null) {
          return { view: path[path.length - 1]!, parents: path.slice(0, -1).reverse(), tab, pane };
        }
      }
    }
    const unlisted = unlistedComposites.get(target);
    if (unlisted === undefined || unlisted.closed) return null;
    const view = { target, kind: "composite", children: [], document: null, buffer: null, language: null } as unknown as Knot.ViewNodeInfo;
    const tab = { target, kind: "composite", root: view, document: null, buffer: null, tool: null, directory: null } as unknown as Knot.PresentationInfo;
    return { view, parents: [], tab, pane: window.panes[0]! };
  },
  get: async (target) => {
    const window = state.windows.find((candidate) => candidate.target === target);
    return window === undefined ? null : windowInfo(window);
  },
  open: async (options = {}) => {
    maybeFail("windows.open");
    const target = openWindow({ roots: options.roots ?? [] });
    state.focused = target;
    return windowInfo(fakeWindow(target));
  },
  focus: async (target) => {
    fakeWindow(target);
    state.focused = target;
  },
  setTitle: async (text, { window }) => {
    fakeWindow(window);
    if (text === null) state.windowTitles.delete(window);
    else state.windowTitles.set(window, text);
  },
  setAccent: async (color, { window }) => {
    fakeWindow(window);
    if (color === null) state.windowAccents.delete(window);
    else state.windowAccents.set(window, color);
  },
};

export const workspacesApi: KnotApi["workspaces"] = {
  get: async (target) => {
    const window = state.windows.find((candidate) => candidate.target === target);
    return window === undefined ? null : workspaceInfo(window);
  },
  openFolder: async (uri, options = {}) => {
    maybeFail("workspaces.openFolder");
    const target = options.target ?? state.windows[0]?.target;
    if (target === undefined) throw hostError("ContextUnavailable");
    return setRoots(target, [uri]);
  },
  replaceRoots: async (roots, options = {}) => {
    maybeFail("workspaces.replaceRoots");
    const target = options.target ?? state.windows[0]?.target;
    if (target === undefined) throw hostError("ContextUnavailable");
    return setRoots(target, roots);
  },
  pickFolder: async (options) => prompt("pickFolder", options),
  isTrusted: async (uri) => isTrusted(uri),
  // The fake user answers a trust request with the decision setTrusted made.
  requestTrust: async (uri, options) => {
    state.trustRequests.push({ uri, target: options?.target });
    return isTrusted(uri);
  },
};

export const folderConfigApi: KnotApi["folderConfig"] = { root: async () => null };
