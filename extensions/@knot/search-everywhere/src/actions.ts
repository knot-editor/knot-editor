// Which commands the Actions list offers, and the rows of those a query
// matched.
import type { CommandInfo, CompletionMatch, PickerRow } from "knot";

/** The commands that open the picker; running one from inside it would nest it. */
const PICKER_COMMANDS = new Set(["workspace.search-everywhere", "workspace.go-to-file", "editor.go-to-line", "editor.go-to-symbol", "workbench.show-command-palette"]);

export function offered(commands: readonly CommandInfo[]): CommandInfo[] {
  return commands.filter((command) => !PICKER_COMMANDS.has(command.name));
}

/**
 * The texts a query is matched against: titles, then names, then keywords, so
 * the first hit of a command is its best and the shared matcher ranks all
 * three the way it ranks everything.
 */
export function candidates(commands: readonly CommandInfo[]): string[] {
  return [
    ...commands.map((command) => command.title),
    ...commands.map((command) => command.name),
    ...commands.flatMap((command) => command.keywords),
  ];
}

/** One row for each command matched among its `candidates`, in match order.
 * Only a title match has ranges to highlight. */
export function rankedRows(commands: readonly CommandInfo[], matches: readonly CompletionMatch[]): PickerRow[] {
  const count = commands.length;
  const keywordOwners = commands.flatMap((command, at) => command.keywords.map(() => at));
  const rows: PickerRow[] = [];
  const seen = new Set<number>();
  for (const { index, ranges } of matches) {
    const at = index < 2 * count ? index % count : keywordOwners[index - 2 * count]!;
    if (seen.has(at)) continue;
    seen.add(at);
    const command = commands[at]!;
    rows.push({
      id: command.name,
      label: command.title,
      description: command.description,
      hint: command.key,
      labelMatches: index < count ? ranges : [],
    });
  }
  return rows;
}
