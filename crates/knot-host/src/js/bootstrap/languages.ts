import { disposableHandle, ownership } from "./ownership.js";
import { callable, inTurn, registerCallable, request } from "./requests.js";
import { expectFunction, type Fn, type Opts, record } from "./values.js";

export async function setDocumentLanguage(id: Native, language: Native) {
  await request("setDocumentLanguage", { id, language });
}

function ownLanguage(registration: Native) {
  return disposableHandle(ownership(() => {}, () => request("unregisterLanguage", { registration })));
}
export async function associateLanguage(id: Native, patterns: unknown) {
  const { fileExtensions, fileNames, interpreters }: Opts = record(patterns, "languages.associate requires patterns");
  return ownLanguage(await request("associateLanguage", { id, fileExtensions, fileNames, interpreters }));
}
export async function registerLanguage(definition: unknown) {
  const {
    id, name, grammar, fileExtensions, fileNames, interpreters, queries, comments, brackets, autoCloseBefore, settings,
  }: Opts = record(definition, "languages.register requires a language object");
  return ownLanguage(await request("registerLanguage", {
    id, name, grammar, fileExtensions, fileNames, interpreters, queries, comments, brackets, autoCloseBefore, settings,
  }));
}

function deepFreeze<T>(value: T): T {
  if (value !== null && typeof value === "object") {
    Object.values(value).forEach(deepFreeze);
    Object.freeze(value);
  }
  return value;
}
export async function getLanguage(id: Native) {
  return deepFreeze(await request("getLanguage", { id }));
}
export async function languageForFile(uri: Native) {
  return request("languageForFile", { uri });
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
export async function documentSymbols(id: Native) {
  const result = await request("documentSymbols", { id });
  return Object.freeze({ revision: result.revision, symbols: Object.freeze(result.symbols.map(symbolFromNative)) });
}
export async function textObjects(id: Native, range: Native, object: Native) {
  const result = await request("textObjects", { id, range, object });
  return Object.freeze({
    revision: result.revision,
    defined: result.defined,
    matches: Object.freeze(result.matches.map((found: Native) => Object.freeze({
      inner: found.inner === null ? null : Object.freeze({ ...found.inner }),
      outer: Object.freeze({ ...found.outer }),
    }))),
  });
}
export async function textObjectNeighbors(id: Native, offset: Native, object: Native) {
  const result = await request("textObjectNeighbors", { id, offset, object });
  return Object.freeze({
    revision: result.revision, defined: result.defined,
    previousStart: result.previousStart, nextStart: result.nextStart,
    previousEnd: result.previousEnd, nextEnd: result.nextEnd,
  });
}
const symbolsListeners = new Map<number, { listener: Fn; turn?: Promise<unknown> }>();
export async function onDidChangeDocumentSymbols(id: Native, listener: unknown) {
  expectFunction(listener, "onDidChangeSymbols requires a listener");
  const subscription = await registerCallable(
    (subscription: number) => symbolsListeners.set(subscription, { listener: listener as Fn }),
    () => request("watchDocumentSymbols", { id }));
  const owned = ownership(() => symbolsListeners.delete(subscription),
    () => request("unwatchDocumentSymbols", { subscription }));
  return disposableHandle(owned);
}
globalThis.__knotDispatchSymbolsChange = async (subscription) => {
  const entry = await callable(symbolsListeners, subscription);
  if (!entry) return;
  await inTurn(entry, "turn", async () => {
    await request("acknowledgeDocumentSymbols", { subscription });
    await entry.listener();
  });
};
