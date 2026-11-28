// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as css from "./queries/css.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "css",
    name: "CSS",
    grammar: "css",
    fileExtensions: ["css"],
    queries: { highlights: css.highlights },
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  css: { lucide: "file-code", color: { dark: "#a37de0", light: "#7a3fc4" } },
};
