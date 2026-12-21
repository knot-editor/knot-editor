// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as folds from "./queries/folds.js";
import * as indents from "./queries/indents.js";
import * as ruby from "./queries/ruby.js";
import * as symbols from "./queries/symbols.js";
import * as textobjects from "./queries/textobjects.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "ruby",
    name: "Ruby",
    grammar: "ruby",
    fileExtensions: ["rb", "gemspec", "rake"],
    fileNames: ["Gemfile", "Rakefile"],
    interpreters: ["ruby"],
    queries: { highlights: ruby.highlights, indents: indents.ruby, folds: folds.ruby, symbols: symbols.ruby, textobjects: textobjects.ruby },
    settings: { "editor.tabSize": 2 },
    comments: { line: ["#"] },
    brackets: [
      { open: "{", close: "}" },
      { open: "[", close: "]" },
      { open: "(", close: ")" },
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
  ruby: { lucide: "file-code", color: { dark: "#e59090", light: "#cc0000" } },
};
