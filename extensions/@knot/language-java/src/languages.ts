// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as java from "./queries/java.js";
import * as symbols from "./queries/symbols.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "java",
    name: "Java",
    grammar: "java",
    fileExtensions: ["java"],
    queries: { highlights: java.highlights, symbols: symbols.java },
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  java: { lucide: "file-code", color: { dark: "#e0a05a", light: "#b0450f" } },
};
