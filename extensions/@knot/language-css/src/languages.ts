// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as css from "./queries/css.js";
import * as folds from "./queries/folds.js";
import * as indents from "./queries/indents.js";
import * as symbols from "./queries/symbols.js";
import * as textobjects from "./queries/textobjects.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "css",
    name: "CSS",
    grammar: "css",
    fileExtensions: ["css"],
    queries: { highlights: css.highlights, indents: indents.css, folds: folds.css, symbols: symbols.css, textobjects: textobjects.css },
    comments: { block: ["/*", "*/"] },
    brackets: [
      { open: "{", close: "}" },
      { open: "[", close: "]" },
      { open: "(", close: ")" },
      { open: '"', close: '"', notIn: ["string", "comment"] },
      { open: "'", close: "'", notIn: ["string", "comment"] },
    ],
    autoCloseBefore: ";:.,=}])>",
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  css: { lucide: "file-code", color: { dark: "#a37de0", light: "#7a3fc4" } },
};
