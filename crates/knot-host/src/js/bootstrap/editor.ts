import { lineItems } from "./buffers.js";
import { compositeLayoutJson, compositeToolbar } from "./composites.js";
import { annotation, blockRows, viewDecoration } from "./contributions.js";
import { hostError } from "./errors.js";
import { dispatchModal } from "./modals.js";
import { disposableHandle, ownership } from "./ownership.js";
import { inTurn, registerCallable, request, whenRegistered } from "./requests.js";
import { liveViewNodes } from "./targets.js";
import {
  arrayItems, expectFunction, expectRecord, type Fn, historyEntries, isNonNegativeInteger, isObject, type Opts,
  type Rec, revision, safeInteger, string,
} from "./values.js";
import { dispatchTreeSelection, dispatchViewShown } from "./views.js";

function barId(value: unknown) {
  if (typeof value !== "string" || value === "") throw new TypeError("bar id must be a non-empty string");
  return value;
}
function popoverId(value: unknown) {
  if (typeof value !== "string" || value === "") throw new TypeError("popover id must be a non-empty string");
  return value;
}
function popoverAnchor(value: unknown) {
  expectRecord(value, "popover anchor must be an object");
  const { start, end } = value;
  if (typeof start !== "number" || typeof end !== "number" ||
      !Number.isSafeInteger(start) || !Number.isSafeInteger(end) || start < 0 || start >= end) {
    throw new TypeError("a popover anchor needs a non-negative safe integer start below its end");
  }
  return [start, end];
}
function zoneId(value: unknown) {
  if (typeof value !== "string" || value === "") throw new TypeError("zone id must be a non-empty string");
  return value;
}
function barCommand(value: unknown) {
  expectRecord(value, "bar command must be an object");
  const name = string(value.name, "bar command name must be a string");
  if (name === "") throw new TypeError("bar command name must not be empty");
  return { name, arguments: value.arguments ?? null };
}
function barControl(value: unknown, kind: unknown) {
  expectRecord(value, `bar ${kind} must be an object`);
  const tooltip = value.tooltip ?? null;
  if (tooltip !== null && typeof tooltip !== "string") throw new TypeError(`bar ${kind} tooltip must be a string`);
  const icon = value.icon;
  if (typeof icon !== "string" && (icon === null || typeof icon !== "object")) {
    throw new TypeError(`bar ${kind} icon must be an icon reference`);
  }
  return {
    id: string(value.id, `bar ${kind} id must be a string`),
    icon,
    tooltip,
    command: barCommand(value.command),
  };
}
function barList(value: unknown, name: unknown) {
  const list = value ?? [];
  if (!Array.isArray(list)) throw new TypeError(`bar ${name} must be an array`);
  return list;
}
function barValue(value: unknown) {
  expectRecord(value, "bar must be an object");
  const fields = barList(value.fields, "fields");
  const message = value.message ?? null;
  if (message !== null && typeof message !== "string") throw new TypeError("bar message must be a string or null");
  return {
    fields: fields.map((field) => {
      expectRecord(field, "bar field must be an object");
      const placeholder = field.placeholder ?? "";
      const text = string(field.text ?? "", "bar field text must be a string");
      return {
        id: string(field.id, "bar field id must be a string"),
        placeholder: string(placeholder, "bar field placeholder must be a string"),
        history: historyEntries(field.history),
        text: text.replace(/[\r\n]/g, ""),
      };
    }),
    toggles: barList(value.toggles, "toggles").map((toggle) => {
      const control = barControl(toggle, "toggle");
      const active = toggle.active ?? false;
      if (typeof active !== "boolean") throw new TypeError("bar toggle active must be a boolean");
      return { ...control, active };
    }),
    buttons: barList(value.buttons, "buttons").map((button) => barControl(button, "button")),
    message,
  };
}
function foldRange(value: unknown, hidden = false) {
  expectRecord(value, "fold range must be an object");
  const { start, end } = value;
  if (typeof start !== "number" || typeof end !== "number" ||
      !Number.isSafeInteger(start) || !Number.isSafeInteger(end) || start < 0 ||
      (hidden ? start > end : start >= end)) {
    throw new TypeError(hidden
      ? "a hidden fold needs a non-negative safe integer start that is not past its end"
      : "a fold needs a non-negative safe integer start below its end");
  }
  return [start, end];
}
function foldHidden(options: unknown) {
  if (options === undefined) return false;
  expectRecord(options, "fold options must be an object");
  if (options.hidden !== undefined && typeof options.hidden !== "boolean") {
    throw new TypeError("fold option hidden must be a boolean");
  }
  return options.hidden === true;
}

function selectionFromNative(value: Native) {
  const selection: Native = { anchor: value.anchor, caret: value.caret };
  if (value.lines !== undefined) {
    selection.line = value.line;
    selection.lines = lineItems(value.lines);
  }
  return Object.freeze(selection);
}

function linesOption(options?: Opts) {
  if (options?.lines === undefined) return null;
  const lines = options.lines;
  if (!isNonNegativeInteger(lines)) throw new TypeError("lines must be a non-negative safe integer");
  return lines;
}

export function editorFor(authority: Native) {
  return Object.freeze({
    async selection(options?: Opts) {
      return selectionFromNative(await request("editorSelection", authority, linesOption(options)));
    },
    async preparePaste(text: unknown, range: unknown) {
      if (typeof text !== "string") throw new TypeError("text must be a string");
      if (range === undefined) return await request("editorPreparePaste", authority, text, null, null);
      if (!Array.isArray(range) || range.length !== 2) throw new TypeError("range must be a [start, end] pair");
      return await request("editorPreparePaste", authority, text, safeInteger(range[0]), safeInteger(range[1]));
    },
    async setSelection(selection: unknown, options?: Opts) {
      expectRecord(selection, "selection must be an object");
      const anchor = safeInteger(selection.anchor);
      const caret = safeInteger(selection.caret);
      const reveal = options?.reveal ?? "nearest";
      if (reveal !== "nearest" && reveal !== "center" && reveal !== "always-center" && reveal !== "top" && reveal !== "bottom") {
        throw new TypeError('reveal must be "nearest", "center", "always-center", "top" or "bottom"');
      }
      const jump = options?.jump;
      if (jump !== undefined && typeof jump !== "boolean") throw new TypeError("jump must be a boolean");
      await request("editorSetSelection", authority, anchor, caret, reveal, jump ?? null);
    },
    async viewport() {
      const value = await request("editorViewport", authority);
      return Object.freeze({ first: value.first, rows: value.rows, top: value.top, line: value.line });
    },
    async rowAt(row: unknown) {
      if (!isNonNegativeInteger(row)) throw new TypeError("row must be a non-negative safe integer");
      const value = await request("editorRowAt", authority, row);
      return Object.freeze({ line: value.line, column: value.column });
    },
    async rowOf(line: unknown, column: unknown) {
      if (!isNonNegativeInteger(line)) throw new TypeError("line must be a non-negative safe integer");
      if (!isNonNegativeInteger(column)) throw new TypeError("column must be a non-negative safe integer");
      return request("editorRowOf", authority, line, column);
    },
    async cellsBefore(line: unknown, column: unknown) {
      if (!isNonNegativeInteger(line)) throw new TypeError("line must be a non-negative safe integer");
      if (!isNonNegativeInteger(column)) throw new TypeError("column must be a non-negative safe integer");
      return request("editorCellsBefore", authority, line, column);
    },
    async columnAtCells(line: unknown, cells: unknown) {
      if (!isNonNegativeInteger(line)) throw new TypeError("line must be a non-negative safe integer");
      if (!isNonNegativeInteger(cells)) throw new TypeError("cells must be a non-negative safe integer");
      return request("editorColumnAtCells", authority, line, cells);
    },
    async fold(range: unknown, options?: unknown) {
      const hidden = foldHidden(options);
      const [start, end] = foldRange(range, hidden);
      await request("editorFold", authority, start, end, hidden);
    },
    async unfold(range: unknown) {
      const [start, end] = foldRange(range);
      await request("editorUnfold", authority, start, end);
    },
    async folds() {
      const folds = await request("editorFolds", authority);
      return Object.freeze(folds.map(({ start, end, hidden }: Native) => Object.freeze({ start, end, hidden })));
    },
    async foldRegions() {
      const regions = await request("editorFoldRegions", authority);
      return Object.freeze(regions.map(({ start, end }: Native) => Object.freeze({ start, end })));
    },
    async scrollBy(rows: unknown) {
      if (!Number.isSafeInteger(rows)) throw new TypeError("rows must be a safe integer");
      await request("editorScrollBy", authority, rows);
    },
    async scrollTo(row: unknown) {
      if (typeof row !== "number" || !Number.isFinite(row) || row < 0) {
        throw new TypeError("row must be a non-negative finite number");
      }
      await request("editorScrollTo", authority, row);
    },
    async scrollToLine(line: unknown) {
      if (typeof line !== "number" || !Number.isFinite(line) || line < 0) {
        throw new TypeError("line must be a non-negative finite number");
      }
      await request("editorScrollToLine", authority, line);
    },
    async setKeyContext(name: unknown, active: unknown) {
      if (typeof name !== "string" || name === "") {
        throw new TypeError("key context must be a non-empty string");
      }
      if (typeof active !== "boolean") throw new TypeError("active must be a boolean");
      await request("editorSetKeyContext", authority, name, active);
    },
    async setDecorations(items: unknown, options?: Opts) {
      const converted = arrayItems(items, viewDecoration);
      await request("editorSetDecorations", authority, converted, revision(options));
    },
    async setBlocks(blocks: unknown) {
      const converted = arrayItems(blocks, blockRows);
      await request("editorSetBlocks", authority, JSON.stringify(converted));
    },
    async setAnnotations(items: unknown) {
      const converted = arrayItems(items, annotation);
      await request("editorSetAnnotations", authority, JSON.stringify(converted));
    },
    async setCursorStyle(style: unknown) {
      if (style !== null && style !== "bar" && style !== "block" && style !== "underline") {
        throw new TypeError('cursor style must be "bar", "block", "underline" or null');
      }
      await request("editorSetCursorStyle", authority, style);
    },
    async openBar(id: unknown, bar: unknown) {
      await request("editorOpenBar", authority, barId(id), barValue(bar));
    },
    async closeBar(id: unknown) {
      await request("editorCloseBar", authority, barId(id));
    },
    async openPopover(id: unknown, popover: unknown) {
      expectRecord(popover, "popover must be an object");
      const [start, end] = popoverAnchor(popover.anchor);
      const { width, toolbar, focus, view } = popover;
      if (view !== undefined && (typeof view !== "string" || view === "")) {
        throw new TypeError("popover view must be a view ID");
      }
      if (focus !== undefined && typeof focus !== "boolean") throw new TypeError("popover focus must be a boolean");
      if (width !== undefined && width !== "editor") {
        const given = isObject(width) ? width : {};
        const pixels = (given as Rec).pixels;
        if (Object.keys(given).length !== 1 || typeof pixels !== "number" || !Number.isFinite(pixels) || pixels <= 0) {
          throw new TypeError('popover width must be "editor" or { pixels } with a positive number');
        }
      }
      const options = JSON.stringify({
        ...(view === undefined ? {} : { view }),
        ...(width === undefined ? {} : { width }),
        ...(focus === undefined ? {} : { focus }),
        toolbar: JSON.parse(toolbar === undefined ? "[]" : compositeToolbar(toolbar)),
      });
      await request("editorOpenPopover", authority, popoverId(id), start, end, options, compositeLayoutJson(popover.layout, "popover"));
    },
    async closePopover(id: unknown) {
      await request("editorClosePopover", authority, popoverId(id));
    },
    async openZone(id: unknown, zone: unknown) {
      expectRecord(zone, "zone must be an object");
      const { line, toolbar, focus, gutter, view } = zone;
      if (view !== undefined && (typeof view !== "string" || view === "")) {
        throw new TypeError("zone view must be a view ID");
      }
      if (typeof line !== "number" || !Number.isSafeInteger(line) || line < 0) {
        throw new TypeError("a zone line must be a non-negative safe integer");
      }
      if (focus !== undefined && typeof focus !== "boolean") throw new TypeError("zone focus must be a boolean");
      if (gutter !== undefined && (typeof gutter !== "string" || gutter === "")) {
        throw new TypeError("zone gutter must be a color key");
      }
      const options = JSON.stringify({
        ...(view === undefined ? {} : { view }),
        ...(focus === undefined ? {} : { focus }),
        ...(gutter === undefined ? {} : { gutter }),
        toolbar: JSON.parse(toolbar === undefined ? "[]" : compositeToolbar(toolbar)),
      });
      await request("editorOpenZone", authority, zoneId(id), line, options, compositeLayoutJson(zone.layout, "popover"));
    },
    async closeZone(id: unknown) {
      await request("editorCloseZone", authority, zoneId(id));
    },
    async focus() {
      await request("editorFocus", authority);
    },
    async focusBarField(id: unknown, field: unknown, options?: Opts) {
      const text = options?.text ?? null;
      if (text !== null && typeof text !== "string") throw new TypeError("bar field text must be a string");
      await request("editorFocusBarField", authority, barId(id), string(field, "bar field id must be a string"), text);
    },
    async barFields(id: unknown) {
      return Object.freeze(await request("editorBarFields", authority, barId(id)));
    },
    async beginUndoGroup() {
      const group = await request("editorBeginUndoGroup", authority);
      const owned = ownership(() => {}, () => request("editorEndUndoGroup", group));
      return disposableHandle(owned);
    },
    async record() {
      const id = await request("editorBeginRecording", authority);
      let ended;
      const end = () => (ended ??= request("editorEndRecording", id));
      const owned = ownership(() => {}, () => end());
      let finished = false;
      return Object.freeze({
        async stop() {
          if (finished) return Object.freeze([]);
          finished = true;
          const entries = await end();
          await owned.dispose();
          return Object.freeze(entries.map((entry: unknown) => Object.freeze(entry)));
        },
        [Symbol.asyncDispose]() {
          finished = true;
          return owned.dispose();
        },
      });
    },
    async viewState() {
      const value = await request("editorViewState", authority);
      return Object.freeze({ anchor: value.anchor, caret: value.caret, top: value.top, scrollX: value.scrollX });
    },
    async restoreViewState(state: unknown) {
      expectRecord(state, "view state must be an object");
      const scrollX = state.scrollX;
      if (typeof scrollX !== "number" || !Number.isFinite(scrollX)) {
        throw new TypeError("view state scrollX must be a finite number");
      }
      await request("editorRestoreViewState", authority, safeInteger(state.anchor),
        safeInteger(state.caret), safeInteger(state.top), scrollX);
    },
  });
}

type EditorEntry = {
  closed: boolean;
  listeners: Set<Fn>;
  selectionListeners: Map<Fn, number | null>;
  watching: Promise<unknown> | null;
  barListeners: Set<Fn>;
  watchingBars: Promise<unknown> | null;
  popoverListeners: Set<Fn>;
  watchingPopovers: Promise<unknown> | null;
  zoneListeners: Set<Fn>;
  watchingZones: Promise<unknown> | null;
  foldListeners: Set<Fn>;
  watchingFolds: Promise<unknown> | null;
  viewportListeners: Set<Fn>;
  watchingViewport: Promise<unknown> | null;
  selectionTurn?: Promise<unknown>;
  barsTurn?: Promise<unknown>;
  popoversTurn?: Promise<unknown>;
  zonesTurn?: Promise<unknown>;
  foldsTurn?: Promise<unknown>;
  viewportTurn?: Promise<unknown>;
};
const editorHandles = new Map<Native, EditorEntry>();

export async function openEditor(target: unknown) {
  const view = isObject(target) ? liveViewNodes.get(target) : undefined;
  if (!view) hostError("InvalidTarget");
  const authority = await request("openEditor", view.window.window, view.view);
  const entry: EditorEntry = {
    closed: false, listeners: new Set(), selectionListeners: new Map(), watching: null,
    barListeners: new Set(), watchingBars: null,
    popoverListeners: new Set(), watchingPopovers: null,
    zoneListeners: new Set(), watchingZones: null,
    foldListeners: new Set(), watchingFolds: null,
    viewportListeners: new Set(), watchingViewport: null,
  };
  editorHandles.set(authority, entry);
  const owned = ownership(() => {
    editorHandles.delete(authority);
    entry.listeners.clear();
    entry.selectionListeners.clear();
    entry.barListeners.clear();
    entry.popoverListeners.clear();
    entry.zoneListeners.clear();
    entry.foldListeners.clear();
    entry.viewportListeners.clear();
  }, () => request("releaseEditor", authority));
  return Object.freeze({
    ...editorFor(authority),
    onDidClose(listener: unknown) {
      expectFunction(listener, "onDidClose requires a listener");
      if (entry.closed) {
        (globalThis as unknown as { queueMicrotask(callback: () => void): void }).queueMicrotask(() => listener());
        return disposableHandle({ dispose: async () => {} });
      }
      entry.listeners.add(listener);
      return disposableHandle({ dispose: async () => { entry.listeners.delete(listener); } });
    },
    async onDidChangeSelection(listener: unknown, options?: Opts) {
      expectFunction(listener, "onDidChangeSelection requires a listener");
      const lines = linesOption(options);
      owned.assertActive();
      await registerCallable(() => entry.selectionListeners.set(listener, lines), async () => {
        entry.watching ??= request("watchEditorSelection", authority);
        try { await entry.watching; } catch (error) { entry.watching = null; throw error; }
      });
      return disposableHandle({ dispose: async () => { entry.selectionListeners.delete(listener); } });
    },
    async onDidEditBar(listener: unknown) {
      expectFunction(listener, "onDidEditBar requires a listener");
      owned.assertActive();
      await registerCallable(() => entry.barListeners.add(listener), async () => {
        entry.watchingBars ??= request("watchEditorBars", authority);
        try { await entry.watchingBars; } catch (error) { entry.watchingBars = null; throw error; }
      });
      return disposableHandle({ dispose: async () => { entry.barListeners.delete(listener); } });
    },
    async onDidClosePopover(listener: unknown) {
      expectFunction(listener, "onDidClosePopover requires a listener");
      owned.assertActive();
      await registerCallable(() => entry.popoverListeners.add(listener), async () => {
        entry.watchingPopovers ??= request("watchEditorPopovers", authority);
        try { await entry.watchingPopovers; } catch (error) { entry.watchingPopovers = null; throw error; }
      });
      return disposableHandle({ dispose: async () => { entry.popoverListeners.delete(listener); } });
    },
    async onDidCloseZone(listener: unknown) {
      expectFunction(listener, "onDidCloseZone requires a listener");
      owned.assertActive();
      await registerCallable(() => entry.zoneListeners.add(listener), async () => {
        entry.watchingZones ??= request("watchEditorZones", authority);
        try { await entry.watchingZones; } catch (error) { entry.watchingZones = null; throw error; }
      });
      return disposableHandle({ dispose: async () => { entry.zoneListeners.delete(listener); } });
    },
    async onDidChangeFolds(listener: unknown) {
      expectFunction(listener, "onDidChangeFolds requires a listener");
      owned.assertActive();
      await registerCallable(() => entry.foldListeners.add(listener), async () => {
        entry.watchingFolds ??= request("watchEditorFolds", authority);
        try { await entry.watchingFolds; } catch (error) { entry.watchingFolds = null; throw error; }
      });
      return disposableHandle({ dispose: async () => { entry.foldListeners.delete(listener); } });
    },
    async onDidChangeViewport(listener: unknown) {
      expectFunction(listener, "onDidChangeViewport requires a listener");
      owned.assertActive();
      await registerCallable(() => entry.viewportListeners.add(listener), async () => {
        entry.watchingViewport ??= request("watchEditorViewport", authority);
        try { await entry.watchingViewport; } catch (error) { entry.watchingViewport = null; throw error; }
      });
      return disposableHandle({ dispose: async () => { entry.viewportListeners.delete(listener); } });
    },
    [Symbol.asyncDispose]: () => owned.dispose(),
  });
}

globalThis.__knotDispatchEditorEvent = async (authority, kind) => {
  if (kind === "modal") return dispatchModal(authority);
  if (kind === "treeSelection") return dispatchTreeSelection(authority);
  if (kind === "viewShown") return dispatchViewShown(authority);
  const entry = editorHandles.get(authority);
  if (!entry) return;
  if (kind === "selection") {
    return inTurn(entry, "selectionTurn", async () => {
      await whenRegistered(() => entry.selectionListeners.size > 0);
      return dispatchSelection(authority, entry);
    });
  }
  if (kind === "bars") {
    return inTurn(entry, "barsTurn", async () => {
      await whenRegistered(() => entry.barListeners.size > 0);
      return dispatchBars(authority, entry);
    });
  }
  if (kind === "popovers") {
    return inTurn(entry, "popoversTurn", async () => {
      await whenRegistered(() => entry.popoverListeners.size > 0);
      return dispatchPopovers(authority, entry);
    });
  }
  if (kind === "folds") {
    return inTurn(entry, "foldsTurn", async () => {
      await whenRegistered(() => entry.foldListeners.size > 0);
      return dispatchFolds(authority, entry);
    });
  }
  if (kind === "viewport") {
    return inTurn(entry, "viewportTurn", async () => {
      await whenRegistered(() => entry.viewportListeners.size > 0);
      return dispatchViewport(authority, entry);
    });
  }
  if (kind === "zones") {
    return inTurn(entry, "zonesTurn", async () => {
      await whenRegistered(() => entry.zoneListeners.size > 0);
      return dispatchZones(authority, entry);
    });
  }
  if (kind === "closed") {
    editorHandles.delete(authority);
    entry.closed = true;
    const listeners = [...entry.listeners];
    entry.listeners.clear();
    const results = await Promise.allSettled(listeners.map((listener) => listener()));
    const failure = results.find((result) => result.status === "rejected");
    if (failure) throw failure.reason;
  }
};

async function dispatchSelection(authority: Native, entry: EditorEntry) {
  // Acknowledge first, so changes during the listeners queue one more turn.
  // The turn reads the widest window any listener asked for.
  const wanted = [...entry.selectionListeners.values()].filter((lines): lines is number => lines !== null);
  const selection = await request("acknowledgeEditorSelection", authority,
    wanted.length === 0 ? null : Math.max(...wanted));
  if (selection === null) return;
  const event = selectionFromNative(selection);
  const listeners = [...entry.selectionListeners.keys()];
  const results = await Promise.allSettled(listeners.map((listener) => listener(event)));
  const failure = results.find((result) => result.status === "rejected");
  if (failure) throw failure.reason;
}

async function dispatchBars(authority: Native, entry: EditorEntry) {
  // Acknowledge first, so edits during the listeners queue one more turn.
  const edited = await request("acknowledgeEditorBars", authority);
  const calls: Promise<unknown>[] = [];
  for (const { id, fields } of edited as Native[]) {
    const event = Object.freeze({ bar: id, fields: Object.freeze(fields) });
    for (const listener of [...entry.barListeners]) calls.push(Promise.resolve().then(() => listener(event)));
  }
  const results = await Promise.allSettled(calls);
  const failure = results.find((result) => result.status === "rejected");
  if (failure) throw failure.reason;
}

async function dispatchPopovers(authority: Native, entry: EditorEntry) {
  // Acknowledge first, so closes during the listeners queue one more turn.
  const closed = await request("acknowledgeEditorPopovers", authority);
  const calls: Promise<unknown>[] = [];
  for (const { id, reason } of closed as Native[]) {
    const event = Object.freeze({ popover: id, reason });
    for (const listener of [...entry.popoverListeners]) calls.push(Promise.resolve().then(() => listener(event)));
  }
  const results = await Promise.allSettled(calls);
  const failure = results.find((result) => result.status === "rejected");
  if (failure) throw failure.reason;
}

async function dispatchFolds(authority: Native, entry: EditorEntry) {
  // Acknowledge first, so changes during the listeners queue one more turn.
  const folds = await request("acknowledgeEditorFolds", authority);
  if (folds === null) return;
  const event = Object.freeze(folds.map(({ start, end, hidden }: Native) => Object.freeze({ start, end, hidden })));
  const results = await Promise.allSettled([...entry.foldListeners].map((listener) => listener(event)));
  const failure = results.find((result) => result.status === "rejected");
  if (failure) throw failure.reason;
}

async function dispatchViewport(authority: Native, entry: EditorEntry) {
  // Acknowledge first, so changes during the listeners queue one more turn.
  const viewport = await request("acknowledgeEditorViewport", authority);
  if (viewport === null) return;
  const event = Object.freeze({ first: viewport.first, rows: viewport.rows, top: viewport.top, line: viewport.line });
  const results = await Promise.allSettled([...entry.viewportListeners].map((listener) => listener(event)));
  const failure = results.find((result) => result.status === "rejected");
  if (failure) throw failure.reason;
}

async function dispatchZones(authority: Native, entry: EditorEntry) {
  // Acknowledge first, so dismissals during the listeners queue one more turn.
  const closed = await request("acknowledgeEditorZones", authority);
  const calls: Promise<unknown>[] = [];
  for (const id of closed as string[]) {
    const event = Object.freeze({ zone: id });
    for (const listener of [...entry.zoneListeners]) calls.push(Promise.resolve().then(() => listener(event)));
  }
  const results = await Promise.allSettled(calls);
  const failure = results.find((result) => result.status === "rejected");
  if (failure) throw failure.reason;
}
