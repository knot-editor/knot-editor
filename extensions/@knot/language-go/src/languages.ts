// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as go from "./queries/go.js";
import * as symbols from "./queries/symbols.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "go",
    name: "Go",
    grammar: "go",
    fileExtensions: ["go"],
    queries: { highlights: go.highlights, symbols: symbols.go },
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  go: { lucide: "file-code", color: { dark: "#4dc9e6", light: "#007d9c" } },
};
