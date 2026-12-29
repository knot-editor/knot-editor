// Extension records, recent-item history, retained captures, and the clipboard.
import type * as Knot from "knot";
import { hostError, json, maybeFail, nextId, notFaked, state, type KnotApi } from "./state.js";

/** Every stored record, parsed. */
export function records(): Record<string, Knot.JsonValue> {
  return Object.fromEntries([...state.records].map(([key, value]) => [key, JSON.parse(value)]));
}

export function record(key: string): Knot.JsonValue | undefined {
  const value = state.records.get(key);
  return value === undefined ? undefined : JSON.parse(value);
}

export function setRecord(key: string, value: Knot.JsonValue) {
  state.records.set(key, JSON.stringify(value));
}

export function captureIds(): Knot.CaptureId[] {
  return [...state.captures.keys()];
}

function recentIds(name: string): string[] {
  const stored = state.records.get(`history/${name}`);
  return stored === undefined ? [] : (JSON.parse(stored) as string[]);
}

export function clipboard() {
  return state.clipboard;
}

export const storageApi: KnotApi["storage"] = {
  read: async (key) => {
    maybeFail("storage.read");
    const value = state.records.get(key);
    return value === undefined ? { found: false } : { found: true, value: JSON.parse(value) };
  },
  write: async (key, value) => {
    maybeFail("storage.write");
    state.records.set(key, JSON.stringify(json(value)));
  },
  delete: async (key) => {
    maybeFail("storage.delete");
    state.records.delete(key);
  },
  list: async () => [...state.records.keys()].sort(),
};

export const historyApi: KnotApi["history"] = {
  recent: async (name) => recentIds(name),
  record: async (name, id) => {
    state.records.set(`history/${name}`, JSON.stringify([id, ...recentIds(name).filter((other) => other !== id)].slice(0, 50)));
  },
  forget: async (name, id) => {
    if (id === undefined) state.records.delete(`history/${name}`);
    else state.records.set(`history/${name}`, JSON.stringify(recentIds(name).filter((other) => other !== id)));
  },
  order: async (name: string, items: readonly unknown[], key?: (item: never) => string) => {
    const places = new Map(recentIds(name).map((id, place) => [id, place]));
    const lookup = key ?? ((item: { id: string }) => item.id);
    const recent: [number, unknown][] = [];
    const rest: unknown[] = [];
    for (const item of items) {
      const place = places.get((lookup as (item: unknown) => string)(item));
      if (place === undefined) rest.push(item);
      else recent.push([place, item]);
    }
    recent.sort((left, right) => left[0] - right[0]);
    return [...recent.map(([, item]) => item), ...rest];
  },
};

export const recoveryApi: KnotApi["recovery"] = {
  list: async () => [...state.captures.values()].reverse().map(({ text: _text, ...capture }) => capture),
  retain: async (id) => {
    maybeFail("recovery.retain");
    const document = state.documents.get(id);
    if (document === undefined) throw hostError("DocumentNotFound");
    const capture = {
      id: nextId("capture") as Knot.CaptureId,
      document: id,
      title: document.title,
      kind: document.kind,
      resourceUri: document.resourceUri,
      capturedAt: Date.now(),
      text: document.text,
    };
    state.captures.set(capture.id, capture);
    const { text: _text, ...retained } = capture;
    return retained;
  },
  release: async (id) => {
    maybeFail("recovery.release");
    return state.captures.delete(id);
  },
  restore: notFaked("recovery.restore"),
};

/** What this file fakes of `workbench`. */
export const storageWorkbench = {
  readClipboardText: async () => state.clipboard,
  writeClipboardText: async (text) => {
    state.clipboard = text;
  },
} satisfies Partial<KnotApi["workbench"]>;
