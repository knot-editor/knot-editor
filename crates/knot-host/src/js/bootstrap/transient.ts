import { invokeCommand } from "./commands.js";
import { nativeBindings } from "./native.js";
import { request } from "./requests.js";
import { withSurfaceCallback } from "./surfaces.js";
import { optionalWindowAuthority } from "./targets.js";
import { arrayItems, expectFunction, expectRecord, type Opts, record, string } from "./values.js";
import { workspaceDestination } from "./windows.js";

export async function matchCandidates(query: Native, candidates: Native, options?: Opts) {
  const styles = options == null ? null : record(options, "match options must be an object").styles;
  const found = await request("matchCandidates", { query, candidates, styles: styles as Native });
  return Object.freeze(found.map((match: Native) => Object.freeze({
    index: match.index,
    ranges: Object.freeze(match.ranges.map((range: Native) => Object.freeze([range[0], range[1]]))),
  })));
}

export function transientTarget(options: unknown) {
  expectRecord(options, "transient options are required");
  return optionalWindowAuthority(options.target);
}

function isAsyncIterable(value: unknown): value is AsyncIterable<unknown> {
  return typeof value === "object" && value !== null && Symbol.asyncIterator in value;
}

// One list of a picker, from the top level's options or what `onOpen`
// answered: its callback, and the fields native code checks.
function pickerList(options: Opts) {
  const { title, items, onQuery, tabs, initialTab, sections, actions } = options;
  if (onQuery != null) {
    expectFunction(onQuery, "picker onQuery must be a function");
    if (items != null) throw new TypeError("picker onQuery excludes items");
  } else if (items == null) {
    throw new TypeError("a picker without onQuery requires items");
  }
  return { onQuery, fields: { title, items, queried: onQuery != null, tabs, initialTab, sections, actions } };
}

export async function showPicker(options: Opts) {
  const target = transientTarget(options);
  const { onOpen, onHighlight, onCommand, toggles, query, acceptsQuery, restoreQuery, badgeSide } = options;
  if (onOpen != null) expectFunction(onOpen, "picker onOpen must be a function");
  if (onHighlight != null) expectFunction(onHighlight, "picker onHighlight must be a function");
  if (onCommand != null) expectFunction(onCommand, "picker onCommand must be a function");
  const path = options.path == null
    ? [] : arrayItems(options.path, (id: unknown) => string(id, "picker path must be row IDs"));
  if (path.length > 0 && onOpen == null) throw new TypeError("picker path requires onOpen");
  const top = pickerList(options);
  // The lists opened so far, by the path that opened them.
  const lists = new Map([["[]", top]]);
  const openLevel = async (at: readonly string[]) => {
    const level = await onOpen(Object.freeze([...at]));
    expectRecord(level, "picker onOpen must return a picker level");
    const list = pickerList(level);
    lists.set(JSON.stringify(at), list);
    return list.fields;
  };
  // An answer of `onQuery` as text, and whether a later one may replace it.
  // Its sections are its own, or the list's when it has none.
  const answerOf = (event: Native, value: unknown, more: boolean) => {
    const list = lists.get(JSON.stringify(event.path))!.fields;
    if (!Array.isArray(value)) expectRecord(value, "picker onQuery must return rows or an object with rows");
    const { rows, sections, footer, tab }: Opts = Array.isArray(value) ? { rows: value } : value;
    if (tab != null && tab !== event.tab && list.tabs?.some((declared: Native) => declared.id === tab)) more = false;
    const text = nativeBindings.encodeAnswer("pickerAnswer", {
      rows, sections: sections ?? list.sections, footer, tab, more, opens: onOpen != null,
    });
    return { text, more };
  };
  // The answers of the latest query when `onQuery` returned an async iterable,
  // read one at a time as the picker shows them.
  type Reading = { iterator: AsyncIterator<unknown>; event: Native };
  let reading: Reading | null = null;
  let queries = 0;
  // Closing also turns away the iterable of a query that has not returned one
  // yet. Nothing waits for it: a generator closes once its pending step ends.
  const stopReading = () => {
    queries++;
    const stopped = reading;
    reading = null;
    void stopped?.iterator.return?.();
  };
  const readAnswer = async (from: Reading, first: boolean) => {
    const { done, value } = await from.iterator.next();
    if (reading !== from) return null;
    if (done) {
      reading = null;
      return first ? answerOf(from.event, [], false).text : null;
    }
    const answer = answerOf(from.event, value, true);
    if (!answer.more) stopReading();
    return answer.text;
  };
  const levels: ReturnType<typeof pickerList>["fields"][] = [];
  for (let depth = 1; depth <= path.length; depth++) levels.push(await openLevel(path.slice(0, depth)));
  const result = await withSurfaceCallback(async (event: Native) => {
    if (event.kind === "query") {
      stopReading();
      const query = queries;
      const { onQuery } = lists.get(JSON.stringify(event.path))!;
      const value = await onQuery(event.query, event.tab, Object.freeze([...event.toggled]));
      if (!isAsyncIterable(value)) return answerOf(event, value, false).text;
      if (query !== queries) return null;
      reading = { iterator: value[Symbol.asyncIterator](), event };
      return readAnswer(reading, true);
    }
    // Null tells that the answers ended.
    if (event.kind === "more") return reading === null ? null : readAnswer(reading, false);
    if (event.kind === "open") {
      // A row that runs a command opens no list of its own: the picker the
      // command shows stands in for it, and none answers here.
      if (event.command !== null) {
        await onCommand?.(event.path.at(-1), Object.freeze(event.path.slice(0, -1)));
        await invokeCommand(event.command, undefined);
        return null;
      }
      return nativeBindings.encodeAnswer("pickerLevel", await openLevel(event.path));
    }
    await onHighlight(event.id, Object.freeze(event.path));
    return null;
  }, (session: number) => request("showPicker", {
    ...top.fields, session, target, highlights: onHighlight != null, opens: onOpen != null, path, levels,
    toggles, query, acceptsQuery, restoreQuery, badgeSide,
  }), (event: Native) => event.kind === "query" || event.kind === "more").finally(stopReading);
  return Object.freeze(result);
}

export async function showInput(options: Opts) {
  const target = transientTarget(options);
  const { title, value, prompt, history, placeholder, onChange } = options;
  const open = (session?: number) => request("showInput", {
    title, value, prompt, target, history, placeholder, session,
  });
  if (onChange == null) return open();
  expectFunction(onChange, "input onChange must be a function");
  const result = await withSurfaceCallback(async (value: unknown) => {
    const answer = (await onChange(value)) ?? {};
    if (typeof answer === "string") return nativeBindings.encodeAnswer("fieldFeedback", { message: answer });
    expectRecord(answer, "input onChange must return text, an object, or nothing");
    return nativeBindings.encodeAnswer("fieldFeedback", answer);
  }, open);
  return Object.freeze(result);
}

export async function showConfirmation(options: Opts) {
  const target = transientTarget(options);
  const { title, message, confirmLabel, cancelLabel } = options;
  return request("showConfirmation", { title, message, confirmLabel, cancelLabel, target });
}

export async function pickFolder(options?: Opts) {
  const value = await request("pickFolder", { target: workspaceDestination(options) });
  return Object.freeze(value.kind === "selected"
    ? { kind: "selected", uri: value.uri }
    : { kind: "dismissed" });
}
