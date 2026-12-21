// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as folds from "./queries/folds.js";
import * as indents from "./queries/indents.js";
import * as symbols from "./queries/symbols.js";
import * as textobjects from "./queries/textobjects.js";
import * as yaml from "./queries/yaml.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "yaml",
    name: "YAML",
    grammar: "yaml",
    fileExtensions: ["yaml", "yml"],
    fileNames: [".clang-format", ".clang-tidy", ".clangd", ".yamllint"],
    queries: {
      highlights: yaml.highlights,
      indents: indents.yaml,
      folds: folds.yaml,
      symbols: symbols.yaml,
      textobjects: textobjects.yaml,
    },
    // YAML forbids tab indentation; its convention is two spaces.
    settings: { "editor.tabSize": 2, "editor.insertSpaces": true },
    comments: { line: ["#"] },
    brackets: [
      { open: "{", close: "}" },
      { open: "[", close: "]" },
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
  yaml: { lucide: "file-cog", color: { dark: "#e06c75", light: "#b8323f" } },
};
