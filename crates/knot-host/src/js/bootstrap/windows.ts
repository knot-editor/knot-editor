import type { ViewNodeInfo, ViewNodeTarget, WindowInfo } from "knot";
import { ownership } from "./ownership.js";
import { callable, registerCallable, request } from "./requests.js";
import {
  documentFromNative, presentationTarget, windowAuthority, windowFromNative, windowTarget, workspaceFromNative,
} from "./targets.js";
import {
  arrayItems, expectFunction, type Fn, isObject, type Opts, record, validateJsonValue,
} from "./values.js";

export function findView(window: unknown, target: unknown) {
  const info = window as WindowInfo;
  if (!isObject(info) || !Array.isArray(info.panes)) throw new TypeError("findView takes a window info");
  if (!isObject(target) || (target as { window?: unknown }).window !== info.target) return null;
  for (const pane of info.panes) {
    for (const tab of pane.tabs) {
      if (tab.target === target) return Object.freeze({ view: tab.root, parents: Object.freeze([]), tab, pane });
      const path = pathTo(tab.root, target as ViewNodeTarget);
      if (path !== null) {
        const view = path[path.length - 1]!;
        return Object.freeze({ view, parents: Object.freeze(path.slice(0, -1).reverse()), tab, pane });
      }
    }
  }
  return null;
}
function pathTo(node: ViewNodeInfo, target: ViewNodeTarget): ViewNodeInfo[] | null {
  if (node.target === target) return [node];
  for (const child of node.children) {
    const path = pathTo(child, target);
    if (path !== null) return [node, ...path];
  }
  return null;
}
export async function listWindows() {
  return Object.freeze((await request("listWindows")).map(windowFromNative));
}

export async function getWindow(target: unknown) {
  const value = await request("getWindow", { target: windowAuthority(target) });
  return value === null ? null : windowFromNative(value);
}
export function workspaceDestination(options?: Opts) {
  if (options === undefined) return null;
  const target = record(options, "workspace options must be an object").target;
  return target === undefined ? null : windowAuthority(target);
}
export async function openFolder(uri: Native, options?: Opts) {
  return workspaceFromNative(await request("openFolder", { uri, target: workspaceDestination(options) }));
}
export async function replaceWorkspaceRoots(roots: Native, options?: Opts) {
  return workspaceFromNative(await request("replaceWorkspaceRoots", { roots, target: workspaceDestination(options) }));
}

export async function openWindow(options?: Opts) {
  const { roots }: Opts = options === undefined ? {} : record(options, "window options must be an object");
  return windowFromNative(await request("openWindow", { roots }));
}
export async function focusWindow(target: unknown) {
  await request("focusWindow", { target: windowAuthority(target) });
}
export async function setWindowTitle(text: Native, scope: unknown) {
  const target = windowAuthority(record(scope, "window title scope must be an object").window);
  await request("setWindowTitle", { target, text });
}
export async function setWindowAccent(color: Native, scope: unknown) {
  const target = windowAuthority(record(scope, "window accent scope must be an object").window);
  await request("setWindowAccent", { target, color });
}
export async function replaceWindows(options: Opts) {
  const { suspend, windows, release, focus }: Opts = record(options, "replaceWindows requires options");
  const value = await request("replaceWindows", {
    suspend, windows, release: release == null ? null : arrayItems(release, windowAuthority), focus,
  });
  return Object.freeze({
    protected: value.protected,
    windows: Object.freeze(value.windows.map((window: Native) => Object.freeze({
      window: windowTarget(window.window),
      entries: Object.freeze(window.entries.map((entry: Native) => Object.freeze(entry))),
      layout: window.layout,
    }))),
  });
}
export async function captureLayout(target: unknown) {
  return validateJsonValue(await request("captureLayout", { target: windowAuthority(target) })) as Native;
}
export async function getWorkspace(target: unknown) {
  const value = await request("getWorkspace", { target: windowAuthority(target) });
  return value === null ? null : workspaceFromNative(value);
}

const applicationListeners = new Map<number, Fn>();
function applicationSnapshotFromNative(value: Native) {
  return Object.freeze({
    documents: Object.freeze(value.documents.map(documentFromNative)),
    windows: Object.freeze(value.windows.map(windowFromNative)),
    activeWindow: value.activeWindow === null ? null : windowTarget(value.activeWindow),
    activeTarget: value.activeTarget === null ? null : presentationTarget(value.activeTarget),
    notifications: noticesFromNative(value.notifications),
    launched: value.launched,
  });
}
function noticesFromNative(notices: Native) {
  return Object.freeze(notices.map((notice: Native) => Object.freeze({
    ...notice,
    actions: Object.freeze(notice.actions.map((action: Native) => Object.freeze(action))),
    target: notice.target === null ? null : windowTarget(notice.target),
  })));
}
export async function observeWorkbench(listener: unknown) {
  expectFunction(listener, "observe requires a listener");
  const value = await registerCallable(
    (value: Native) => applicationListeners.set(value.subscription, listener),
    () => request("observeWorkbench"));
  const owned = ownership(() => applicationListeners.delete(value.subscription),
    () => request("unobserveWorkbench", { subscription: value.subscription }));
  return Object.freeze({ snapshot: applicationSnapshotFromNative(value.snapshot), watermark: value.watermark,
    [Symbol.asyncDispose]: () => owned.dispose() });
}
globalThis.__knotDispatchApplicationChange = async (subscription, value) => {
  const listener = await callable(applicationListeners, subscription);
  if (!listener) return;
  let payload;
  switch (value.type) {
    case "documentOpened": case "documentChanged": payload = { document: documentFromNative(value.document) }; break;
    case "documentMoved": payload = { document: documentFromNative(value.document), from: value.from }; break;
    case "documentClosed": payload = { document: value.document }; break;
    case "windowOpened": case "presentationsChanged": payload = { window: windowFromNative(value.window) }; break;
    case "windowClosed": case "viewStateChanged": payload = { window: windowTarget(value.window) }; break;
    case "launched": case "trustChanged": payload = {}; break;
    case "notificationsChanged": payload = { notifications: noticesFromNative(value.notifications) }; break;
    case "workspaceChanged": payload = { workspace: workspaceFromNative(value.workspace) }; break;
    case "activeTargetChanged": payload = {
      activeWindow: value.activeWindow === null ? null : windowTarget(value.activeWindow),
      activeTarget: value.activeTarget === null ? null : presentationTarget(value.activeTarget),
    }; break;
    default: throw new Error("unknown application event");
  }
  await listener(Object.freeze({ type: value.type, sequence: value.sequence, ...payload }));
};
