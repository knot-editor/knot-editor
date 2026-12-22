// Turns a text search's results into picker rows: a section per file headed
// by its path, and a row per matching line with its line number as the hint
// and the matches highlighted. A row's ID names the match it opens.
import type { PickerAnswer, PickerRow, PickerSection, TextSearchFile, TextSearchResult } from "knot";
import { SEARCHING } from "./options.js";

/** The most UTF-16 units of a line a row shows. */
export const MAX_LABEL = 200;

/** What a match is in: a file, or an open document that has none. */
export type Source = { uri: string | null; document: string | null };

/** A match a row opens: its source, the zero-based line, and the UTF-16
 * range of the line's text that matched. */
export type Match = Source & { line: number; start: number; end: number };

export function sourceOf(file: TextSearchFile): Source {
  return { uri: file.uri, document: file.document };
}

export function rowId(match: Match): string {
  return `${match.line}:${match.start}:${match.end}:${match.document ?? ""}:${match.uri ?? ""}`;
}

export function parseRowId(id: string): Match | null {
  const found = /^(\d+):(\d+):(\d+):([^:]*):([^]*)$/.exec(id);
  if (found === null) return null;
  const [, line, start, end, document, uri] = found;
  return {
    line: Number(line),
    start: Number(start),
    end: Number(end),
    document: document === "" ? null : document!,
    uri: uri === "" ? null : uri!,
  };
}

/** The heading of each file of a result: its path, started with its root's
 * name when there are several roots. A document without a file is its title
 * in brackets, numbered from the second, since every untitled one has the
 * same title. */
export function headings(result: TextSearchResult, severalRoots: boolean): string[] {
  let documents = 0;
  return result.files.map((file) => {
    if (file.document !== null) {
      documents += 1;
      return `[${file.path}${documents > 1 ? ` ${documents}` : ""}]`;
    }
    return severalRoots ? `${rootName(file.directory ?? "")}/${file.path}` : file.path;
  });
}

/** The last segment of a directory URI. */
export function rootName(uri: string): string {
  const trimmed = uri.replace(/\/+$/, "");
  return trimmed.slice(trimmed.lastIndexOf("/") + 1);
}

/** The units kept before a match that starts far into a long line. */
const CONTEXT = 20;

/**
 * The line's text as a row shows it: without leading whitespace, and cut to
 * `MAX_LABEL` units, starting a little before the first match when that is
 * far into the line, with the ranges shifted to match.
 */
export function labelFor(text: string, ranges: readonly (readonly [number, number])[]) {
  const indent = text.length - text.trimStart().length;
  const first = ranges[0]?.[0] ?? indent;
  const cut = first - indent > MAX_LABEL / 2;
  const start = cut ? first - CONTEXT : indent;
  const prefix = cut ? "…" : "";
  const label = prefix + text.slice(start, start + MAX_LABEL).trimEnd();
  const shift = prefix.length - start;
  const matches = ranges
    .map(([from, to]) => [Math.max(from + shift, prefix.length), Math.min(to + shift, label.length)] as [number, number])
    .filter(([from, to]) => from < to);
  return { label, matches };
}

/**
 * The picker answer for a search's results. With several roots a file's
 * header starts with its root's name. The footer names `key`, which opens the
 * results in a tab, and how many lines are listed, and says when the search is
 * still `searching`.
 */
export function answerFor(result: TextSearchResult, severalRoots: boolean, key: string, searching = false): PickerAnswer {
  const rows: PickerRow[] = [];
  const sections: PickerSection[] = [];
  const names = headings(result, severalRoots);
  for (const [index, file] of result.files.entries()) {
    const section = file.uri ?? file.document ?? "";
    sections.push({ id: section, label: names[index]! });
    for (const line of file.lines) {
      const { label, matches } = labelFor(line.text, line.ranges);
      const [start, end] = line.ranges[0] ?? [0, 0];
      rows.push({
        id: rowId({ ...sourceOf(file), line: line.line, start, end }),
        label,
        labelMatches: matches,
        hint: `${line.line + 1}`,
        section,
      });
    }
  }
  const lines = `${rows.length} matching ${rows.length === 1 ? "line" : "lines"}`;
  const count = searching ? `${SEARCHING} ${lines}` : result.more ? `first ${lines}` : lines;
  return { rows, sections, footer: `${key} Open results in a tab · ${count}` };
}

/** The footer while a search has found nothing yet. */
export function searchingFooter(key: string): string {
  return `${key} Open results in a tab · ${SEARCHING}`;
}

/** An answer of one disabled row saying why nothing is listed. */
export function messageAnswer(message: string): PickerAnswer {
  return { rows: [{ id: "message:", label: message, disabled: true }] };
}
