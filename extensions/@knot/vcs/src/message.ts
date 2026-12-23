// A commit message as the log shows it: its subject, and its body with the
// lines joined that were broken only to fit a column.

/** The first paragraph of a commit message on one line, as Git reads the subject, and the rest. */
export function splitMessage(message: string): { subject: string; body: string } {
  const [first = "", ...rest] = message.replace(/\r\n/g, "\n").trim().split(/\n[^\S\n]*\n/);
  return { subject: first.split("\n").map((line) => line.trim()).join(" "), body: joinLines(rest.join("\n\n")) };
}

const TRAILER = /^[A-Za-z][A-Za-z0-9-]*: /;
const LIST_ITEM = /^([-*+•]|\d+[.)])\s/;

/** `body` with each paragraph on one line. Lists, indented lines, and the trailers at the end keep their breaks. */
export function joinLines(body: string): string {
  const paragraphs = body.replace(/^\n+|\s+$/g, "").split(/\n(?:[^\S\n]*\n)+/);
  return paragraphs
    .map((paragraph, index) => {
      const lines = paragraph.split("\n").map((line) => line.trimEnd());
      if (index === paragraphs.length - 1 && lines.every((line) => TRAILER.test(line) || /^\s/.test(line))) return lines.join("\n");
      const breaks = (at: number) => /^\s/.test(lines[at]!) || LIST_ITEM.test(lines[at]!) || /^\s/.test(lines[at - 1]!);
      return lines.map((line, at) => (at === 0 ? line : `${breaks(at) ? "\n" : " "}${line}`)).join("");
    })
    .join("\n\n");
}
