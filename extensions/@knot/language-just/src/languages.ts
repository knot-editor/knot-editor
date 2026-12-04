// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as folds from "./queries/folds.js";
import * as indents from "./queries/indents.js";
import * as injections from "./queries/injections.js";
import * as just from "./queries/just.js";
import * as symbols from "./queries/symbols.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "just",
    name: "Justfile",
    grammar: "just",
    fileExtensions: ["just"],
    fileNames: ["justfile", ".justfile"],
    queries: {
      highlights: just.highlights,
      injections: injections.just,
      indents: indents.just,
      folds: folds.just,
      symbols: symbols.just,
    },
    comments: { line: ["#"] },
    brackets: [
      { open: "[", close: "]" },
      { open: "(", close: ")" },
      { open: "{", close: "}" },
      { open: '"', close: '"', notIn: ["string", "comment"] },
      { open: "'", close: "'", notIn: ["string", "comment"] },
      { open: "`", close: "`", notIn: ["string", "comment"] },
    ],
    autoCloseBefore: ",;:)}]",
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  just: { lucide: "square-terminal", color: { dark: "#e0a458", light: "#8a5a12" } },
};
