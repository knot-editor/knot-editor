// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as query from "./queries/query.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "query",
    name: "Tree-sitter Query",
    grammar: "query",
    fileExtensions: ["scm"],
    queries: { highlights: query.highlights },
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  query: { lucide: "file-code" },
};
