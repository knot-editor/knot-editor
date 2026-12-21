// The languages this package registers: one per LSP language ID, each
// claiming the file names, extensions, and shebang interpreters detection
// matches.
import type { LanguageDefinition } from "knot";
import * as dtd from "./queries/dtd.js";
import * as symbols from "./queries/symbols.js";
import * as textobjects from "./queries/textobjects.js";
import * as xml from "./queries/xml.js";

export const LANGUAGES: readonly LanguageDefinition[] = [
  {
    id: "xml",
    name: "XML",
    grammar: "xml",
    fileExtensions: [
      "xml", "xsd", "xsl", "xslt", "svg", "plist", "rss", "atom", "xaml", "wsdl", "resx",
      "csproj", "fsproj", "vbproj", "props", "targets", "iml",
    ],
    queries: { highlights: xml.highlights, indents: xml.indents, folds: xml.folds, symbols: symbols.xml, textobjects: textobjects.xml },
    comments: { block: ["<!--", "-->"] },
    autoCloseBefore: "/>",
    brackets: [
      // A "<" is typed in text and before names, so it never closes itself.
      { open: "<", close: ">", autoClose: false },
      { open: '"', close: '"', notIn: ["string", "comment"] },
      { open: "'", close: "'", notIn: ["string", "comment"] },
    ],
  },
  {
    id: "dtd",
    name: "DTD",
    grammar: "dtd",
    fileExtensions: ["dtd"],
    queries: { highlights: dtd.highlights, folds: dtd.folds },
    comments: { block: ["<!--", "-->"] },
    autoCloseBefore: ">)",
    brackets: [
      { open: "<", close: ">", autoClose: false },
      { open: "(", close: ")" },
      { open: '"', close: '"', notIn: ["string", "comment"] },
      { open: "'", close: "'", notIn: ["string", "comment"] },
    ],
  },
];

/** The `file.<id>` icon of each language: a Lucide glyph, in a color of the
 * language's own where it has one (the `icon.<id>` color key). */
export const FILE_ICONS: Readonly<
  Record<string, { lucide: string; color?: { dark: string; light: string } }>
> = {
  xml: { lucide: "file-code", color: { dark: "#d9a05b", light: "#a15c0b" } },
  dtd: { lucide: "file-code", color: { dark: "#d9a05b", light: "#a15c0b" } },
};
