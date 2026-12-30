import { invokeCommand } from "./commands.js";
import { request } from "./requests.js";
import { withSurfaceCallback } from "./surfaces.js";
import { optionalWindowAuthority } from "./targets.js";
import {
  arrayItems, expectFunction, expectRecord, flag, historyEntries, iconRef, optionalText, type Opts, type Rec, record,
  string, textRange,
} from "./values.js";
import { workspaceDestination } from "./windows.js";

function pickerItem(value: unknown) {
  expectRecord(value, "picker item must be an object");
  return {
    id: string(value.id, "picker item ID must be text"),
    label: string(value.label, "picker item label must be text"),
    description: optionalText(value.description),
    detail: optionalText(value.detail),
    hint: optionalText(value.hint),
    icon: iconRef(value.icon),
    selected: value.selected === true,
    disabled: value.disabled === true,
    tabs: value.tabs == null ? [] : arrayItems(value.tabs, (tab: unknown) => string(tab, "picker item tab must be text")),
    section: value.section == null ? null : string(value.section, "picker item section must be text"),
    badge: pickerBadge(value.badge),
    actions: value.actions == null
      ? [] : arrayItems(value.actions, (action: unknown) => string(action, "picker item action must be text")),
    opens: value.opens === true || value.command != null,
    command: value.command == null ? null : string(value.command, "picker item command must be a command name"),
  };
}

function pickerBadge(value: unknown) {
  if (value == null) return null;
  expectRecord(value, "picker item badge must be an object");
  return {
    text: string(value.text, "picker item badge text must be text"),
    color: string(value.color, "picker item badge color must be a theme color key"),
  };
}

function pickerSection(value: unknown) {
  expectRecord(value, "picker section must be an object");
  return {
    id: string(value.id, "picker section ID must be text"),
    label: optionalText(value.label),
  };
}

function pickerAction(value: unknown) {
  expectRecord(value, "picker action must be an object");
  return {
    id: string(value.id, "picker action ID must be text"),
    label: string(value.label, "picker action label must be text"),
    icon: iconRef(value.icon),
  };
}

function pickerToggle(value: unknown) {
  expectRecord(value, "picker toggle must be an object");
  const icon = iconRef(value.icon);
  if (icon == null) throw new TypeError("picker toggle icon is required");
  if (value.toggled != null && typeof value.toggled !== "boolean") throw new TypeError("picker toggle toggled must be a boolean");
  return {
    id: string(value.id, "picker toggle ID must be text"),
    icon,
    tooltip: optionalText(value.tooltip),
    toggled: value.toggled === true,
  };
}

function pickerTab(value: unknown) {
  expectRecord(value, "picker tab must be an object");
  return {
    id: string(value.id, "picker tab ID must be text"),
    label: string(value.label, "picker tab label must be text"),
    placeholder: optionalText(value.placeholder),
  };
}

function inputCompletion(value: unknown) {
  expectRecord(value, "input completion must be an object");
  return {
    label: string(value.label, "input completion label must be text"),
    value: string(value.value, "input completion value must be text"),
    description: optionalText(value.description),
    hint: optionalText(value.hint),
    icon: iconRef(value.icon),
    matches: value.matches == null ? null : arrayItems(value.matches, textRange),
    descriptionMatches: value.descriptionMatches == null ? null : arrayItems(value.descriptionMatches, textRange),
  };
}

export async function matchCandidates(query: unknown, candidates: unknown, options?: Opts) {
  const text = string(query, "match query must be text");
  const list = arrayItems(candidates, (candidate: unknown) => string(candidate, "match candidate must be text"));
  const styles = options == null ? null : record(options, "match options must be an object").styles;
  const named = styles == null ? null : arrayItems(styles, (style: unknown) => string(style, "match style must be text"));
  const found = await request("matchCandidates", text, list, named);
  return Object.freeze(found.map((match: Native) => Object.freeze({
    index: match.index,
    ranges: Object.freeze(match.ranges.map((range: Native) => Object.freeze([range[0], range[1]]))),
  })));
}

export function transientTarget(options: unknown) {
  expectRecord(options, "transient options are required");
  return optionalWindowAuthority(options.target);
}

function pickerRow(value: unknown) {
  const item = pickerItem(value);
  const fields = value as Rec;
  return {
    ...item,
    labelMatches: fields.labelMatches == null ? null : arrayItems(fields.labelMatches, textRange),
    descriptionMatches: fields.descriptionMatches == null
      ? null : arrayItems(fields.descriptionMatches, textRange),
  };
}

// The rows an `onQuery` answered and the sections they group into: the
// answer's own, or the list's when it answered with rows alone.
function pickerAnswer(value: unknown, declared: ReturnType<typeof pickerSection>[]) {
  if (Array.isArray(value)) return { rows: arrayItems(value, pickerRow), sections: declared, footer: null, tab: null };
  expectRecord(value, "picker onQuery must return rows or an object with rows");
  const rows = arrayItems(value.rows, pickerRow);
  const sections = value.sections == null ? declared : arrayItems(value.sections, pickerSection);
  if (new Set(sections.map((section) => section.id)).size !== sections.length) {
    throw new TypeError("picker section IDs must be unique");
  }
  for (const row of rows) {
    if (row.section != null && !sections.some((section) => section.id === row.section)) {
      throw new TypeError("picker item section must name one of the picker's sections");
    }
  }
  const footer = value.footer == null ? null : string(value.footer, "picker footer must be text");
  const tab = value.tab == null ? null : string(value.tab, "picker tab must be text");
  return { rows, sections, footer, tab };
}

function isAsyncIterable(value: unknown): value is AsyncIterable<unknown> {
  return typeof value === "object" && value !== null && Symbol.asyncIterator in value;
}

// The validated description of one list of a picker: the top level's options
// or what `onOpen` answered.
type PickerSpec = {
  title: string;
  onQuery: ((query: string, tab: string | null, toggled: readonly string[]) => unknown) | undefined;
  items: ReturnType<typeof pickerItem>[];
  tabs: ReturnType<typeof pickerTab>[];
  initialTab: number;
  sections: ReturnType<typeof pickerSection>[];
  actions: ReturnType<typeof pickerAction>[];
  checkOpens: (rows: { opens: boolean; command: string | null }[]) => void;
};

function pickerSpec(options: Opts, hasOnOpen: boolean): PickerSpec {
  const title = string(options.title, "picker title must be text");
  const onQuery = options.onQuery;
  if (onQuery != null) {
    if (options.items != null) throw new TypeError("picker onQuery must be a function and excludes items");
    expectFunction(onQuery, "picker onQuery must be a function and excludes items");
  }
  const checkOpens = (rows: { opens: boolean; command: string | null }[]) => {
    if (!hasOnOpen && rows.some((row) => row.opens && row.command === null)) {
      throw new TypeError("picker items that open require onOpen");
    }
  };
  const items = onQuery == null ? arrayItems(options.items, pickerItem) : [];
  checkOpens(items);
  const tabs = options.tabs == null ? [] : arrayItems(options.tabs, pickerTab);
  if (new Set(tabs.map((tab) => tab.id)).size !== tabs.length) {
    throw new TypeError("picker tab IDs must be unique");
  }
  let initialTab = 0;
  if (options.initialTab != null) {
    initialTab = tabs.findIndex((tab) => tab.id === options.initialTab);
    if (initialTab < 0) throw new TypeError("picker initialTab must name one of its tabs");
  }
  const sections = options.sections == null ? [] : arrayItems(options.sections, pickerSection);
  if (new Set(sections.map((section) => section.id)).size !== sections.length) {
    throw new TypeError("picker section IDs must be unique");
  }
  for (const item of items) {
    if (item.section != null && !sections.some((section) => section.id === item.section)) {
      throw new TypeError("picker item section must name one of the picker's sections");
    }
  }
  const actions = options.actions == null ? [] : arrayItems(options.actions, pickerAction);
  if (new Set(actions.map((action) => action.id)).size !== actions.length) {
    throw new TypeError("picker action IDs must be unique");
  }
  for (const item of items) {
    if (item.actions.some((id: string) => !actions.some((action) => action.id === id))) {
      throw new TypeError("picker item actions must name the picker's actions");
    }
  }
  return { title, onQuery, items, tabs, initialTab, sections, actions, checkOpens };
}

function pickerLevelDescriptor(spec: PickerSpec) {
  return {
    title: spec.title,
    items: spec.items,
    queried: spec.onQuery != null,
    tabs: spec.tabs,
    initialTab: spec.tabs[spec.initialTab]?.id ?? null,
    sections: spec.sections,
    actions: spec.actions,
  };
}

export async function showPicker(options: Opts) {
  const target = transientTarget(options);
  const onOpen = options.onOpen;
  if (onOpen != null) expectFunction(onOpen, "picker onOpen must be a function");
  const path = options.path == null
    ? [] : arrayItems(options.path, (id: unknown) => string(id, "picker path must be row IDs"));
  if (path.length > 0 && onOpen == null) throw new TypeError("picker path requires onOpen");
  const top = pickerSpec(options, onOpen != null);
  const { title, items, tabs, initialTab, sections, actions } = top;
  const onHighlight = options.onHighlight;
  const onCommand = options.onCommand;
  if (onCommand != null) expectFunction(onCommand, "picker onCommand must be a function");
  const toggles = options.toggles == null ? [] : arrayItems(options.toggles, pickerToggle);
  if (new Set(toggles.map((toggle) => toggle.id)).size !== toggles.length) {
    throw new TypeError("picker toggle IDs must be unique");
  }
  if (toggles.length > 0 && top.onQuery == null) throw new TypeError("picker toggles require onQuery");
  const query = options.query == null ? "" : string(options.query, "picker query must be text");
  const acceptsQuery = options.acceptsQuery == null
    ? false : flag(options.acceptsQuery, "picker acceptsQuery must be a boolean");
  const restoreQuery = options.restoreQuery == null
    ? false : flag(options.restoreQuery, "picker restoreQuery must be a boolean");
  const badgeSide = options.badgeSide == null ? "start" : options.badgeSide;
  if (badgeSide !== "start" && badgeSide !== "end") {
    throw new TypeError('picker badgeSide must be "start" or "end"');
  }
  // The lists opened so far, by the path that opened them.
  const specs = new Map<string, PickerSpec>([["[]", top]]);
  // The command each row that runs one names, by the path that opens it.
  const commandRows = new Map<string, string>();
  const noteCommands = (at: readonly string[], rows: readonly { id: string; command: string | null }[]) => {
    for (const row of rows) if (row.command !== null) commandRows.set(JSON.stringify([...at, row.id]), row.command);
  };
  noteCommands([], items);
  const openLevel = async (at: readonly string[]) => {
    const level = await (onOpen as (path: readonly string[]) => unknown)(Object.freeze([...at]));
    expectRecord(level, "picker onOpen must return a picker level");
    const spec = pickerSpec(level, true);
    specs.set(JSON.stringify(at), spec);
    noteCommands(at, spec.items);
    return spec;
  };
  const answerOf = (event: Native, value: unknown, more: boolean) => {
    const spec = specs.get(JSON.stringify(event.path))!;
    const answer = pickerAnswer(value, spec.sections);
    spec.checkOpens(answer.rows);
    noteCommands(event.path, answer.rows);
    const switched = answer.tab !== null && answer.tab !== event.tab && spec.tabs.some((tab) => tab.id === answer.tab);
    return { ...answer, more: more && !switched };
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
      return first ? answerOf(from.event, [], false) : null;
    }
    const answer = answerOf(from.event, value, true);
    if (!answer.more) stopReading();
    return answer;
  };
  const levels: ReturnType<typeof pickerLevelDescriptor>[] = [];
  for (let depth = 1; depth <= path.length; depth++) {
    levels.push(pickerLevelDescriptor(await openLevel(path.slice(0, depth))));
  }
  if (onHighlight == null && top.onQuery == null && onOpen == null && commandRows.size === 0 && tabs.length === 0
    && sections.length === 0 && actions.length === 0 && query === "" && !acceptsQuery
    && !restoreQuery && badgeSide === "start") {
    return request("showPicker", title, items, target);
  }
  if (onHighlight != null) expectFunction(onHighlight, "picker onHighlight must be a function");
  const result = await withSurfaceCallback(async (event: Native) => {
    if (event.kind === "query") {
      stopReading();
      const query = queries;
      const spec = specs.get(JSON.stringify(event.path))!;
      const value = await spec.onQuery!(event.query, event.tab, Object.freeze([...event.toggled]));
      if (!isAsyncIterable(value)) return answerOf(event, value, false);
      if (query !== queries) return null;
      reading = { iterator: value[Symbol.asyncIterator](), event };
      return readAnswer(reading, true);
    }
    // Null tells that the answers ended.
    if (event.kind === "more") return reading === null ? null : readAnswer(reading, false);
    if (event.kind === "open") {
      // A row that runs a command opens no list of its own: the picker the
      // command shows stands in for it, and none answers here.
      const command = commandRows.get(JSON.stringify(event.path));
      if (command !== undefined) {
        await onCommand?.(event.path.at(-1), Object.freeze(event.path.slice(0, -1)));
        await invokeCommand(command, undefined);
        return null;
      }
      return pickerLevelDescriptor(await openLevel(event.path));
    }
    await onHighlight!(event.id, Object.freeze(event.path));
    return null;
  }, (session: number) => request(
    "followPicker", title, items, target, session,
    top.onQuery == null ? 0 : 1, onHighlight == null ? 0 : 1, tabs, initialTab, sections, actions, query,
    onOpen == null && commandRows.size === 0 ? 0 : 1, path, levels, toggles, acceptsQuery ? 1 : 0,
    badgeSide === "end" ? 1 : 0, restoreQuery ? 1 : 0,
  ), (event: Native) => event.kind === "query" || event.kind === "more").finally(stopReading);
  return Object.freeze(result);
}

export async function showInput(options: Opts) {
  const target = transientTarget(options);
  const title = string(options.title, "input title must be text");
  const value = optionalText(options.value);
  const prompt = optionalText(options.prompt);
  const history = historyEntries(options.history);
  const placeholder = optionalText(options.placeholder);
  const onChange = options.onChange;
  if (onChange == null) {
    return request("showInput", title, value, prompt, target, history, placeholder);
  }
  expectFunction(onChange, "input onChange must be a function");
  const result = await withSurfaceCallback(async (value: unknown) => {
    const answer = await onChange(value);
    if (typeof answer === "string") return { message: answer, items: [] };
    if (answer == null) return { message: null, items: [] };
    expectRecord(answer, "input onChange must return text, an object, or nothing");
    return {
      message: optionalText(answer.message),
      items: answer.items == null ? [] : arrayItems(answer.items, inputCompletion),
    };
  }, (session: number) => request("followInput", title, value, prompt, target, history, placeholder, session));
  return Object.freeze(result);
}

export async function showConfirmation(options: Opts) {
  const target = transientTarget(options);
  const title = string(options.title, "confirmation title must be text");
  const message = optionalText(options.message);
  const confirmLabel = optionalText(options.confirmLabel);
  const cancelLabel = optionalText(options.cancelLabel);
  return request("showConfirmation", title, message, confirmLabel, cancelLabel, target);
}

export async function pickFolder(options?: Opts) {
  const value = await request("pickFolder", workspaceDestination(options));
  return Object.freeze(value.kind === "selected"
    ? { kind: "selected", uri: value.uri }
    : { kind: "dismissed" });
}
