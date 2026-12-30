declare module "knot" {
  export interface DocumentSymbol {
    readonly name: string;
    readonly kind: SymbolKind;
    /** The whole definition. */
    readonly range: ByteRange;
    /** The name within it. */
    readonly nameRange: ByteRange;
    readonly children: readonly DocumentSymbol[];
  }
  export type TextObjectKind = "function" | "class" | "parameter" | "comment" | "tag";
  export interface TextObjectMatch {
    /** The object's contents; null for an object without any, such as an empty
     * body. */
    readonly inner: ByteRange | null;
    /** The whole object. */
    readonly outer: ByteRange;
  }
  export interface TextObjects {
    readonly revision: number;
    readonly defined: boolean;
    readonly matches: readonly TextObjectMatch[];
  }
  export interface TextObjectNeighbors {
    readonly revision: number;
    readonly defined: boolean;
    readonly previousStart: number | null;
    readonly nextStart: number | null;
    readonly previousEnd: number | null;
    readonly nextEnd: number | null;
  }
  export interface DocumentSymbols {
    readonly revision: number;
    readonly symbols: readonly DocumentSymbol[];
  }

  /** A language as registered: its ID and the patterns detection matches. */
  export interface LanguageInfo {
    /** LSP languageId, such as "rust", "typescriptreact", or "shellscript". */
    readonly id: string;
    /** Display name, such as "TypeScript JSX". */
    readonly name: string;
    /** Compiled-in grammar ID; see languages.grammars. */
    readonly grammar: string;
    /** Extensions without the leading dot, matched case-insensitively against
     * the end of a file name, so "d.ts" is possible. The longest match wins,
     * then the latest registration claiming it. */
    readonly fileExtensions: readonly string[];
    /** Exact file names, such as "Makefile"; they win over extensions. */
    readonly fileNames: readonly string[];
    /** Shebang programs, such as "python3"; "#!/usr/bin/env" is looked
     * through, and a versioned program also matches its unversioned name. */
    readonly interpreters: readonly string[];
  }
  /** File patterns a language claims for detection; see LanguageInfo. */
  export interface LanguagePatterns {
    readonly fileExtensions?: readonly string[];
    readonly fileNames?: readonly string[];
    readonly interpreters?: readonly string[];
  }
  /** Comment tokens, without a trailing space. */
  export interface LanguageComments {
    /** Every line comment token. Commenting inserts the first and one space;
     * uncommenting strips the longest token that matches and one following
     * space, so Rust lists "//", "///", and "//!". */
    readonly line?: readonly string[];
    /** Block comment delimiters. A language with no line comment comments
     * by wrapping each line in them. */
    readonly block?: readonly [open: string, close: string];
  }
  /** A bracket pair for matching, auto-closing, and surrounding. A pair whose
   * open equals its close, such as quotes, never takes part in matching. */
  export interface BracketPair {
    readonly open: string;
    readonly close: string;
    /** Whether typing open inserts close; defaults to true. */
    readonly autoClose?: boolean;
    /** Whether Enter between the pair opens an indented middle line;
     * defaults to true unless open equals close. */
    readonly newline?: boolean;
    /** Syntax at the cursor where auto-closing is suppressed: inside a node
     * the highlight query captures as `@string` or `@comment`, or a dotted
     * child of either. */
    readonly notIn?: readonly ("string" | "comment")[];
  }
  /** What a symbol is: the kinds of language servers' document symbols, the
   * tags kinds without an equivalent, and Markdown headings and TOML tables.
   * Each paints the icon `symbol.<kind>`. */
  export type SymbolKind =
    | "file" | "module" | "namespace" | "package" | "class" | "method"
    | "property" | "field" | "constructor" | "enum" | "interface" | "function"
    | "variable" | "constant" | "string" | "number" | "boolean" | "array"
    | "object" | "key" | "null" | "enum-member" | "struct" | "event"
    | "operator" | "type-parameter" | "type" | "macro" | "implementation"
    | "heading" | "table";
  export interface LanguageDefinition extends LanguagePatterns {
    readonly id: string;
    readonly name: string;
    readonly grammar: string;
    /** Tree-sitter queries using nvim-treesitter capture names. Injections
     * name languages by ID, or by a registered file extension such as "py".
     * Indents use nvim-treesitter's `@indent.*` captures and properties, plus
     * `(#set! indent.after_end)`, which limits an `@indent.dedent` to lines
     * after its node, and may add the `has-parent?`, `not-has-parent?`,
     * `kind-eq?`, and `not-kind-eq?` node predicates. Typing reindents a line
     * when a closing capture's match reaches the caret. A language without
     * an indents query keeps the previous line's indentation. Folds capture
     * the nodes whose lines fold as `@fold`: a node spanning several lines is
     * a region from its first line through its last, and a last line that
     * starts with a closing bracket stays visible. A language without a folds
     * query folds by indentation. Symbols follow the tree-sitter tags
     * convention: a node captured as `@definition.<kind>` is a symbol and its
     * `@name` capture is the name; `@reference.*` captures are ignored.
     * Symbols nest by the containment of their nodes, and only the document's
     * own language contributes, not injected layers. The kind is one of
     * `SymbolKind`. Text objects follow nvim-treesitter-textobjects:
     * `@<object>.outer` is the whole object and `@<object>.inner` its
     * contents, for `function`, `class`, `parameter`, `comment`, and `tag`;
     * captures starting with `_` are ignored. Nodes a match captures under
     * one name span from the first to the last. */
    readonly queries: Readonly<{
      highlights: string;
      injections?: string;
      indents?: string;
      folds?: string;
      symbols?: string;
      textobjects?: string;
    }>;
    readonly comments?: LanguageComments;
    /** One list for matching, auto-closing, and surrounding. Matching pairs
     * the bracket tokens of one syntax node; typing an opener inserts its
     * closer, and typing over a selection wraps it. */
    readonly brackets?: readonly BracketPair[];
    /** Characters before which auto-closing applies, besides whitespace and
     * the end of the line. */
    readonly autoCloseBefore?: string;
    /** Setting defaults for documents of this language, by key, such as
     * `{ "editor.insertSpaces": false }`. The registration owns them:
     * disposal or teardown removes them. Each key must be a defined setting
     * and each value must fit its type. They rank below a user value scoped
     * to the language and above a global user value or the definition's
     * default, and a document's own value beats them. */
    readonly settings?: Readonly<Record<string, unknown>>;
  }
  /**
   * Syntax highlighting languages. The latest registration of an ID defines
   * the language, and the latest registration or association claiming a
   * pattern decides detection; disposal or teardown reveals the previous one. Personal config
   * replaces a package's language from post-init, which runs after packages
   * start. Every change re-detects open documents whose language is not
   * explicit. Register in activation, before startup restores windows, so
   * restored documents highlight from their first frame.
   */
  export const languages: Readonly<{
    /**
     * Register a lifecycle-owned language. Queries compile against the grammar
     * before resolution.
     * @throws TypeError for invalid fields, including empty comment or
     * bracket tokens and tokens with surrounding whitespace; HostError with
     * UnknownGrammar, InvalidQuery (details: query "highlights",
     * "injections", "indents", "folds", "symbols", or "textobjects", message, and the 0-indexed row and column),
     * UndefinedSetting or SettingTypeMismatch for `settings`, or
     * Cancelled. */
    register(definition: LanguageDefinition): Promise<Disposable>;
    /**
     * Claim file patterns for a language ID without defining the language, so
     * personal config can redirect detection, such as "mdx" files to
     * "markdown", without replacing a package's registration. The claim takes
     * part in detection like a registration's: the latest claim of a pattern
     * wins, and disposal or teardown reveals the previous one. An unregistered
     * ID paints as "plaintext". Associations do not appear in list.
     * @throws TypeError for invalid fields; HostError with Cancelled. */
    associate(id: string, patterns: LanguagePatterns): Promise<Disposable>;
    /** The registration that defines `id`, queries and editing data
     * included, so a derived language spreads it and changes a key. Pattern
     * lists and every query are present; editing fields are as registered. */
    get(id: string): Promise<LanguageDefinition | null>;
    /** The ID of the language a file URI is detected as by its name alone, or
     * "plaintext". The file need not exist, so this serves a read-only text of
     * a file, such as an old version of it. A document's own language, in
     * `DocumentInfo.language`, can differ: it may come from a shebang or be
     * explicit.
     * @throws TypeError for a URI that is not text; HostError with InvalidUri
     * or Cancelled. */
    forFile(uri: string): Promise<string>;
    /** The language each registered ID resolves to, sorted by ID. */
    list(): Promise<readonly LanguageInfo[]>;
    /** Every compiled-in grammar ID, sorted. */
    grammars(): Promise<readonly string[]>;
  }>;

  export interface CompletionMatch {
    /** The candidate's index in the array passed to `match`. */
    readonly index: number;
    /** UTF-16 ranges of the candidate that matched, sorted and disjoint. */
    readonly ranges: readonly (readonly [start: number, end: number])[];
  }
  /** The editor's shared matcher, which pickers use too. */
  export const completion: Readonly<{
    /** Returns the candidates that match `query`, best first, by the styles of
     * the `completion.styles` setting or by `options.styles`: a candidate
     * matches if any style matches it, ordered by the first style that matches,
     * then by that style's score, then by the order given. A query of only
     * whitespace matches every candidate, in order, with no ranges. */
    match(
      query: string,
      candidates: readonly string[],
      options?: { readonly styles?: readonly string[] },
    ): Promise<readonly CompletionMatch[]>;
  }>;
  /** What a served completion or paste method receives beside its argument. */
  export interface ProviderCallContext {
    /** The window of the command the caller runs in; null outside a command
     * with a window. */
    readonly window: WindowTarget | null;
    /** Aborts when the editor no longer wants the answer: for a completion,
     * when its session closes or the provider is asked again for a new
     * prefix. The editor drops the answer either way; the signal lets a
     * provider stop its own work. */
    readonly signal: CancellationSignal;
  }

  /** What opened a completion list. */
  export type CompletionTrigger =
    /** The user asked for the list (Ctrl-Space). */
    | { readonly kind: "invoked" }
    /** Typing a word character opened it. */
    | { readonly kind: "typed" }
    /** Typing a trigger character the provider declared opened it. */
    | { readonly kind: "character"; readonly character: string };
  /** What the editor asks a completion provider for. */
  export interface CompletionRequest {
    /** The document being completed; `documents.get(document)` gives its
     * buffer, which a provider can keep while the document is open. */
    readonly document: DocumentId;
    readonly revision: number;
    /** Absolute UTF-8 cursor coordinate at revision. */
    readonly cursorByteOffset: number;
    /** The word before the cursor that a candidate replaces. */
    readonly prefix: string;
    /** The language at the cursor; null for plain text. */
    readonly languageId: string | null;
    readonly trigger: CompletionTrigger;
  }
  /**
   * What a candidate is, which picks the icon its row paints: the icon named
   * `completion.<kind>` from the active icon pack.
   */
  export type CompletionKind =
    | "text" | "word" | "keyword" | "snippet" | "function" | "method" | "constructor"
    | "variable" | "constant" | "field" | "property" | "class" | "interface" | "struct"
    | "enum" | "module" | "type" | "unit" | "value" | "file" | "folder" | "color"
    | "event" | "operator" | "reference";
  /** One candidate of a completion list. */
  export interface CompletionItem {
    /** The row's text. */
    readonly label: string;
    /** What Enter inserts in place of the typed prefix. */
    readonly insertText: string;
    /** Defaults to "text". */
    readonly kind?: CompletionKind;
    /** Muted text at the end of the row, such as a type or a source. */
    readonly detail?: string;
    /** What the matcher matches against the typed prefix instead of `label`.
     * A row matched this way highlights no label characters. */
    readonly filterText?: string;
  }
  /** A provider's answer to one completion request. */
  export interface CompletionResult {
    readonly items: readonly CompletionItem[];
    /** True when the items depend on the prefix they were asked for: the
     * editor asks again, with the longer prefix, as the user types, and the
     * new answer replaces these items. Otherwise the editor refilters these
     * items itself and asks no more while the session lasts. */
    readonly incomplete?: boolean;
  }
  /**
   * An editor completion provider, served with `completionContract.serve`.
   * The editor asks every registration, oldest first, and merges their items,
   * ranked by how well they match the prefix; equal matches keep
   * registration order, and items with the same `insertText` appear once. A
   * later registration adds to the others rather than replacing them.
   */
  export interface CompletionProvider {
    /**
     * Return the candidates for `request`, in the editor's window. A throw or
     * an invalid result fails only this provider's part of the completion,
     * and results for a revision the buffer has left are discarded.
     */
    provideCompletions(request: CompletionRequest, context: ProviderCallContext): CompletionResult | Promise<CompletionResult>;
  }
  /** What native paste asks a paste provider for. */
  export interface PasteRequest {
    readonly document: DocumentId;
    readonly revision: number;
    /** The text being pasted. */
    readonly text: string;
    /** The selection the paste replaces, as absolute UTF-8 coordinates at revision. */
    readonly range: readonly [number, number];
    /** The text in `range`; empty for a caret. */
    readonly selectedText: string;
  }
  /**
   * A language's paste provider, served with `pasteContract(languageId).serve`,
   * where the language is the one at the start of the selection (inside a
   * Markdown code fence, the fence's language). The latest registration for
   * the language answers; a language with none pastes synchronously.
   */
  export interface PasteProvider {
    /**
     * Return the text to insert instead of `request.text`, or null to insert
     * it unchanged. A throw or an invalid result inserts `request.text`. The
     * editor makes the edit, as one undo step; an answer for a revision or
     * selection the editor has left is discarded.
     */
    providePaste(request: PasteRequest, context: ProviderCallContext): string | null | Promise<string | null>;
  }
}
