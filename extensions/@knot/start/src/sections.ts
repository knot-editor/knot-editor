// The start surface's text: a heading per section and a line per row, with
// the command each row runs as its line action.
import type { ContributionCommand, JsonValue } from "knot";

/** One row: a label, a detail shown after it, and the command it runs. */
export type Row = {
  label: string;
  detail: string | null;
  command: string;
  arguments?: JsonValue;
};

export type Section = { id: string; title: string; rows: readonly Row[] };

/** The sections in the order of `order`, the ones it does not list following
 * in their own order. Sections without rows are left out. */
export function orderSections(sections: readonly Section[], order: readonly string[]): Section[] {
  const listed = order.flatMap((id) => sections.filter((section) => section.id === id));
  const rest = sections.filter((section) => !order.includes(section.id));
  return [...listed, ...rest].filter((section) => section.rows.length > 0);
}

export type Rendered = { text: string; actions: (ContributionCommand | null)[] };

function actionOf(row: Row): ContributionCommand {
  const arguments_ = row.arguments;
  if (arguments_ === undefined || arguments_ === null) return row.command;
  return { name: row.command, arguments: arguments_ as { readonly [key: string]: JsonValue } };
}

/** The Markdown text of `sections`, and the action of each of its lines. */
export function render(sections: readonly Section[]): Rendered {
  const lines: string[] = ["# Start"];
  const actions: (ContributionCommand | null)[] = [null];
  for (const section of sections) {
    lines.push("", `## ${section.title}`, "");
    actions.push(null, null, null);
    for (const row of section.rows) {
      lines.push(row.detail === null || row.detail === "" ? row.label : `${row.label}  ${row.detail}`);
      actions.push(actionOf(row));
    }
  }
  return { text: `${lines.join("\n")}\n`, actions };
}
