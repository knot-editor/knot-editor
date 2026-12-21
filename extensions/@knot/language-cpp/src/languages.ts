// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as cpp from "./queries/cpp.js";
import * as folds from "./queries/folds.js";
import * as indents from "./queries/indents.js";
import * as symbols from "./queries/symbols.js";
import * as textobjects from "./queries/textobjects.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "cpp",
    name: "C++",
    grammar: "cpp",
    fileExtensions: ["cpp", "cc", "cxx", "hpp", "hh", "hxx"],
    queries: { highlights: cpp.highlights, indents: indents.cpp, folds: folds.cpp, symbols: symbols.cpp, textobjects: textobjects.cpp },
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
  cpp: { lucide: "file-code", color: { dark: "#7aa2d9", light: "#2f5e9e" } },
};
