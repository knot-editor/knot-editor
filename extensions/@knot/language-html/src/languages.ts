// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as folds from "./queries/folds.js";
import * as html from "./queries/html.js";
import * as indents from "./queries/indents.js";
import * as injections from "./queries/injections.js";
import * as symbols from "./queries/symbols.js";
import * as textobjects from "./queries/textobjects.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "html",
    name: "HTML",
    grammar: "html",
    fileExtensions: ["html", "htm", "xhtml"],
    queries: {
      highlights: html.highlights,
      injections: injections.html,
      indents: indents.html,
      folds: folds.html,
      symbols: symbols.html,
      textobjects: textobjects.html,
    },
    // Two spaces is the common convention for markup.
    settings: { "editor.tabSize": 2, "editor.insertSpaces": true },
    // Markdown injects HTML into its HTML blocks, so a commented Markdown
    // line toggles with these.
    comments: { block: ["<!--", "-->"] },
    brackets: [
      { open: "{", close: "}" },
      { open: "[", close: "]" },
      { open: "(", close: ")" },
      { open: '"', close: '"', notIn: ["string", "comment"] },
      { open: "'", close: "'", notIn: ["string", "comment"] },
    ],
    autoCloseBefore: ";:.,=}])>\"'<",
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  html: { lucide: "file-code", color: { dark: "#e8774f", light: "#c2410c" } },
};
