// The histories of the bar's fields, newest first.

export const HISTORY_LIMIT = 100;

/** `list` with `entry` moved to its front, within the limit. */
export function remembered(list: readonly string[], entry: string): string[] {
  return [entry, ...list.filter((other) => other !== entry)].slice(0, HISTORY_LIMIT);
}
