// Turns a text search's results into the text of a results tab: a header line
// per file, its path, then a line per matching line, `  42: text`, with a blank
// line between files. Each line of a file opens a match: a match line its own,
// the header the file's first. File names are bold, line numbers and matches
// colored, as decorations of the buffer.
import type { ByteRange, ContributionCommand, EditorContribution, TextSearchResult } from "knot";
import { headings, sourceOf } from "./rows.js";
import type { Source } from "./rows.js";

export const OPEN_RESULT = "search.open-result";
export const FILE_NAME_COLOR = "editor.generated.heading";
export const UNTITLED_COLOR = "search.untitled";
export const LINE_NUMBER_COLOR = "editor.generated.detail";
export const MATCH_COLOR = "editor.findMatch";

/** A match a line of the results opens: its source, the zero-based line, the
 * UTF-16 range of the line's text that matched, and that text as searched, to
 * find the line again once the file changed. */
export type ResultMatch = Source & { line: number; start: number; end: number; text: string };

export type RenderedResults = {
  text: string;
  /** The command of each line, as `setText` takes them. */
  actions: (ContributionCommand | null)[];
  contributions: EditorContribution[];
  /** The lines that show a match, ascending, with the match each opens and
   * the byte range of the line's first match in the text. */
  matches: { line: number; match: ResultMatch; range: ByteRange }[];
  /** How many matches the lines hold, and in how many files. */
  count: number;
  files: number;
  /** Whether the search found more lines than it returned. */
  more: boolean;
};

/** The UTF-8 length of the first `end` UTF-16 units of `text`. */
export function utf8Length(text: string, end = text.length): number {
  let length = 0;
  for (let index = 0; index < end; index++) {
    const unit = text.charCodeAt(index);
    if (unit < 0x80) length += 1;
    else if (unit < 0x800) length += 2;
    else if (unit >= 0xd800 && unit < 0xdc00) {
      length += 4;
      index += 1;
    } else length += 3;
  }
  return length;
}

export function openCommand(match: ResultMatch): ContributionCommand {
  return { name: OPEN_RESULT, arguments: match };
}

/** The results text of a search. With several roots a file's header starts
 * with its root's name. */
export function render(result: TextSearchResult, severalRoots: boolean): RenderedResults {
  const lines: string[] = [];
  const actions: (ContributionCommand | null)[] = [];
  const contributions: EditorContribution[] = [];
  const matches: RenderedResults["matches"] = [];
  let offset = 0;
  let count = 0;
  const add = (text: string, action: ContributionCommand | null) => {
    lines.push(text);
    actions.push(action);
    offset += utf8Length(text) + 1;
  };
  const names = headings(result, severalRoots);
  for (const [index, file] of result.files.entries()) {
    if (lines.length > 0) add("", null);
    const first = file.lines[0];
    const header = names[index]!;
    contributions.push({
      range: { startByteOffset: offset, endByteOffset: offset + utf8Length(header) },
      decoration: { color: file.document === null ? FILE_NAME_COLOR : UNTITLED_COLOR, style: "text", fontWeight: 700 },
    });
    add(header, first === undefined ? null : openCommand(matchOf(sourceOf(file), first)));
    // Aligned within the file, so a later file never shifts the lines before it.
    const width = String((file.lines.at(-1)?.line ?? 0) + 1).length;
    for (const line of file.lines) {
      const number = String(line.line + 1).padStart(width + 2);
      const prefix = `${number}: `;
      const indent = line.text.length - line.text.trimStart().length;
      const shown = line.text.slice(indent).trimEnd();
      contributions.push({
        range: { startByteOffset: offset, endByteOffset: offset + number.length + 1 },
        decoration: { color: LINE_NUMBER_COLOR, style: "text" },
      });
      const textStart = offset + prefix.length;
      let firstRange: ByteRange | null = null;
      for (const [from, to] of line.ranges) {
        const start = Math.max(from - indent, 0);
        const end = Math.min(to - indent, shown.length);
        count += 1;
        if (start >= end) continue;
        const range = {
          startByteOffset: textStart + utf8Length(shown, start),
          endByteOffset: textStart + utf8Length(shown, end),
        };
        firstRange ??= range;
        contributions.push({ range, decoration: { color: MATCH_COLOR, style: "background" } });
      }
      const match = matchOf(sourceOf(file), line);
      matches.push({ line: lines.length, match, range: firstRange ?? { startByteOffset: textStart, endByteOffset: textStart } });
      add(prefix + shown, openCommand(match));
    }
  }
  return {
    text: lines.length === 0 ? "" : `${lines.join("\n")}\n`,
    actions,
    contributions,
    matches,
    count,
    files: result.files.length,
    more: result.more,
  };
}

function matchOf(source: Source, line: TextSearchResult["files"][number]["lines"][number]): ResultMatch {
  const [start, end] = line.ranges[0] ?? [0, 0];
  return { ...source, line: line.line, start, end, text: line.text };
}

/** What the results tab's bar says about them. */
export function summary(rendered: RenderedResults): string {
  if (rendered.files === 0) return "No matches";
  const matches = `${rendered.count} ${rendered.count === 1 ? "match" : "matches"}`;
  const files = `${rendered.files} ${rendered.files === 1 ? "file" : "files"}`;
  return rendered.more ? `First ${matches} in ${files}` : `${matches} in ${files}`;
}

/** Where a match is now in a file whose lines are `lines`: its own line when
 * that still reads as searched, else the nearest line that does, else the
 * nearest line holding the matched text, else its line number as it was. */
export function relocate(lines: readonly string[], match: ResultMatch): { line: number; start: number; end: number } {
  const exact = nearest(lines, match.line, (text) => text === match.text);
  if (exact !== null) return { line: exact, start: match.start, end: match.end };
  const needle = match.text.slice(match.start, match.end);
  const holding = needle === "" ? null : nearest(lines, match.line, (text) => text.includes(needle));
  if (holding !== null) {
    const start = lines[holding]!.indexOf(needle);
    return { line: holding, start, end: start + needle.length };
  }
  const line = Math.max(0, Math.min(match.line, lines.length - 1));
  const end = Math.min(match.start, lines[line]?.length ?? 0);
  return { line, start: end, end };
}

function nearest(lines: readonly string[], from: number, accepts: (text: string) => boolean): number | null {
  for (let distance = 0; distance < lines.length + from; distance++) {
    for (const line of distance === 0 ? [from] : [from - distance, from + distance]) {
      if (line >= 0 && line < lines.length && accepts(lines[line]!)) return line;
    }
  }
  return null;
}

/** The include and exclude globs of the files field: comma-separated, an
 * exclude starting with `!`. */
export function globs(text: string): { include: string[]; exclude: string[] } {
  const include: string[] = [];
  const exclude: string[] = [];
  for (const part of text.split(",")) {
    const glob = part.trim();
    if (glob.startsWith("!")) {
      if (glob.length > 1) exclude.push(glob.slice(1).trim());
    } else if (glob !== "") include.push(glob);
  }
  return { include, exclude };
}

/** The index of the match after or before the line `line`, wrapping. */
export function stepIndex(matches: readonly { readonly line: number }[], line: number, forward: boolean): number {
  if (forward) return Math.max(matches.findIndex((match) => match.line > line), 0);
  const before = matches.filter((match) => match.line < line).length;
  return (before > 0 ? before : matches.length) - 1;
}
