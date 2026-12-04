// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as folds from "./queries/folds.js";
import * as ini from "./queries/ini.js";
import * as symbols from "./queries/symbols.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "ini",
    name: "INI",
    grammar: "ini",
    fileExtensions: ["ini", "cfg"],
    fileNames: [".editorconfig", ".npmrc", "setup.cfg", "tox.ini"],
    queries: { highlights: ini.highlights, folds: folds.ini, symbols: symbols.ini },
    comments: { line: [";", "#"] },
    brackets: [{ open: "[", close: "]" }],
    autoCloseBefore: ",;:)}]",
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of its
 * own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  ini: { lucide: "file-cog", color: { dark: "#9aa0a6", light: "#5f6368" } },
};
