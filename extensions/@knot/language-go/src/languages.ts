// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as folds from "./queries/folds.js";
import * as go from "./queries/go.js";
import * as indents from "./queries/indents.js";
import * as symbols from "./queries/symbols.js";
import * as textobjects from "./queries/textobjects.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "go",
    name: "Go",
    grammar: "go",
    fileExtensions: ["go"],
    queries: {
      highlights: go.highlights,
      indents: indents.go,
      folds: folds.go,
      symbols: symbols.go,
      textobjects: textobjects.go,
    },
    // gofmt indents with tabs.
    settings: { "editor.insertSpaces": false },
    comments: { line: ["//"], block: ["/*", "*/"] },
    brackets: [
      { open: "{", close: "}" },
      { open: "[", close: "]" },
      { open: "(", close: ")" },
      { open: '"', close: '"', notIn: ["string", "comment"] },
      { open: "'", close: "'", notIn: ["string", "comment"] },
      { open: "`", close: "`", notIn: ["string", "comment"] },
    ],
    autoCloseBefore: ";:.,=}])>",
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  go: { lucide: "file-code", color: { dark: "#4dc9e6", light: "#007d9c" } },
};
