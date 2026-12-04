// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as bash from "./queries/bash.js";
import * as symbols from "./queries/symbols.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "shellscript",
    name: "Shell Script",
    grammar: "bash",
    fileExtensions: ["sh", "bash", "zsh", "ksh"],
    fileNames: [
      ".bashrc",
      ".bash_profile",
      ".bash_aliases",
      ".profile",
      ".zshrc",
      ".zprofile",
      ".zshenv",
      ".zlogin",
      ".zlogout",
      ".bash_logout",
      ".env",
      ".envrc",
      ".xinitrc",
      "PKGBUILD",
      "APKBUILD",
    ],
    interpreters: ["sh", "bash", "zsh", "dash", "ksh"],
    queries: { highlights: bash.highlights, symbols: symbols.bash },
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  shellscript: { lucide: "file-terminal", color: { dark: "#89e051", light: "#3f8a1c" } },
};
