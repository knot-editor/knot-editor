// The text of the Version Control output: the block of each command, the
// debug lines, and the end of the log that is kept.

/** The most text the log keeps. */
export const LIMIT = 256 * 1024;

/** One command a backend ran. */
export type LogEntry = {
  readonly backend: string;
  readonly repository: string;
  readonly command: string;
  readonly output: string;
  readonly failed: boolean;
};

/** The time of day as `HH:MM:SS.mmm`, for debug lines. */
export function stamp(date: Date): string {
  return date.toTimeString().slice(0, 8) + "." + String(date.getMilliseconds()).padStart(3, "0");
}

/** The text of the block of `entry`. */
export function block({ backend, repository, command, output, failed }: LogEntry): string {
  const body = output === "" || output.endsWith("\n") ? output : `${output}\n`;
  return `[${backend}] ${repository}\n$ ${command}\n${body}${failed ? "Failed" : "Done"}\n\n`;
}

/** `text` cut to at most `LIMIT` characters, from the start of a line. */
export function trimmed(text: string): string {
  if (text.length <= LIMIT) return text;
  const cut = text.indexOf("\n", text.length - LIMIT);
  return cut === -1 ? text.slice(text.length - LIMIT) : text.slice(cut + 1);
}
