// EditorConfig: turns a folder's `.editorconfig` text into ordered setting
// writes scoped by path globs, in file order so later sections win, plus the
// problems it could not apply.
import type { JsonValue } from "knot";
import { escapeGlob } from "./glob.js";

export type EditorConfigWrite = { key: string; value: JsonValue; scope: { path: string } };

export type EditorConfigResult = { writes: EditorConfigWrite[]; problems: string[] };

/** The section's glob as a path glob below `folder`, or a reason it cannot be one. */
function sectionGlob(folder: string, section: string): string | { error: string } {
  if (/\{\s*-?\d+\.\.-?\d+\s*\}/.test(section)) return { error: "numeric ranges are not supported" };
  let depth = 0;
  let inClass = false;
  for (let index = 0; index < section.length; index += 1) {
    const char = section[index];
    if (char === "\\") index += 1;
    else if (inClass) inClass = char !== "]";
    else if (char === "[") inClass = true;
    else if (char === "{") depth += 1;
    else if (char === "}") depth -= 1;
    if (depth < 0) return { error: "unbalanced braces" };
  }
  if (inClass || depth !== 0) return { error: "unbalanced brackets or braces" };
  const base = escapeGlob(folder);
  return section.includes("/") ? `${base}/${section.replace(/^\//, "")}` : `${base}/**/${section}`;
}

const positiveInteger = (value: string) => (/^\d+$/.test(value) && Number(value) > 0 ? Number(value) : null);

/** The writes of one section's properties, keys and values already lowercased. */
function sectionWrites(properties: Map<string, string>, problems: string[], label: string): [string, JsonValue][] {
  const writes: [string, JsonValue][] = [];
  const get = (name: string) => {
    const value = properties.get(name);
    return value === undefined || value === "unset" ? undefined : value;
  };
  const bad = (name: string, value: string) => problems.push(`${label} ${name}: invalid value "${value}"`);

  const style = get("indent_style");
  if (style === "tab" || style === "space") writes.push(["editor.insertSpaces", style === "space"]);
  else if (style !== undefined) bad("indent_style", style);

  const sizes: number[] = [];
  const addSize = (name: string, accepted: boolean) => {
    const value = get(name);
    if (value === undefined || (accepted && value === "tab")) return;
    const size = positiveInteger(value);
    if (size === null) bad(name, value);
    else sizes.push(size);
  };
  const tabFirst = style === "tab" || get("indent_size") === "tab";
  const order = tabFirst ? ["tab_width", "indent_size"] : ["indent_size", "tab_width"];
  for (const name of order) addSize(name, name === "indent_size");
  if (sizes.length > 0) writes.push(["editor.tabSize", sizes[0]!]);
  if (writes.length > 0) writes.push(["editor.detectIndentation", false]);

  const trim = get("trim_trailing_whitespace");
  if (trim === "true" || trim === "false") writes.push(["files.trimTrailingWhitespace", trim === "true" ? "all" : "off"]);
  else if (trim !== undefined) bad("trim_trailing_whitespace", trim);

  const newline = get("insert_final_newline");
  if (newline === "true" || newline === "false") writes.push(["files.insertFinalNewline", newline === "true"]);
  else if (newline !== undefined) bad("insert_final_newline", newline);

  return writes;
}

/** Parses `.editorconfig` `text` found in `folder`, the folder's path as documents read it. */
export function parseEditorConfig(folder: string, text: string): EditorConfigResult {
  const writes: EditorConfigWrite[] = [];
  const problems: string[] = [];
  let current: { section: string; path: string; properties: Map<string, string> } | null = null;
  const flush = () => {
    if (current === null) return;
    const label = `[${current.section}]`;
    for (const [key, value] of sectionWrites(current.properties, problems, label)) {
      writes.push({ key, value, scope: { path: current.path } });
    }
    current = null;
  };
  let skipping = false;
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (line === "" || line.startsWith("#") || line.startsWith(";")) continue;
    if (line.startsWith("[") && line.endsWith("]")) {
      flush();
      const section = line.slice(1, -1);
      const path = sectionGlob(folder, section);
      if (typeof path === "string") {
        current = { section, path, properties: new Map() };
        skipping = false;
      } else {
        problems.push(`[${section}]: ${path.error}`);
        skipping = true;
      }
      continue;
    }
    const equals = line.indexOf("=");
    if (equals < 0 || current === null || skipping) continue;
    current.properties.set(line.slice(0, equals).trim().toLowerCase(), line.slice(equals + 1).trim().toLowerCase());
  }
  flush();
  return { writes, problems };
}
