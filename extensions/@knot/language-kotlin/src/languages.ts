// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as folds from "./queries/folds.js";
import * as indents from "./queries/indents.js";
import * as kotlin from "./queries/kotlin.js";
import * as symbols from "./queries/symbols.js";
import * as textobjects from "./queries/textobjects.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "kotlin",
    name: "Kotlin",
    grammar: "kotlin",
    fileExtensions: ["kt", "kts"],
    queries: { highlights: kotlin.highlights, indents: indents.kotlin, folds: folds.kotlin, symbols: symbols.kotlin, textobjects: textobjects.kotlin },
    comments: { line: ["//"], block: ["/*", "*/"] },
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
  kotlin: { lucide: "file-code", color: { dark: "#c4a8ff", light: "#7f52ff" } },
};
