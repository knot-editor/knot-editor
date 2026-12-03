// Turns a text search's results into picker rows: a section per file headed
// by its path, and a row per matching line with its line number as the hint
// and the matches highlighted. A row's ID names the match it opens.
import type { PickerAnswer, PickerRow, PickerSection, TextSearchResult } from "knot";

/** The most UTF-16 units of a line a row shows. */
export const MAX_LABEL = 200;

/** The section of the row that says more lines matched than are shown. */
const MORE_SECTION = "more:";

/** A match a row opens: the file, the zero-based line, and the UTF-16 range
 * of the line's text that matched. */
export type Match = { uri: string; line: number; start: number; end: number };

export function rowId(match: Match): string {
  return `${match.line}:${match.start}:${match.end}:${match.uri}`;
}

export function parseRowId(id: string): Match | null {
  const found = /^(\d+):(\d+):(\d+):([^]+)$/.exec(id);
  if (found === null) return null;
  return { line: Number(found[1]), start: Number(found[2]), end: Number(found[3]), uri: found[4]! };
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
 * header starts with its root's name.
 */
export function answerFor(result: TextSearchResult, severalRoots: boolean): PickerAnswer {
  const rows: PickerRow[] = [];
  const sections: PickerSection[] = [];
  for (const file of result.files) {
    const section = file.uri;
    sections.push({ id: section, label: severalRoots ? `${rootName(file.directory)}/${file.path}` : file.path });
    for (const line of file.lines) {
      const { label, matches } = labelFor(line.text, line.ranges);
      const [start, end] = line.ranges[0] ?? [0, 0];
      rows.push({
        id: rowId({ uri: file.uri, line: line.line, start, end }),
        label,
        labelMatches: matches,
        hint: `${line.line + 1}`,
        section,
      });
    }
  }
  if (result.more) {
    sections.push({ id: MORE_SECTION, label: null });
    const shown = rows.length;
    rows.push({ id: MORE_SECTION, label: `Showing the first ${shown} matches`, disabled: true, section: MORE_SECTION });
  }
  return { rows, sections };
}

/** An answer of one disabled row saying why nothing is listed. */
export function messageAnswer(message: string): PickerAnswer {
  return { rows: [{ id: "message:", label: message, disabled: true }] };
}
