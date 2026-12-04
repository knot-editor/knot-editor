// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as dockerfile from "./queries/dockerfile.js";
import * as injections from "./queries/injections.js";
import * as symbols from "./queries/symbols.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "dockerfile",
    name: "Dockerfile",
    grammar: "dockerfile",
    fileExtensions: ["dockerfile", "containerfile"],
    fileNames: ["Dockerfile", "Containerfile"],
    queries: {
      highlights: dockerfile.highlights,
      injections: injections.dockerfile,
      symbols: symbols.dockerfile,
    },
    comments: { line: ["#"] },
    brackets: [
      { open: "[", close: "]" },
      { open: "(", close: ")" },
      { open: "{", close: "}" },
      { open: '"', close: '"', notIn: ["string", "comment"] },
      { open: "'", close: "'", notIn: ["string", "comment"] },
    ],
    autoCloseBefore: ",;:)}]",
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  dockerfile: { lucide: "container", color: { dark: "#4aa3df", light: "#1b6ca8" } },
};
