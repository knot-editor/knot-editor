// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as yaml from "./queries/yaml.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "yaml",
    name: "YAML",
    grammar: "yaml",
    fileExtensions: ["yaml", "yml"],
    fileNames: [".clang-format", ".clang-tidy", ".clangd", ".yamllint"],
    queries: { highlights: yaml.highlights },
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  yaml: { lucide: "file-cog", color: { dark: "#e06c75", light: "#b8323f" } },
};
