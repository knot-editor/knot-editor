// Parses Ex command lines: the commands the package runs, `:set` arguments,
// and the paths `:e` opens; and completes them through the shared matcher.
import { completion, type InputCompletion } from "knot";

export type BooleanOption = "number" | "relativenumber" | "wrap" | "expandtab" | "ignorecase" | "smartcase";
export type NumberOption = "tabstop" | "shiftwidth";

/** One `:set` argument: turning a boolean option on, off, or over, giving a
 * number option a value, or showing either's value. */
export type SetArgument =
  | { readonly option: BooleanOption; readonly action: "on" | "off" | "toggle" | "show" }
  | { readonly option: NumberOption; readonly action: "show" }
  | { readonly option: NumberOption; readonly action: "set"; readonly value: number };

/** A line of an Ex range: a base and an offset from it. */
export type Address = {
  readonly base:
    | { readonly kind: "line"; readonly line: number }
    | { readonly kind: "current" }
    | { readonly kind: "last" }
    | { readonly kind: "mark"; readonly name: string };
  readonly offset: number;
};

/** The lines an Ex command runs over; `:%` is the first line through `$`. */
export type ExRange = { readonly first: Address; readonly last: Address };

export type SubstituteFlags = {
  /** Every match on a line, not the first. */
  readonly global: boolean;
  /** `i` ignores case, `I` respects it, null leaves it to the options. */
  readonly ignoreCase: boolean | null;
  /** Count the matches only. */
  readonly count: boolean;
  /** No error when nothing matches. */
  readonly quiet: boolean;
};

/** What `:sort` flags ask for: `!` reverses, `i` ignores case, `n` sorts by
 * the first number, `u` keeps the first of equal lines. */
export type SortOptions = {
  readonly reverse: boolean;
  readonly ignoreCase: boolean;
  readonly numeric: boolean;
  readonly unique: boolean;
};

export type ExCommand =
  /** `:w`, or `:w <file>`, which writes a copy; `force` replaces an existing file. */
  | { readonly kind: "write"; readonly path: string | null; readonly force: boolean }
  /** `:sav <file>`: the document becomes that file's, written now. */
  | { readonly kind: "save-as"; readonly path: string; readonly force: boolean }
  /** `:q`, and `:bd` and `:close`, which close the tab as `ctrl-w c` does;
   * `force` discards its changes. */
  | { readonly kind: "quit"; readonly force: boolean }
  /** `:wq`, or with `ifChanged` `:x`, which writes only a changed document. */
  | { readonly kind: "write-quit"; readonly ifChanged: boolean }
  /** `:wa`: save every modified document that has a file. */
  | { readonly kind: "write-all" }
  /** `:qa`, and `:qa!`, which does the same: Knot keeps unsaved text. */
  | { readonly kind: "quit-all" }
  /** `:wqa` and `:xa`: save every modified document, then quit. */
  | { readonly kind: "write-quit-all" }
  /** `:e`, or `:e!`, which discards the document's changes: without a path it
   * reverts the document to its file, with one it opens that file instead. */
  | { readonly kind: "edit"; readonly path: string | null; readonly force: boolean }
  /** `:<line>`, 1-based, or null for `:$`. */
  | { readonly kind: "line"; readonly line: number | null }
  | { readonly kind: "set"; readonly arguments: readonly SetArgument[] }
  /** `:s`, over `range` or the current line. An empty `pattern` is the last
   * search pattern. */
  | {
    readonly kind: "substitute";
    readonly range: ExRange | null;
    readonly pattern: string;
    readonly replacement: string;
    readonly flags: SubstituteFlags;
  }
  /** `:split`, `:vsplit`, `:new` and `:vnew`: a new pane below, or to the
   * right, showing `path`, or with none the same document, or for `:new` and
   * `:vnew` an untitled one. */
  | { readonly kind: "split"; readonly direction: "down" | "right"; readonly path: string | null; readonly blank: boolean }
  /** `:enew`: an untitled document in this pane. */
  | { readonly kind: "enew" }
  /** `:bn` and `:bp`: the pane's next or previous tab. */
  | { readonly kind: "cycle-buffer"; readonly forward: boolean }
  /** `:b <name>`: the open document that `name` matches. */
  | { readonly kind: "buffer"; readonly name: string }
  /** `:only`: close the other panes. */
  | { readonly kind: "only" }
  /** `:u` and `:red`. */
  | { readonly kind: "undo" | "redo" }
  /** `:pwd`. */
  | { readonly kind: "pwd" }
  /** `:d` and `:y`: the lines of `range`, or `count` lines from its last, into
   * `register` as `dd` and `yy` do. */
  | {
    readonly kind: "delete" | "yank";
    readonly range: ExRange | null;
    readonly register: string | null;
    readonly count: number | null;
  }
  /** `:m` and `:t`, `:co`: the lines of `range` moved or copied below `destination`. */
  | { readonly kind: "move" | "copy"; readonly range: ExRange | null; readonly destination: Address }
  /** `:>` and `:<`, shifting the lines `amount` times. */
  | {
    readonly kind: "shift";
    readonly range: ExRange | null;
    readonly direction: ">" | "<";
    readonly amount: number;
    readonly count: number | null;
  }
  /** `:j`, joining the lines as `J` does, or with `force` without adding spaces. */
  | { readonly kind: "join"; readonly range: ExRange | null; readonly force: boolean; readonly count: number | null }
  /** `:sort`, over `range` or every line. */
  | { readonly kind: "sort"; readonly range: ExRange | null; readonly options: SortOptions }
  /** `:delmarks {marks}`: these letter marks, or with `!` every lowercase
   * mark of the buffer, which is `names` null. */
  | { readonly kind: "delmarks"; readonly names: readonly string[] | null }
  /** `:marks`, or `:marks {names}`: the listing of marks, all or the named. */
  | { readonly kind: "marks"; readonly names: string | null }
  /** `:noh`, which hides the search highlights until the next search. */
  | { readonly kind: "nohlsearch" }
  /** An empty line, which does nothing. */
  | { readonly kind: "none" }
  | { readonly kind: "error"; readonly message: string };

/** Command names, each with the shortest abbreviation Vim accepts. */
const NAMES: readonly (readonly [string, number])[] = [
  ["write", 1], ["quit", 1], ["wq", 2], ["xit", 1], ["exit", 3], ["edit", 1], ["set", 2], ["saveas", 3],
  ["nohlsearch", 3], ["substitute", 1], ["split", 2], ["vsplit", 2],
  ["wall", 2], ["qall", 2], ["wqall", 3], ["xall", 2],
  ["bnext", 2], ["bprevious", 2], ["bdelete", 2], ["buffer", 1], ["enew", 3], ["new", 3], ["vnew", 3],
  ["only", 2], ["close", 3], ["undo", 1], ["redo", 3], ["pwd", 2],
  ["delete", 1], ["yank", 1], ["move", 1], ["copy", 2], ["join", 1], ["sort", 3],
  ["delmarks", 4], ["marks", 5],
];

const BOOLEANS: Readonly<Record<string, BooleanOption>> = {
  number: "number", nu: "number",
  relativenumber: "relativenumber", rnu: "relativenumber",
  wrap: "wrap",
  expandtab: "expandtab", et: "expandtab",
  ignorecase: "ignorecase", ic: "ignorecase",
  smartcase: "smartcase", scs: "smartcase",
};

const NUMBERS: Readonly<Record<string, NumberOption>> = {
  tabstop: "tabstop", ts: "tabstop",
  shiftwidth: "shiftwidth", sw: "shiftwidth",
};

/** The largest tab size editors use. */
const MAX_SIZE = 32;

export function parseEx(text: string): ExCommand {
  let line = text.replace(/^[\s:]+/, "").trimEnd();
  if (line === "") return { kind: "none" };
  if (/^\d+$/.test(line)) return { kind: "line", line: Math.max(1, Number(line)) };
  if (line === "$") return { kind: "line", line: null };
  const parsed = parseRange(line);
  if (parsed.range !== null && parsed.rest === "") return error(`E492: Not an editor command: ${line}`);
  const range = parsed.range;
  line = parsed.rest;
  const shift = /^([<>]+)\s*(.*)$/.exec(line);
  if (shift !== null) {
    const count = parseCount(shift[2]!, false);
    if (typeof count === "string") return error(count);
    return { kind: "shift", range, direction: shift[1]![0] as ">" | "<", amount: shift[1]!.length, count: count.count };
  }
  const match = /^([a-zA-Z]+)(!?)\s*(.*)$/.exec(line);
  const name = match === null ? null : fullName(match[1]!);
  if (match === null || name === null) return error(`E492: Not an editor command: ${line}`);
  const force = match[2] === "!";
  const argument = match[3]!;
  if (name === "substitute") return parseSubstitute(range, argument);
  if (name === "sort") return parseSort(range, force, argument);
  if (name === "delete" || name === "yank" || name === "join") {
    const parsed = parseCount(argument, name !== "join");
    if (typeof parsed === "string") return error(parsed);
    if (name === "join") return { kind: "join", range, force, count: parsed.count };
    return { kind: name, range, register: parsed.register, count: parsed.count };
  }
  if (name === "delmarks") return range === null ? parseDelmarks(force, argument) : error("E481: No range allowed");
  if (name === "marks") {
    if (range !== null) return error("E481: No range allowed");
    return { kind: "marks", names: argument === "" ? null : argument.replace(/\s+/g, "") };
  }
  if (name === "move" || name === "copy") {
    const destination = parseAddress(argument);
    if (destination === null || destination.rest.trim() !== "") return error("E14: Invalid address");
    return { kind: name, range, destination: destination.address };
  }
  if (range !== null) return error("E481: No range allowed");
  if (name === "set") return parseSet(argument);
  if (name === "edit") {
    return { kind: "edit", path: argument === "" ? null : argument, force };
  }
  if (name === "write") return { kind: "write", path: argument === "" ? null : argument, force };
  if (name === "split" || name === "vsplit" || name === "new" || name === "vnew") {
    const direction = name === "split" || name === "new" ? "down" : "right";
    return { kind: "split", direction, path: argument === "" ? null : argument, blank: name.endsWith("new") };
  }
  if (name === "buffer") return argument === "" ? { kind: "none" } : { kind: "buffer", name: argument };
  if (name === "saveas") {
    return argument === "" ? error("E471: Argument required") : { kind: "save-as", path: argument, force };
  }
  if (argument !== "") return error(`E488: Trailing characters: ${argument}`);
  switch (name) {
    case "nohlsearch": return { kind: "nohlsearch" };
    case "quit":
    case "bdelete":
    case "close": return { kind: "quit", force };
    case "enew": return { kind: "enew" };
    case "bnext": return { kind: "cycle-buffer", forward: true };
    case "bprevious": return { kind: "cycle-buffer", forward: false };
    case "only": return { kind: "only" };
    case "undo": return { kind: "undo" };
    case "redo": return { kind: "redo" };
    case "pwd": return { kind: "pwd" };
    case "wall": return { kind: "write-all" };
    case "qall": return { kind: "quit-all" };
    case "wqall":
    case "xall": return { kind: "write-quit-all" };
    case "wq": return { kind: "write-quit", ifChanged: false };
    default: return { kind: "write-quit", ifChanged: true };
  }
}

/** The range at the start of `line` and what follows it. `%` is every line;
 * `,` joins two addresses; an address is a number, `.`, `$` or `'x`, then
 * any `+N` and `-N` offsets, and an offset alone counts from the current
 * line. */
function parseRange(line: string): { readonly range: ExRange | null; readonly rest: string } {
  if (line.startsWith("%")) {
    const first: Address = { base: { kind: "line", line: 1 }, offset: 0 };
    return { range: { first, last: { base: { kind: "last" }, offset: 0 } }, rest: line.slice(1).trimStart() };
  }
  const first = parseAddress(line);
  if (first === null) return { range: null, rest: line };
  let rest = first.rest;
  let last = first.address;
  const comma = /^\s*,/.exec(rest);
  if (comma !== null) {
    const second = parseAddress(rest.slice(comma[0].length));
    if (second === null) return { range: null, rest: line };
    last = second.address;
    rest = second.rest;
  }
  return { range: { first: first.address, last }, rest: rest.trimStart() };
}

function parseAddress(text: string): { readonly address: Address; readonly rest: string } | null {
  const base = /^\s*(?:(\d+)|(\.)|(\$)|'(.))/.exec(text);
  let rest = base === null ? text.trimStart() : text.slice(base[0].length);
  let kind: Address["base"];
  if (base === null) kind = { kind: "current" };
  else if (base[1] !== undefined) kind = { kind: "line", line: Number(base[1]) };
  else if (base[2] !== undefined) kind = { kind: "current" };
  else if (base[3] !== undefined) kind = { kind: "last" };
  else kind = { kind: "mark", name: base[4]! };
  let offset = 0;
  let any = base !== null;
  for (let step = /^\s*([+-])(\d*)/.exec(rest); step !== null; step = /^\s*([+-])(\d*)/.exec(rest)) {
    offset += (step[1] === "-" ? -1 : 1) * (step[2] === "" ? 1 : Number(step[2]));
    rest = rest.slice(step[0].length);
    any = true;
  }
  return any ? { address: { base: kind, offset }, rest } : null;
}

/** `:s/pattern/replacement/flags` with any delimiter a letter, digit, backslash,
 * `"` or `|` is not; a backslash before the delimiter makes it literal. */
function parseSubstitute(range: ExRange | null, text: string): ExCommand {
  const delimiter = text[0];
  if (delimiter === undefined || /[\p{L}\p{N}\\"|\s]/u.test(delimiter)) {
    return error(`E492: Not an editor command: s${text}`);
  }
  let index = 1;
  const field = (): string => {
    let out = "";
    while (index < text.length && text[index] !== delimiter) {
      if (text[index] === "\\" && index + 1 < text.length) {
        if (text[index + 1] !== delimiter) out += "\\";
        index++;
      }
      out += text[index++];
    }
    index++;
    return out;
  };
  const pattern = field();
  const replacement = field();
  const flags = { global: false, ignoreCase: null as boolean | null, count: false, quiet: false };
  for (const flag of text.slice(Math.min(index, text.length)).trim()) {
    if (flag === "g") flags.global = !flags.global;
    else if (flag === "i") flags.ignoreCase = true;
    else if (flag === "I") flags.ignoreCase = false;
    else if (flag === "n") flags.count = true;
    else if (flag === "e") flags.quiet = true;
    else return error(`E488: Trailing characters: ${text.slice(Math.min(index, text.length)).trim()}`);
  }
  return { kind: "substitute", range, pattern, replacement, flags };
}

/** The optional register and count after `:d`, `:y`, `:>`, and `:j`. */
function parseCount(
  text: string,
  registers: boolean,
): { readonly register: string | null; readonly count: number | null } | string {
  const match = /^(?:([a-zA-Z"+*_])\s*)?(\d+)?$/.exec(text);
  if (match === null || (match[1] !== undefined && !registers)) return `E488: Trailing characters: ${text}`;
  const count = match[2] === undefined ? null : Number(match[2]);
  if (count === 0) return "E939: Positive count required";
  return { register: match[1] ?? null, count };
}

/** `:sort[!] [inu]`; a pattern is not supported. */
function parseSort(range: ExRange | null, reverse: boolean, text: string): ExCommand {
  const flags = text.replace(/\s+/g, "");
  if (!/^[inu]*$/.test(flags)) return error(`E474: Invalid argument: ${text}`);
  return {
    kind: "sort",
    range,
    options: { reverse, ignoreCase: flags.includes("i"), numeric: flags.includes("n"), unique: flags.includes("u") },
  };
}

/** `:delmarks[!] {marks}`: letters and ranges of one case such as `a-d`. */
function parseDelmarks(all: boolean, text: string): ExCommand {
  if (all) return text === "" ? { kind: "delmarks", names: null } : error(`E474: Invalid argument: ${text}`);
  if (text === "") return error("E471: Argument required");
  const names: string[] = [];
  const letters = text.replace(/\s+/g, "");
  for (let index = 0; index < letters.length; index++) {
    const first = letters[index]!;
    if (!/^[a-zA-Z]$/.test(first)) return error(`E475: Invalid argument: ${text}`);
    if (letters[index + 1] !== "-") {
      names.push(first);
      continue;
    }
    const last = letters[index + 2];
    const same = last !== undefined && /^[a-zA-Z]$/.test(last) && /[a-z]/.test(first) === /[a-z]/.test(last);
    if (!same || last < first) return error(`E475: Invalid argument: ${text}`);
    for (let code = first.charCodeAt(0); code <= last.charCodeAt(0); code++) names.push(String.fromCharCode(code));
    index += 2;
  }
  return { kind: "delmarks", names };
}

function fullName(typed: string): string | null {
  if (typed === "t") return "copy";
  for (const [name, shortest] of NAMES) {
    if (typed.length >= shortest && name.startsWith(typed)) return name;
  }
  return null;
}

function error(message: string): ExCommand {
  return { kind: "error", message };
}

/** `:set` arguments: `opt`, `noopt`, `invopt`, `opt!`, `opt?`, `opt=N`, and
 * `opt:N`. */
function parseSet(text: string): ExCommand {
  const parsed: SetArgument[] = [];
  for (const word of text.split(/\s+/).filter((word) => word !== "")) {
    const match = /^([a-z]+)([!?]|[=:](.*))?$/.exec(word);
    if (match === null) return error(`E518: Unknown option: ${word}`);
    const [, name, suffix, value] = match as unknown as [string, string, string | undefined, string | undefined];
    const number = NUMBERS[name];
    if (number !== undefined) {
      if (suffix === undefined || suffix === "?") {
        parsed.push({ option: number, action: "show" });
      } else if (value !== undefined && /^\d+$/.test(value) && Number(value) >= 1 && Number(value) <= MAX_SIZE) {
        parsed.push({ option: number, action: "set", value: Number(value) });
      } else {
        return error(`E474: Invalid argument: ${word}`);
      }
      continue;
    }
    const plain = BOOLEANS[name];
    const negated = name.startsWith("no") ? BOOLEANS[name.slice(2)] : undefined;
    const inverted = name.startsWith("inv") ? BOOLEANS[name.slice(3)] : undefined;
    const option = plain ?? negated ?? inverted;
    if (option === undefined) {
      return error(`E518: Unknown option: ${name}`);
    }
    if (value !== undefined || (suffix !== undefined && plain === undefined)) {
      return error(`E474: Invalid argument: ${word}`);
    }
    const action = suffix === "?" ? "show" : suffix === "!" || inverted !== undefined ? "toggle"
      : negated !== undefined ? "off" : "on";
    parsed.push({ option, action });
  }
  return { kind: "set", arguments: parsed };
}

/** Options completed by `:set`, each under its full name with its short form. */
const OPTIONS: readonly (readonly [string, string])[] = [
  ["number", "nu"], ["relativenumber", "rnu"], ["wrap", ""], ["expandtab", "et"],
  ["ignorecase", "ic"], ["smartcase", "scs"],
  ["tabstop", "ts"], ["shiftwidth", "sw"],
];

/** Completions for the Ex line `text`, best first: command names while the
 * line has no space, then `:set` option names for the last word, keeping its
 * `no` or `inv` prefix. Each item's value is the whole new line. */
export async function completeEx(text: string): Promise<InputCompletion[]> {
  const name = /^(\s*:?\s*)([a-zA-Z]*)$/.exec(text);
  if (name !== null) {
    const names = NAMES.map(([full]) => full);
    const matches = await completion.match(name[2]!, names);
    return matches.map(({ index, ranges }) => ({
      label: names[index]!,
      value: `${name[1]}${names[index]}`,
      matches: ranges,
    }));
  }
  // No option begins with `no` or `inv`, so they are prefixes to keep.
  const set = /^(\s*:?\s*se(?:t)?\s+(?:.*\s)?(?:no|inv)?)([a-z]*)$/.exec(text);
  if (set === null) return [];
  const head = set[1]!;
  const typed = set[2]!;
  // Full names and short forms are matched, and each option is listed once,
  // under its full name, at its best match.
  const candidates = OPTIONS.flatMap(([full, short]) => (short === "" ? [full] : [full, short]));
  const items: InputCompletion[] = [];
  for (const { index, ranges } of await completion.match(typed, candidates)) {
    const option = OPTIONS.find(([full, short]) => full === candidates[index] || short === candidates[index])!;
    const [full, short] = option;
    if (items.some((item) => item.label === full)) continue;
    items.push({
      label: full,
      value: `${head}${full}`,
      ...(short === "" ? {} : { description: short }),
      ...(candidates[index] === full ? { matches: ranges } : {}),
    });
  }
  return items;
}

/** The `:e` line `text` lists files for: the line up to the path, and the path
 * typed so far. `:e` alone lists files too; null for any other line. */
export function fileCompletionTarget(text: string): { readonly head: string; readonly query: string } | null {
  const match = /^(\s*:?\s*(?:e|ed|edi|edit)!?)(?:\s+(.*))?$/.exec(text);
  return match === null ? null : { head: match[1]!, query: match[2] ?? "" };
}

/** The `:b` line `text` lists open documents for: the line up to the name,
 * and the name typed so far; null for any other line. */
export function bufferCompletionTarget(text: string): { readonly head: string; readonly query: string } | null {
  const match = /^(\s*:?\s*(?:b|bu|buf|buff|buffe|buffer)!?)\s+(.*)$/.exec(text);
  return match === null ? null : { head: match[1]!, query: match[2]! };
}

/** The text `:e` takes for the resource `uri`: a file's path, or the URI. */
export function pathOfUri(uri: string): string {
  if (!uri.startsWith("file://")) return uri;
  const path = decodeURIComponent(uri.slice("file://".length));
  return /^\/[a-zA-Z]:\//.test(path) ? path.slice(1) : path;
}

/** The URI `:e` opens for `path`: a URI as it is, an absolute path as a
 * file URI, and a relative one in `directory`, a directory URI, or null
 * when there is none. */
export function resolvePath(path: string, directory: string | null): string | null {
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(path)) return path;
  const drive = /^[a-zA-Z]:[\\/]/.test(path);
  const segments = path.split(drive ? /[\\/]/ : "/").map((segment) => encodeURIComponent(segment));
  if (drive) return `file:///${segments[0]!.replace("%3A", ":")}${normalize(segments.slice(1)).join("/")}`;
  if (path.startsWith("/")) return `file://${normalize(segments).join("/")}`;
  if (directory === null) return null;
  const base = /^([a-zA-Z][a-zA-Z0-9+.-]*:\/\/[^/]*)(.*)$/.exec(directory);
  if (base === null) return null;
  return `${base[1]}${normalize([...base[2]!.split("/"), ...segments]).join("/")}`;
}

/** The directory URI holding the resource at `uri`. */
export function directoryOf(uri: string): string {
  return uri.slice(0, uri.lastIndexOf("/"));
}

/** Path segments without `.`, `..`, or empty ones, after a leading empty
 * segment, so they join into an absolute path. */
function normalize(segments: readonly string[]): string[] {
  const kept: string[] = [];
  for (const segment of segments) {
    if (segment === "" || segment === ".") continue;
    if (segment === "..") kept.pop();
    else kept.push(segment);
  }
  return ["", ...kept];
}
