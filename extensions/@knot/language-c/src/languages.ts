// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches. C++ composes its highlight query the way nvim-treesitter's
// `; inherits:` does: C's query comes first, so the more specific C++
// patterns after it win.
import type { LanguageDefinition } from "knot";
import * as c from "./queries/c.js";
import * as cpp from "./queries/cpp.js";
import * as injections from "./queries/injections.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "c",
    name: "C",
    grammar: "c",
    fileExtensions: ["c", "h"],
    queries: { highlights: c.highlights },
  },
  {
    id: "cpp",
    name: "C++",
    grammar: "cpp",
    fileExtensions: ["cpp", "cc", "cxx", "c++", "hpp", "hh", "hxx", "h++", "ipp", "inl", "tpp"],
    queries: { highlights: c.highlights + cpp.highlights, injections: injections.cpp },
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  c: { lucide: "file-code", color: { dark: "#7aa2f7", light: "#3b64c4" } },
  cpp: { lucide: "file-code", color: { dark: "#5c9bd1", light: "#00599c" } },
};
