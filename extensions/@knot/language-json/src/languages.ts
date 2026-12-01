// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as json from "./queries/json.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "json",
    name: "JSON",
    grammar: "json",
    fileExtensions: ["json", "webmanifest", "geojson"],
    fileNames: [".prettierrc", ".babelrc", "composer.lock", "flake.lock", ".watchmanconfig"],
    queries: { highlights: json.highlights },
  },
  {
    id: "jsonc",
    name: "JSON with Comments",
    grammar: "json",
    fileExtensions: ["jsonc", "code-workspace"],
    fileNames: [
      "tsconfig.json",
      "jsconfig.json",
      ".eslintrc.json",
      "devcontainer.json",
      ".eslintrc",
      ".jshintrc",
      ".swcrc",
      ".devcontainer.json",
      "tsconfig.base.json",
    ],
    queries: { highlights: json.highlights },
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  json: { lucide: "file-braces", color: { dark: "#e5c07b", light: "#a07400" } },
  jsonc: { lucide: "file-braces", color: { dark: "#e5c07b", light: "#a07400" } },
};
