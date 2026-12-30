import { hostError } from "./errors.js";
import { disposableHandle, ownership } from "./ownership.js";
import { processArguments } from "./processes.js";
import { inTurn, request } from "./requests.js";
import {
  destinationAuthority, documentFromNative, documentPresentationFromNative, isLive, livePresentations,
  presentationFromNative, windowAuthority,
} from "./targets.js";
import { expectFunction, expectRecord, type Fn, type Opts, record, safeInteger, string } from "./values.js";
import { observeWorkbench } from "./windows.js";

export async function closePresentation(target: unknown, options?: Opts) {
  if (!isLive(livePresentations, target)) hostError("InvalidTarget");
  const discard = options === undefined ? undefined : record(options, "close options must be an object").discard;
  if (discard !== undefined && typeof discard !== "boolean") throw new TypeError("discard must be a boolean");
  return Object.freeze(await request("closePresentation", destinationAuthority({ target }), discard ?? null));
}

export async function createUntitled(options?: Opts) {
  return documentPresentationFromNative(await request("createUntitled", destinationAuthority(options)));
}
export async function presentDocument(id: unknown, options?: Opts) {
  return documentPresentationFromNative(await request("presentDocument", string(id, "document identity must be text"), destinationAuthority(options)));
}
export async function openDocument(uri: unknown, options?: Opts) {
  const preview = options === undefined ? undefined : record(options, "destination options must be an object").preview;
  if (preview !== undefined && typeof preview !== "boolean") throw new TypeError("preview must be a boolean");
  const focus = options === undefined ? undefined : options.focus;
  if (focus !== undefined && typeof focus !== "boolean") throw new TypeError("focus must be a boolean");
  const selection = options?.selection;
  let anchor = null, caret = null, reveal = null;
  if (selection !== undefined) {
    expectRecord(selection, "selection must be an object");
    anchor = safeInteger(selection.anchor);
    caret = safeInteger(selection.caret);
    reveal = options?.reveal ?? "center";
    if (reveal !== "nearest" && reveal !== "center" && reveal !== "always-center" && reveal !== "top" && reveal !== "bottom") {
      throw new TypeError('reveal must be "nearest", "center", "always-center", "top" or "bottom"');
    }
  }
  const value = await request("openDocument", string(uri, "resource URI must be text"), destinationAuthority(options),
    preview ?? null, focus ?? null, anchor, caret, reveal);
  return documentPresentationFromNative(value);
}

export async function loadDocument(uri: unknown, options?: Opts) {
  return documentFromNative(await request("loadDocument", string(uri, "resource URI must be text"), destinationAuthority(options)));
}

export async function openTerminal(options?: Opts) {
  const fields = options === undefined ? {} : record(options, "terminal options must be an object");
  const { cwd, location, command, name, key, append, windowsVerbatimArguments } = fields;
  if (location !== undefined && (typeof location !== "string" || location.length === 0)) {
    throw new TypeError("terminal location must be \"editor\" or a container view ID");
  }
  if (command === undefined && (fields.args !== undefined || fields.env !== undefined || key !== undefined || append !== undefined || windowsVerbatimArguments !== undefined)) {
    throw new TypeError("terminal args, env, key, append and windowsVerbatimArguments need a command");
  }
  const [program, args, , env, unset, , verbatimArgs] = command === undefined
    ? [null, [], null, [], [], null, false]
    : processArguments({ command, args: fields.args, env: fields.env, windowsVerbatimArguments }, false);
  const tab = await request("openTerminal", cwd === undefined ? null : string(cwd, "terminal directory must be text"),
    destinationAuthority(options), location ?? null, program, args, env, unset,
    name === undefined ? null : string(name, "terminal name must be text"),
    key === undefined ? null : string(key, "terminal key must be text"),
    append === undefined ? null : append === true || append === false ? append : (() => { throw new TypeError("terminal append must be a boolean"); })(),
    verbatimArgs);
  return presentationFromNative(tab);
}

export async function reloadDocument(id: unknown) {
  await request("reloadDocument", string(id, "document identity must be text"));
}
export async function saveDocument(id: unknown, options?: Opts) {
  const uri = options === undefined ? undefined : record(options, "save options must be an object").uri;
  await request("saveDocument", string(id, "document identity must be text"),
    uri === undefined ? null : string(uri, "resource URI must be text"));
}

export async function listDocuments() {
  return Object.freeze((await request("listDocuments")).map(documentFromNative));
}
export async function getDocument(id: unknown) {
  const value = await request("getDocument", string(id, "document identity must be text"));
  return value === null ? null : documentFromNative(value);
}

export async function lastFocusedDocument(target: unknown) {
  const value = await request("getWindow", windowAuthority(target));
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
