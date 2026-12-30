import type { PaneTarget, ViewNodeInfo, ViewNodeTarget, ViewTarget, WindowTarget } from "knot";
import { bufferFor } from "./buffers.js";
import { hostError } from "./errors.js";
import { isObject, record } from "./values.js";

/** Whether `target` is a target object registered in `table`. */
export function isLive(table: WeakMap<object, unknown>, target: unknown): boolean {
  return typeof target === "object" && target !== null && table.has(target);
}

const liveWindows = new WeakMap<object, Native>();
const livePanes = new WeakMap<object, Native>();
export const livePresentations = new WeakMap<object, Native>();
const windowTargets = new Map<Native, WindowTarget>();
const panesByKey = new Map<string, PaneTarget>();
const presentationsByKey = new Map<string, ViewTarget>();
export const liveViewNodes = new WeakMap<object, Native>();
const viewNodesByKey = new Map<string, ViewNodeTarget>();

export function windowTarget(value: Native): WindowTarget {
  let target = windowTargets.get(value.window);
  if (!target) {
    // The brand in the declaration is type-level only; a target is a bare frozen object.
    target = Object.freeze({}) as WindowTarget;
    liveWindows.set(target, value);
    windowTargets.set(value.window, target);
  }
  return target;
}
function paneTarget(value: Native): PaneTarget {
  const key = `${value.window.window}/${value.workbench}/${value.pane}`;
  let target = panesByKey.get(key);
  if (!target) {
    target = Object.freeze({ window: windowTarget(value.window) }) as PaneTarget;
    livePanes.set(target, value);
    panesByKey.set(key, target);
  }
  return target;
}
export function presentationTarget(value: Native): ViewTarget {
  const key = `${value.pane.window.window}/${value.pane.workbench}/${value.pane.pane}/${value.tab}/${value.presentation}`;
  let target = presentationsByKey.get(key);
  if (!target) {
    const pane = paneTarget(value.pane);
    target = Object.freeze({ window: pane.window, pane }) as ViewTarget;
    livePresentations.set(target, value);
    presentationsByKey.set(key, target);
  }
  return target;
}
export function viewNodeTarget(value: Native): ViewNodeTarget {
  const key = `${value.window.window}/${value.view}`;
  let target = viewNodesByKey.get(key);
  if (!target) {
    target = Object.freeze({ window: windowTarget(value.window) }) as ViewNodeTarget;
    liveViewNodes.set(target, value);
    viewNodesByKey.set(key, target);
  }
  return target;
}
function viewNodeFromNative(node: Native): ViewNodeInfo {
  return Object.freeze({
    target: viewNodeTarget(node.target), kind: node.kind,
    children: Object.freeze(node.children.map(viewNodeFromNative)),
    document: node.document, buffer: node.buffer === null ? null : bufferFor(node.buffer),
    language: node.language, readOnly: node.readOnly,
  });
}
export function windowAuthority(target: unknown) {
  const value = isObject(target) ? liveWindows.get(target) : undefined;
  if (!value) hostError("InvalidTarget");
  return value.window;
}
export function optionalWindowAuthority(target: unknown) {
  return target == null ? null : windowAuthority(target);
}
export function documentFromNative(value: Native) {
  return Object.freeze({ ...value, buffer: bufferFor(value.buffer) });
}
export function workspaceFromNative(value: Native) {
  return Object.freeze({ window: windowTarget(value.window), generation: value.generation,
    roots: Object.freeze(value.roots.map((root: Native) => Object.freeze(root))) });
}
export function windowFromNative(value: Native) {
  return Object.freeze({ target: windowTarget(value.target),
    currentTarget: value.currentTarget === null ? null : presentationTarget(value.currentTarget),
    statusTarget: value.statusTarget === null ? null : presentationTarget(value.statusTarget),
    focusedView: value.focusedView === null ? null : viewNodeTarget(value.focusedView),
    statusView: value.statusView === null ? null : viewNodeTarget(value.statusView),
    modal: value.modal === null ? null : viewNodeFromNative(value.modal),
    workspace: workspaceFromNative(value.workspace),
    panes: Object.freeze(value.panes.map((pane: Native) => Object.freeze({
      target: paneTarget(pane.target), selected: presentationTarget(pane.selected),
      tabs: Object.freeze(pane.tabs.map(presentationFromNative)),
    }))),
  });
}
export function presentationFromNative(tab: Native) {
  return Object.freeze({
    target: presentationTarget(tab.target), kind: tab.kind, root: viewNodeFromNative(tab.root),
    document: tab.document,
    buffer: tab.buffer === null ? null : bufferFor(tab.buffer), tool: tab.tool,
    directory: tab.directory,
  });
}
export function destinationAuthority(options?: unknown) {
  if (options === undefined) return null;
  const target = record(options, "destination options must be an object").target;
  if (target === undefined) return null;
  if (!isObject(target)) hostError("InvalidTarget");
  const window = liveWindows.get(target);
  if (window) return { kind: "window" as const, window: window.window };
  const pane = livePanes.get(target);
  if (pane) return { kind: "pane" as const, window: pane.window.window, workbench: pane.workbench, pane: pane.pane };
  const view = livePresentations.get(target);
  if (view) return { kind: "view" as const, window: view.pane.window.window, workbench: view.pane.workbench,
    pane: view.pane.pane, tab: view.tab, presentation: view.presentation };
  hostError("InvalidTarget");
}
export function documentPresentationFromNative(value: Native) {
  const presentation = value.presentation;
  return Object.freeze({ document: documentFromNative(value.document),
    presentation: Object.freeze({ target: presentationTarget(presentation.target), kind: presentation.kind, tool: null, directory: null,
      root: viewNodeFromNative(presentation.root),
      document: presentation.document, buffer: bufferFor(presentation.buffer) }) });
}
