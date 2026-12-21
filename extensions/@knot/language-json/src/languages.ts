// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as folds from "./queries/folds.js";
import * as indents from "./queries/indents.js";
import * as json from "./queries/json.js";
import * as symbols from "./queries/symbols.js";
import * as textobjects from "./queries/textobjects.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "json",
    name: "JSON",
    grammar: "json",
    fileExtensions: ["json", "webmanifest", "geojson"],
    fileNames: [".prettierrc", ".babelrc", "composer.lock", "flake.lock", ".watchmanconfig"],
    queries: {
      highlights: json.highlights,
      indents: indents.json,
      folds: folds.json,
      symbols: symbols.json,
      textobjects: textobjects.json,
    },
    // JSON's convention is two spaces.
    settings: { "editor.tabSize": 2 },
    brackets: [
      { open: "{", close: "}" },
      { open: "[", close: "]" },
      { open: '"', close: '"', notIn: ["string", "comment"] },
    ],
    autoCloseBefore: ";:.,=}])>",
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
    queries: {
      highlights: json.highlights,
      indents: indents.json,
      folds: folds.json,
      symbols: symbols.json,
      textobjects: textobjects.json,
    },
    comments: { line: ["//"], block: ["/*", "*/"] },
    // JSON's convention is two spaces.
    settings: { "editor.tabSize": 2 },
    brackets: [
      { open: "{", close: "}" },
      { open: "[", close: "]" },
      { open: '"', close: '"', notIn: ["string", "comment"] },
    ],
    autoCloseBefore: ";:.,=}])>",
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
