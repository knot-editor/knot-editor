import { disposableHandle, ownership } from "./ownership.js";
import { inTurn, request } from "./requests.js";
import {
  destinationAuthority, documentFromNative, documentPresentationFromNative, presentationFromNative,
  viewAuthority, windowAuthority,
} from "./targets.js";
import { expectFunction, type Fn, type Opts, record } from "./values.js";
import { observeWorkbench } from "./windows.js";

export async function closePresentation(target: unknown, options?: Opts) {
  const { discard }: Opts = options === undefined ? {} : record(options, "close options must be an object");
  return Object.freeze(await request("closePresentation", { target: viewAuthority(target), discard }));
}

export async function createUntitled(options?: Opts) {
  return documentPresentationFromNative(await request("createUntitled", { target: destinationAuthority(options) }));
}
export async function presentDocument(id: Native, options?: Opts) {
  return documentPresentationFromNative(await request("presentDocument", { id, target: destinationAuthority(options) }));
}
export async function openDocument(uri: Native, options?: Opts) {
  const target = destinationAuthority(options);
  const { preview, focus, selection, reveal } = options ?? {};
  return documentPresentationFromNative(
    await request("openDocument", { uri, target, preview, focus, selection, reveal }));
}

export async function loadDocument(uri: Native, options?: Opts) {
  return documentFromNative(await request("loadDocument", { uri, target: destinationAuthority(options) }));
}

export async function openTerminal(options?: Opts) {
  const fields: Opts = options === undefined ? {} : record(options, "terminal options must be an object");
  const { cwd, location, command, args, env, name, key, append, windowsVerbatimArguments } = fields;
  if (command == null && [args, env, key, append, windowsVerbatimArguments].some((field) => field != null)) {
    throw new TypeError("terminal args, env, key, append and windowsVerbatimArguments need a command");
  }
  const tab = await request("openTerminal", {
    cwd, target: destinationAuthority(options), location, command, args, env, name, key, append, windowsVerbatimArguments,
  });
  return presentationFromNative(tab);
}

export async function reloadDocument(id: Native) {
  await request("reloadDocument", { id });
}
export async function saveDocument(id: Native, options?: Opts) {
  const { uri }: Opts = options === undefined ? {} : record(options, "save options must be an object");
  await request("saveDocument", { id, uri });
}

export async function listDocuments() {
  return Object.freeze((await request("listDocuments")).map(documentFromNative));
}
export async function getDocument(id: Native) {
  const value = await request("getDocument", { id });
  return value === null ? null : documentFromNative(value);
}

export async function lastFocusedDocument(target: unknown) {
  const value = await request("getWindow", { target: windowAuthority(target) });
  if (value === null || value.lastFocusedDocument === null) return null;
  return getDocument(value.lastFocusedDocument);
}

export async function trackDocuments(listener: unknown) {
  expectFunction(listener, "documents.track requires a listener");
  type Entry = { info: Native; changed: Set<Fn>; closed: Set<Fn> };
  const entries = new Map<string, Entry>();
  const turn: { last?: Promise<unknown> } = {};
  let active = true;
  let watermark = 0;
  let release!: () => void;
  const ready = new Promise<void>((resolve) => { release = resolve; });
  const guarded = async (callback: Fn, ...args: unknown[]) => {
    try { await callback(...args); } catch (error) { console.error(error); }
  };
  const open = async (info: Native) => {
    const entry: Entry = { info, changed: new Set(), closed: new Set() };
    entries.set(info.id, entry);
    const subscription = (set: Set<Fn>) => (callback: unknown) => {
      expectFunction(callback, "tracked document requires a listener");
      const registered = callback as Fn;
      set.add(registered);
      return disposableHandle({ dispose: async () => { set.delete(registered); } });
    };
    await guarded(listener as Fn, info, Object.freeze({
      onDidChange: subscription(entry.changed),
      onDidClose: subscription(entry.closed),
    }));
  };
  const same = (a: Native, b: Native) => a.kind === b.kind && a.resourceUri === b.resourceUri
    && a.dirty === b.dirty && a.language === b.language;
  const close = async (id: string) => {
    const entry = entries.get(id);
    if (!entry) return;
    entries.delete(id);
    for (const callback of [...entry.closed]) await guarded(callback);
  };
  const deliver = (event: Native) => inTurn(turn, "last", async () => {
    await ready;
    if (!active || event.sequence <= watermark) return;
    if (event.type === "documentOpened") {
      if (!entries.has(event.document.id)) await open(event.document);
    } else if (event.type === "documentChanged") {
      const entry = entries.get(event.document.id);
      if (!entry) { await open(event.document); return; }
      const before = entry.info;
      entry.info = event.document;
      if (same(before, event.document)) return;
      for (const callback of [...entry.changed]) await guarded(callback, event.document, before);
    } else if (event.type === "documentClosed") {
      await close(event.document);
    }
  });
  const observation = await observeWorkbench(deliver);
  watermark = observation.watermark;
  const owned = ownership(() => { active = false; }, () => observation[Symbol.asyncDispose]());
  const handle = disposableHandle({
    async dispose() {
      await owned.dispose();
      // The lifecycle ended: every document still followed is released.
      await inTurn(turn, "last", async () => {
        for (const id of [...entries.keys()]) await close(id);
      });
    },
  });
  // Events that arrived meanwhile wait behind the snapshot's delivery.
  void (async () => {
    for (const info of observation.snapshot.documents) {
      if (active) await open(info);
    }
  })().finally(release);
  return handle;
}
