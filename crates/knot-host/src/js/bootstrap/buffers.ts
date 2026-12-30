import { contribution } from "./contributions.js";
import { disposableHandle, ownership } from "./ownership.js";
import { callable, inTurn, registerCallable, request } from "./requests.js";
import {
  arrayItems, expectFunction, type Fn, type Opts, record, revision, safeInteger,
} from "./values.js";

const buffers = new Map<Native, Native>();
export const bufferHandles = new WeakMap<object, Native>();

const bufferChangeListeners = new Map<number, { handle: Native; listener: Fn; turn?: Promise<unknown> }>();

type SnapshotTable = { byteAtUtf16: number[]; utf16AtByte: Map<number, number> };
const snapshotTables = new WeakMap<object, SnapshotTable>();

function byteLengthOfCodePoint(codePoint: number) {
  return codePoint <= 0x7f ? 1 : codePoint <= 0x7ff ? 2 : codePoint <= 0xffff ? 3 : 4;
}

function snapshotTable(snapshot: Native) {
  let table = snapshotTables.get(snapshot);
  if (table) return table;

  const byteAtUtf16 = [0];
  const utf16AtByte = new Map<number, number>([[0, 0]]);
  let byteOffset = 0;
  let utf16Offset = 0;
  for (const character of snapshot.text) {
    byteOffset += byteLengthOfCodePoint(character.codePointAt(0)!);
    utf16Offset += character.length;
    byteAtUtf16[utf16Offset] = byteOffset;
    utf16AtByte.set(byteOffset, utf16Offset);
  }
  table = { byteAtUtf16, utf16AtByte };
  snapshotTables.set(snapshot, table);
  return table;
}

function snapshotFromNative(snapshot: Native) {
  return Object.freeze({
    text: snapshot.text,
    range: Object.freeze({
      startByteOffset: snapshot.range.startByteOffset,
      endByteOffset: snapshot.range.endByteOffset,
    }),
    revision: snapshot.revision,
    byteOffsetAtUtf16(offset: Native) {
      safeInteger(offset);
      const offsets = snapshotTable(this).byteAtUtf16;
      const value = Object.hasOwn(offsets, offset) ? offsets[offset] : undefined;
      if (value === undefined) {
        throw new RangeError("UTF-16 offset splits a surrogate pair or is out of bounds");
      }
      return value;
    },
    utf16OffsetAtByte(offset: Native) {
      safeInteger(offset);
      const value = snapshotTable(this).utf16AtByte.get(offset);
      if (value === undefined) {
        throw new RangeError("byte offset splits a UTF-8 scalar or is out of bounds");
      }
      return value;
    },
  });
}

/** A buffer the package owns, outside document identity. */
export async function createBuffer(options?: unknown) {
  const { text, language, readOnly, persist }: Opts =
    options == null ? {} : record(options, "buffer options must be an object");
  const handle = await request("createBuffer", { text, language, readOnly, persist });
  const owned = ownership(() => {}, () => request("disposeBuffer", { buffer: handle }));
  const buffer = Object.freeze({
    ...bufferFor(handle),
    setText: async (text: Native, options?: unknown) => {
      const { lineActions }: Opts = options == null ? {} : record(options, "setText options must be an object");
      if (lineActions != null && !readOnly) throw new TypeError("line actions need a read-only buffer");
      return request("setBufferText", { buffer: handle, text, lineActions });
    },
    clearPersisted: () => request("clearPersistedBuffer", { buffer: handle }),
    [Symbol.asyncDispose]: () => owned.dispose(),
  });
  buffers.set(handle, buffer);
  bufferHandles.set(buffer, handle);
  return buffer;
}

export function bufferFor(handle: Native) {
  let buffer = buffers.get(handle);
  if (buffer) return buffer;

  const contributionOwnership = ownership(() => {}, () => request("disposeEditorContributions", { buffer: handle }));
  const contributions = Object.freeze({
    async replace(items: unknown, options?: Opts) {
      contributionOwnership.assertActive();
      const converted = arrayItems(items, contribution);
      const ifRevision = revision(options);
      await contributionOwnership.track(request("replaceEditorContributions", handle, converted, ifRevision));
    },
    [Symbol.asyncDispose]: () => contributionOwnership.dispose(),
  });

  buffer = Object.freeze({
    async snapshot(range: Native) {
      return snapshotFromNative(await request("snapshot", { buffer: handle, range }));
    },
    async applyEdits(edits: Native, options?: Opts) {
      const { ifRevision }: Opts = record(options, "revision options are required");
      return Object.freeze({ revision: await request("applyEdits", { buffer: handle, edits, ifRevision }) });
    },
    lineCount: () => request("lineCount", { buffer: handle }),
    async lineRange(line: Native) {
      const range = await request("lineRange", { buffer: handle, line });
      return Object.freeze({ startByteOffset: range.startByteOffset, endByteOffset: range.endByteOffset });
    },
    async lines(first: Native, last: Native) {
      return lineItems(await request("lines", { buffer: handle, first, last }));
    },
    lineAt: (offset: Native) => request("lineAt", { buffer: handle, offset }),
    async wordAt(offset: Native) {
      const word = await request("wordAt", { buffer: handle, offset });
      return word === null ? null : Object.freeze({
        range: Object.freeze({ startByteOffset: word.range.startByteOffset, endByteOffset: word.range.endByteOffset }),
        kind: word.kind,
      });
    },
    async find(query: Native, options?: Opts) {
      const { caseSensitive, wholeWord, regex, perLine, range, limit } = options ?? {};
      const result = await request("find", {
        buffer: handle, query, caseSensitive, wholeWord, regex, perLine, range, limit,
      });
      return Object.freeze({
        revision: result.revision,
        matches: Object.freeze(result.matches.map((match: Native) => Object.freeze(match))),
        more: result.more,
      });
    },
    async replace(query: Native, replacement: Native, options?: Opts) {
      const { caseSensitive, wholeWord, regex, perLine, range, limit, ifRevision } = options ?? {};
      const result = await request("replace", {
        buffer: handle, query, replacement, caseSensitive, wholeWord, regex, perLine, range, limit, ifRevision,
      });
      return Object.freeze({ revision: result.revision, count: result.count, more: result.more });
    },
    async createMark(offset: Native) {
      const mark = await request("createMark", { buffer: handle, offset });
      const owned = ownership(() => {}, () => request("disposeMark", { buffer: handle, mark }));
      return Object.freeze({
        position: () => request("markPosition", { buffer: handle, mark }),
        [Symbol.asyncDispose]: () => owned.dispose(),
      });
    },
    async onDidChange(listener: unknown) {
      expectFunction(listener, "onDidChange requires a listener");
      const subscription = await registerCallable(
        (subscription: number) => bufferChangeListeners.set(subscription, { handle, listener }),
        () => request("subscribeBufferChanges", { buffer: handle }));
      const owned = ownership(() => bufferChangeListeners.delete(subscription),
        () => request("unsubscribeBufferChanges", { subscription }));
      return disposableHandle(owned);
    },
    contributions,
  });
  buffers.set(handle, buffer);
  bufferHandles.set(buffer, handle);
  return buffer;
}

function diffSide(side: unknown, name: string): string | number {
  if (typeof side === "string") return side;
  const handle = typeof side === "object" && side !== null ? bufferHandles.get(side) : undefined;
  if (handle === undefined) throw new TypeError(`diff ${name} must be a string or a buffer`);
  return handle;
}

export async function diff(old: unknown, updated: unknown, options?: Opts) {
  const { ignoreWhitespace, inline } = options ?? {};
  const result = await request("diff", {
    old: diffSide(old, "old side"), new: diffSide(updated, "new side"), ignoreWhitespace, inline,
  });
  const range = (value: Native) => Object.freeze({ start: value.start, end: value.end });
  const bytes = (ranges: Native[]) => Object.freeze(ranges.map((value: Native) => Object.freeze({
    startByteOffset: value.startByteOffset,
    endByteOffset: value.endByteOffset,
  })));
  const frozen: Native = {
    hunks: Object.freeze(result.hunks.map((hunk: Native) => {
      const out: Native = { old: range(hunk.old), new: range(hunk.new) };
      if (hunk.oldRanges !== undefined) out.oldRanges = bytes(hunk.oldRanges);
      if (hunk.newRanges !== undefined) out.newRanges = bytes(hunk.newRanges);
      return Object.freeze(out);
    })),
  };
  if (result.oldRevision !== undefined) frozen.oldRevision = result.oldRevision;
  if (result.newRevision !== undefined) frozen.newRevision = result.newRevision;
  return Object.freeze(frozen);
}

export function lineItems(items: Native) {
  return Object.freeze(items.map((item: Native) => Object.freeze({
    line: item.line, startByteOffset: item.startByteOffset, text: item.text,
  })));
}

globalThis.__knotDispatchBufferChange = async (subscription, change) => {
  const entry = await callable(bufferChangeListeners, subscription);
  if (!entry) return;
  await inTurn(entry, "turn", () => entry.listener(Object.freeze({
    buffer: bufferFor(entry.handle),
    beforeRevision: change.beforeRevision,
    revision: change.revision,
    edits: Object.freeze(change.edits.map((edit: Native) => Object.freeze({
      range: Object.freeze({
        startByteOffset: edit.range.startByteOffset,
        endByteOffset: edit.range.endByteOffset,
      }),
      text: edit.text,
    }))),
  })));
};
