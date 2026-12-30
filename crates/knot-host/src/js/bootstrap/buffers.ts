import { contribution, contributionCommand } from "./contributions.js";
import { disposableHandle, ownership } from "./ownership.js";
import { callable, inTurn, registerCallable, request } from "./requests.js";
import {
  arrayItems, byteRange, expectFunction, expectRecord, flag, type Fn, isNonNegativeInteger, type Opts, record,
  revision, safeInteger, string,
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
  const given = options == null ? {} : record(options, "buffer options must be an object");
  const text = given.text == null ? "" : string(given.text, "buffer text must be text");
  const language = given.language == null ? null : string(given.language, "buffer language must be text");
  const readOnly = given.readOnly == null ? false : flag(given.readOnly, "buffer readOnly must be a boolean");
  const persist = given.persist == null ? null : string(given.persist, "buffer persist key must be text");
  if (persist !== null && readOnly) throw new TypeError("a read-only buffer cannot persist its text");
  const handle = await request("createBuffer", text, language, readOnly, persist);
  const owned = ownership(() => {}, () => request("disposeBuffer", handle));
  const buffer = Object.freeze({
    ...bufferFor(handle),
    setText: (text: unknown, options?: unknown) => {
      const given = options == null ? {} : record(options, "setText options must be an object");
      let lineActions = null;
      if (given.lineActions != null) {
        if (!readOnly) throw new TypeError("line actions need a read-only buffer");
        if (!Array.isArray(given.lineActions)) throw new TypeError("lineActions must be a list of commands and nulls");
        lineActions = given.lineActions.map(contributionCommand);
      }
      return request("setBufferText", handle, string(text, "buffer text must be text"), lineActions);
    },
    clearPersisted: () => request("clearPersistedBuffer", handle),
    [Symbol.asyncDispose]: () => owned.dispose(),
  });
  buffers.set(handle, buffer);
  bufferHandles.set(buffer, handle);
  return buffer;
}

export function bufferFor(handle: Native) {
  let buffer = buffers.get(handle);
  if (buffer) return buffer;

  const contributionOwnership = ownership(() => {}, () => request("disposeEditorContributions", handle));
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
    async snapshot(range: unknown) {
      return snapshotFromNative(await request("snapshot", handle, range == null ? null : byteRange(range)));
    },
    async applyEdits(edits: unknown, options?: Opts) {
      const converted = arrayItems(edits, (edit: unknown) => {
        expectRecord(edit, "edit must be an object");
        return { range: byteRange(edit.range), text: string(edit.text, "edit text must be a string") };
      });
      const resultRevision = await request("applyEdits", handle, converted, revision(options));
      return Object.freeze({ revision: resultRevision });
    },
    lineCount: () => request("lineCount", handle),
    async lineRange(line: unknown) {
      const range = await request("lineRange", handle, safeInteger(line));
      return Object.freeze({ startByteOffset: range.startByteOffset, endByteOffset: range.endByteOffset });
    },
    async lines(first: unknown, last: unknown) {
      return lineItems(await request("lines", handle, safeInteger(first), safeInteger(last)));
    },
    lineAt: (offset: unknown) => request("lineAt", handle, safeInteger(offset)),
    async wordAt(offset: unknown) {
      const word = await request("wordAt", handle, safeInteger(offset));
      return word === null ? null : Object.freeze({
        range: Object.freeze({ startByteOffset: word.range.startByteOffset, endByteOffset: word.range.endByteOffset }),
        kind: word.kind,
      });
    },
    async find(query: unknown, options?: Opts) {
      if (typeof query !== "string") throw new TypeError("find query must be a string");
      const limit = options?.limit ?? 1000;
      if (!isNonNegativeInteger(limit)) throw new TypeError("limit must be a non-negative safe integer");
      const result = await request(
        "find",
        handle,
        query,
        options?.caseSensitive === true,
        options?.wholeWord === true,
        options?.regex === true,
        options?.range == null ? null : byteRange(options.range),
        limit,
        options?.perLine === true,
      );
      return Object.freeze({
        revision: result.revision,
        matches: Object.freeze(result.matches.map((match: Native) => Object.freeze(match))),
        more: result.more,
      });
    },
    async replace(query: unknown, replacement: unknown, options?: Opts) {
      if (typeof query !== "string") throw new TypeError("replace query must be a string");
      if (typeof replacement !== "string") throw new TypeError("replacement must be a string");
      const limit = options?.limit ?? Number.MAX_SAFE_INTEGER;
      if (!isNonNegativeInteger(limit)) throw new TypeError("limit must be a non-negative safe integer");
      const result = await request(
        "replace",
        handle,
        query,
        replacement,
        options?.caseSensitive === true,
        options?.wholeWord === true,
        options?.regex === true,
        options?.range == null ? null : byteRange(options.range),
        limit,
        options?.ifRevision == null ? null : safeInteger(options.ifRevision),
        options?.perLine === true,
      );
      return Object.freeze({ revision: result.revision, count: result.count, more: result.more });
    },
    async createMark(offset: unknown) {
      const id = await request("createMark", handle, safeInteger(offset));
      const owned = ownership(() => {}, () => request("disposeMark", handle, id));
      return Object.freeze({
        position: () => request("markPosition", handle, id),
        [Symbol.asyncDispose]: () => owned.dispose(),
      });
    },
    async onDidChange(listener: unknown) {
      expectFunction(listener, "onDidChange requires a listener");
      const subscription = await registerCallable(
        (subscription: number) => bufferChangeListeners.set(subscription, { handle, listener }),
        () => request("subscribeBufferChanges", handle));
      const owned = ownership(() => bufferChangeListeners.delete(subscription),
        () => request("unsubscribeBufferChanges", subscription));
      return disposableHandle(owned);
    },
    contributions,
  });
  buffers.set(handle, buffer);
  bufferHandles.set(buffer, handle);
  return buffer;
}

function diffSide(side: unknown, name: string): [string | null, Native | null] {
  if (typeof side === "string") return [side, null];
  const handle = typeof side === "object" && side !== null ? bufferHandles.get(side) : undefined;
  if (handle === undefined) throw new TypeError(`diff ${name} must be a string or a buffer`);
  return [null, handle];
}

export async function diff(old: unknown, updated: unknown, options?: Opts) {
  const [oldText, oldHandle] = diffSide(old, "old side");
  const [newText, newHandle] = diffSide(updated, "new side");
  const ignoreWhitespace = options?.ignoreWhitespace ?? false;
  if (typeof ignoreWhitespace !== "boolean") throw new TypeError("ignoreWhitespace must be a boolean");
  const inline = options?.inline ?? false;
  if (typeof inline !== "boolean") throw new TypeError("inline must be a boolean");
  const result = await request("diff", oldText, oldHandle, newText, newHandle, ignoreWhitespace, inline);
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
