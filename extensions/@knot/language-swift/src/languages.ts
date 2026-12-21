// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as folds from "./queries/folds.js";
import * as indents from "./queries/indents.js";
import * as swift from "./queries/swift.js";
import * as symbols from "./queries/symbols.js";
import * as textobjects from "./queries/textobjects.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "swift",
    name: "Swift",
    grammar: "swift",
    fileExtensions: ["swift"],
    queries: {
      highlights: swift.highlights,
      indents: indents.swift,
      folds: folds.swift,
      symbols: symbols.swift,
      textobjects: textobjects.swift,
    },
    comments: { line: ["//"], block: ["/*", "*/"] },
    brackets: [
      { open: "{", close: "}" },
      { open: "[", close: "]" },
      { open: "(", close: ")" },
      { open: '"', close: '"', notIn: ["string", "comment"] },
    ],
    autoCloseBefore: ";:.,=}])>",
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  swift: { lucide: "file-code", color: { dark: "#f05138", light: "#d63f26" } },
};
