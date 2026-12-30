import { disposableHandle, ownership } from "./ownership.js";
import { callable, inTurn, registerCallable, request } from "./requests.js";
import {
  arrayItems, byteRange, expectFunction, expectRecord, type Fn, optionalText, type Rec, record, safeInteger, string,
  textList,
} from "./values.js";

export async function setDocumentLanguage(id: unknown, language: unknown) {
  await request("setDocumentLanguage", string(id, "document identity must be text"),
    optionalText(language));
}

function languageId(value: unknown) {
  const id = string(value, "language id must be text");
  if (id.length === 0 || /\s/.test(id)) {
    throw new TypeError("language id must be nonempty and contain no whitespace");
  }
  return id;
}
function languagePatterns(value: Rec) {
  const fileExtensions = textList(value.fileExtensions, "file extensions must be text");
  if (fileExtensions.some((extension) => extension.length === 0 || extension.startsWith("."))) {
    throw new TypeError("file extensions must be nonempty and omit the leading dot");
  }
  const fileNames = textList(value.fileNames, "file names must be text");
  const interpreters = textList(value.interpreters, "interpreters must be text");
  return [fileExtensions, fileNames, interpreters];
}
export async function associateLanguage(id: unknown, patterns: unknown) {
  const language = languageId(id);
  const claimed = languagePatterns(record(patterns, "languages.associate requires patterns"));
  const association = await request("associateLanguage", language, ...claimed);
  const owned = ownership(() => {}, () => request("unregisterLanguage", association));
  return disposableHandle(owned);
}
function editingToken(value: unknown, message: string) {
  const token = string(value, message);
  if (token.length === 0 || token.trim() !== token) {
    throw new TypeError("comment and bracket tokens must be nonempty without surrounding whitespace");
  }
  return token;
}
function bracketPair(value: unknown) {
  expectRecord(value, "brackets must be objects");
  const pair: {
    open: string; close: string; autoClose?: boolean; newline?: boolean; notIn?: ("string" | "comment")[];
  } = {
    open: editingToken(value.open, "bracket open must be text"),
    close: editingToken(value.close, "bracket close must be text"),
  };
  for (const key of ["autoClose", "newline"] as const) {
    const flagValue = value[key];
    if (flagValue === undefined) continue;
    if (typeof flagValue !== "boolean") throw new TypeError(`bracket ${key} must be a boolean`);
    pair[key] = flagValue;
  }
  if (value.notIn !== undefined) {
    pair.notIn = arrayItems(value.notIn, (family: unknown): "string" | "comment" => {
      if (family !== "string" && family !== "comment") {
        throw new TypeError('bracket notIn entries must be "string" or "comment"');
      }
      return family;
    });
  }
  return pair;
}
// Absent fields stay absent, so languages.get returns them as registered.
function languageEditing(value: Rec) {
  const editing: {
    comments?: { line?: string[]; block?: string[] };
    brackets?: ReturnType<typeof bracketPair>[];
    autoCloseBefore?: string;
  } = {};
  if (value.comments !== undefined) {
    const comments = record(value.comments, "language comments must be an object");
    const target: { line?: string[]; block?: string[] } = {};
    editing.comments = target;
    if (comments.line !== undefined) {
      target.line = arrayItems(comments.line,
        (item: unknown) => editingToken(item, "line comment tokens must be text"));
    }
    if (comments.block !== undefined) {
      const block = arrayItems(comments.block,
        (item: unknown) => editingToken(item, "block comment tokens must be text"));
      if (block.length !== 2) throw new TypeError("a block comment must be [open, close]");
      target.block = block;
    }
  }
  if (value.brackets !== undefined) editing.brackets = arrayItems(value.brackets, bracketPair);
  if (value.autoCloseBefore !== undefined) {
    editing.autoCloseBefore = string(value.autoCloseBefore, "autoCloseBefore must be text");
  }
  return editing;
}
export async function registerLanguage(definition: unknown) {
  const value = record(definition, "languages.register requires a language object");
  const id = languageId(value.id);
  const name = string(value.name, "language name must be text");
  const grammar = string(value.grammar, "language grammar must be text");
  const [fileExtensions, fileNames, interpreters] = languagePatterns(value);
  const queries = record(value.queries, "language queries must be an object");
  const highlights = string(queries.highlights, "highlights query must be text");
  const injections = queries.injections === undefined
    ? ""
    : string(queries.injections, "injections query must be text");
  const indents = queries.indents === undefined
    ? ""
    : string(queries.indents, "indents query must be text");
  const folds = queries.folds === undefined
    ? ""
    : string(queries.folds, "folds query must be text");
  const symbols = queries.symbols === undefined
    ? ""
    : string(queries.symbols, "symbols query must be text");
  const textobjects = queries.textobjects === undefined
    ? ""
    : string(queries.textobjects, "textobjects query must be text");
  const editing = languageEditing(value);
  const settings = value.settings === undefined
    ? {}
    : record(value.settings, "language settings must be an object");
  const registration = await request("registerLanguage", id, name, grammar, fileExtensions,
    fileNames, interpreters, highlights, injections, indents, folds, symbols, textobjects, editing, settings);
  const owned = ownership(() => {}, () => request("unregisterLanguage", registration));
  return disposableHandle(owned);
}

function deepFreeze<T>(value: T): T {
  if (value !== null && typeof value === "object") {
    Object.values(value).forEach(deepFreeze);
    Object.freeze(value);
  }
  return value;
}
export async function getLanguage(id: unknown) {
  return deepFreeze(await request("getLanguage", string(id, "language id must be text")));
}
export async function languageForFile(uri: unknown) {
  return request("languageForFile", string(uri, "resource URI must be text"));
}
export async function listLanguages() {
  return Object.freeze((await request("listLanguages")).map((language: Native) => Object.freeze({
    ...language,
    fileExtensions: Object.freeze(language.fileExtensions),
    fileNames: Object.freeze(language.fileNames),
    interpreters: Object.freeze(language.interpreters),
  })));
}

export async function listGrammars() {
  return Object.freeze(await request("listGrammars"));
}

// Follows every open document over one private workbench observation. A
// document's callbacks take turns with the listener, in observation order.
function symbolFromNative(symbol: Native): Native {
  const range = (value: Native) => Object.freeze({
    startByteOffset: value.startByteOffset, endByteOffset: value.endByteOffset,
  });
  return Object.freeze({
    name: symbol.name, kind: symbol.kind, range: range(symbol.range), nameRange: range(symbol.nameRange),
    children: Object.freeze(symbol.children.map(symbolFromNative)),
  });
}
export async function documentSymbols(id: unknown) {
  const result = await request("documentSymbols", string(id, "document identity must be text"));
  return Object.freeze({ revision: result.revision, symbols: Object.freeze(result.symbols.map(symbolFromNative)) });
}
const TEXT_OBJECTS = ["function", "class", "parameter", "comment", "tag"];
function textObjectName(value: unknown) {
  if (typeof value !== "string" || !TEXT_OBJECTS.includes(value)) {
    throw new TypeError("text object must be function, class, parameter, comment, or tag");
  }
  return value;
}
export async function textObjects(id: unknown, range: unknown, object: unknown) {
  const result = await request("textObjects", string(id, "document identity must be text"),
    byteRange(range), textObjectName(object));
  return Object.freeze({
    revision: result.revision,
    defined: result.defined,
    matches: Object.freeze(result.matches.map((found: Native) => Object.freeze({
      inner: found.inner === null ? null : Object.freeze({ ...found.inner }),
      outer: Object.freeze({ ...found.outer }),
    }))),
  });
}
export async function textObjectNeighbors(id: unknown, offset: unknown, object: unknown) {
  const at = safeInteger(offset);
  const result = await request("textObjectNeighbors", string(id, "document identity must be text"),
    { startByteOffset: at, endByteOffset: at }, textObjectName(object));
  return Object.freeze({
    revision: result.revision, defined: result.defined,
    previousStart: result.previousStart, nextStart: result.nextStart,
    previousEnd: result.previousEnd, nextEnd: result.nextEnd,
  });
}
const symbolsListeners = new Map<number, { listener: Fn; turn?: Promise<unknown> }>();
export async function onDidChangeDocumentSymbols(id: unknown, listener: unknown) {
  const document = string(id, "document identity must be text");
  expectFunction(listener, "onDidChangeSymbols requires a listener");
  const subscription = await registerCallable(
    (subscription: number) => symbolsListeners.set(subscription, { listener: listener as Fn }),
    () => request("watchDocumentSymbols", document));
  const owned = ownership(() => symbolsListeners.delete(subscription),
    () => request("unwatchDocumentSymbols", subscription));
  return disposableHandle(owned);
}
globalThis.__knotDispatchSymbolsChange = async (subscription) => {
  const entry = await callable(symbolsListeners, subscription);
  if (!entry) return;
  await inTurn(entry, "turn", async () => {
    await request("acknowledgeDocumentSymbols", subscription);
    await entry.listener();
  });
};
