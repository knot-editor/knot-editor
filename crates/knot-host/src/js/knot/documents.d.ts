declare module "knot" {
  const documentIdentity: unique symbol;
  /** Application-allocated identity, preserved across Save As and presentations.
   * Reopening allocates a new identity. A document restored from automatic
   * recovery keeps its identity across restart, so a session record may store
   * it; other identities are restart-local. */
  export type DocumentId = string & { readonly [documentIdentity]: true };
  export interface DocumentInfo {
    readonly id: DocumentId;
    readonly title: string;
    readonly kind: "untitled" | "destination" | "persisted";
    readonly resourceUri: string | null;
    readonly dirty: boolean;
    readonly revision: number;
    readonly buffer: Buffer;
    /** Language ID, set explicitly or detected from the file name and first
     * line. "plaintext" when nothing matched or the ID is not registered; a
     * kept explicit ID reappears once something registers it. Changes
     * publish documentChanged. */
    readonly language: string;
    /** The indentation `editor.insertSpaces`, `editor.indentSize`, and
     * `editor.tabSize` resolve to for this document. Writes to any publish
     * documentChanged. */
    readonly indentation: { readonly style: "spaces" | "tabs"; readonly indentSize: number; readonly tabSize: number };
  }
  /** Current metadata queries do not grant future target validity. Valid during
   * activation, including before any window exists. */
  export interface DocumentDestinationOptions {
    /** Captured at request admission. Omission uses the command's window, or the
     * active window outside a command; missing context rejects. */
    readonly target?: WindowTarget | PaneTarget | ViewTarget;
  }
  export interface OpenDocumentOptions extends DocumentDestinationOptions {
    /** Open a document not already shown in the destination window as that
     * pane's preview tab, replacing its current preview in place. A preview
     * becomes a regular tab when edited, pinned, double-clicked, dragged, or
     * opened again without `preview`. With the `workbench.previewTabs`
     * setting off, a preview request opens a regular tab. */
    readonly preview?: boolean;
    /** Move focus to the opened tab. Defaults to true; false opens the tab
     * and leaves the focus where it was. */
    readonly focus?: boolean;
    /** Place the selection, as UTF-8 byte offsets, once the document is
     * loaded. The open is one jump: the position left is recorded for Back,
     * and nothing is recorded at the file's start. Offsets outside the text
     * leave the selection where it was. */
    readonly selection?: EditorSelection;
    /** How the view scrolls to show `selection`, as for `setSelection`.
     * Defaults to "center". */
    readonly reveal?: "nearest" | "center" | "always-center" | "top" | "bottom";
  }
  export interface DocumentPresentation {
    readonly document: DocumentInfo;
    readonly presentation: PresentationInfo;
  }
  export interface TrackedDocument {
    onDidChange(listener: (now: DocumentInfo, before: DocumentInfo) => void | Promise<void>): Disposable;
    onDidClose(listener: () => void | Promise<void>): Disposable;
  }
  export const documents: Readonly<{
    list(): Promise<readonly DocumentInfo[]>;
    get(id: DocumentId): Promise<DocumentInfo | null>;
    /** File-only Open through the registered provider. Missing files become dirty
     * destinations; directories reject. Reuses an existing tab in the destination
     * window, otherwise creates one in the captured pane. Focus changes during I/O
     * never retarget the request. Resolves after commit without awaiting observers. */
    open(uri: string, options?: OpenDocumentOptions): Promise<DocumentPresentation>;
    /** Opens a file's document like `open` (through the provider, reusing an open
     * document, missing files becoming dirty destinations) but presents no tab.
     * The document closes with the last view that shows it, so the caller is
     * expected to show it; one no view ever shows stays open until closed.
     * @throws HostError as `open` does. */
    load(uri: string, options?: DocumentDestinationOptions): Promise<DocumentInfo>;
    /** Creates a clean, empty ordinary document together with its native tab. */
    createUntitled(options?: DocumentDestinationOptions): Promise<DocumentPresentation>;
    /** Presents a shared live document, reusing its tab in the destination window.
     * Rejects DocumentNotFound after final closure. */
    present(id: DocumentId, options?: DocumentDestinationOptions): Promise<DocumentPresentation>;
    /**
     * Follows every open document. The listener runs for each document already
     * open, then for each one opened later, and may register `onDidChange` and
     * `onDidClose` on the tracked document. Callbacks are delivered in
     * workbench-observation order, one at a time. `onDidChange` reports a
     * change of kind, resource, dirty state, or language with the document
     * now and before; revision-only changes are silent, so read text through
     * the buffer. `onDidClose` fires when the document closes or when the
     * returned disposable ends tracking. Does not wait for `launched`.
     */
    track(listener: (document: DocumentInfo, tracked: TrackedDocument) => void | Promise<void>): Promise<Disposable>;
    /** Replaces the text of a document that has a file with the file's, as one
     * line-diff edit that Undo takes back, and marks it clean. Resolves once the
     * reload commits.
     * @throws HostError with DocumentNotFound, ResourceNotFound for a document
     * without a file, ProviderFailure, or Cancelled when the document changed
     * while the file was read. */
    reload(id: DocumentId): Promise<void>;
    /** Saves the document as Save and Save As do, without a dialog. With `uri`
     * the document is written to that file, replacing what is there, and
     * becomes that file's document; without it, it is saved to its own file.
     * Resolves once the text is written. Rejects for a document without a file
     * when `uri` is omitted.
     * @throws TypeError for a non-text `uri`; HostError with DocumentNotFound,
     * InvalidUri, ResourceNotFound, ResourceAlreadyExists when another open
     * document is that file, ResourceWrongKind, or ProviderFailure. */
    save(id: DocumentId, options?: { readonly uri?: string }): Promise<void>;
    /** Makes a language ID the document's explicit language, or returns it to
     * detection with null. An unregistered ID is accepted and kept, reporting
     * and painting as "plaintext" until a registration provides it. Open, Save As, and restore re-detect
     * only a document whose language is not explicit.
     * @throws TypeError for a non-text language; HostError with
     * DocumentNotFound or Cancelled. */
    setLanguage(id: DocumentId, language: string | null): Promise<void>;
    /** The symbols of a document's language's `symbols` query, nested by
     * containment (a symbol's children are the ones inside it) and in document
     * order, with the revision of the text they describe. A language without a
     * query, or a document whose syntax is not parsed, has none. Ranges are byte
     * ranges of that revision.
     * @throws HostError with DocumentNotFound. */
    symbols(id: DocumentId): Promise<DocumentSymbols>;
    /** Calls `listener` once the document's symbols may have changed: after an
     * edit once its syntax tree is current, and after a language change.
     * Notifications coalesce while a listener turn runs; read the symbols with
     * `symbols`. The subscription ends with the returned disposable or the
     * package's lifecycle.
     * @throws TypeError for a nonfunction; HostError with DocumentNotFound or
     * Cancelled. */
    onDidChangeSymbols(id: DocumentId, listener: () => void | Promise<void>): Promise<Disposable>;
    /** The objects of one kind from the `textobjects` queries of every syntax
     * layer that enclose a byte range, innermost first, once the document's
     * syntax tree is current with its text. An empty range encloses at an
     * offset inside an object, not at its end. `revision` is the text they
     * describe; `defined` is false when no layer's query has the object, which
     * tells a language without it from a text with no match.
     * @throws TypeError for an unknown object; HostError with DocumentNotFound
     * or Cancelled. */
    textObjects(id: DocumentId, range: ByteRange, object: TextObjectKind): Promise<TextObjects>;
    /** The start and end of the nearest objects of one kind, before and after
     * a byte offset, once the syntax tree is current with the text.
     * @throws TypeError for an unknown object; HostError with DocumentNotFound
     * or Cancelled. */
    textObjectNeighbors(id: DocumentId, offset: number, object: TextObjectKind): Promise<TextObjectNeighbors>;
  }>;
  export interface TerminalOptions extends DocumentDestinationOptions {
    /** Existing local directory URI the shell starts in. Omission starts it in
     * the home directory; choosing a better one is the caller's policy. */
    readonly cwd?: string;
    /** Where the terminal opens. "editor" (the default) opens it in the last
     * focused center pane. A container view's ID opens it beside the captured
     * terminal when that is in the container, else in the container's last
     * focused pane, which it shows. */
    readonly location?: "editor" | (string & {});
    /** A program to run in the terminal instead of the login shell. It is
     * looked up on the `PATH` of the login-shell environment that `processes`
     * uses, and needs the `process` entitlement. Restarting the
     * terminal runs the same command again, and a layout does not keep it. There is no
     * shell-line form: run a line with
     * `{ command: "/bin/sh", args: ["-c", line] }` on Unix (`$SHELL` is in that
     * environment), or
     * `{ command: "cmd.exe", args: ["/d", "/s", "/c", \`"${line}"\`], windowsVerbatimArguments: true }`
     * on Windows. */
    readonly command?: string;
    /** Arguments of `command`. */
    readonly args?: readonly string[];
    /** Variables merged over the login-shell environment for `command`; a
     * `null` value unsets one. */
    readonly env?: Readonly<Record<string, string | null>>;
    /** The tab's label, which wins over the title the program sets. Without
     * it a command terminal is labelled with the program's file name, and the
     * title wins. */
    readonly name?: string;
    /** With `command`: when a command terminal opened by this window with the
     * same key is still open, it is reused: Knot kills a running process,
     * shows and focuses the tab, and runs the command there. Without a match
     * a new tab opens. The key lasts as long as the terminal does. */
    readonly key?: string;
    /** With `key`: keep the old output above a divider instead of clearing
     * it. */
    readonly append?: boolean;
    /** With `command`: join `args` with single spaces verbatim on Windows
     * instead of quoting them for the C runtime, for programs such as
     * `cmd.exe` that do not parse `\"` escapes. Defaults to `false`; ignored
     * on Unix. */
    readonly windowsVerbatimArguments?: boolean;
  }
  export const terminals: Readonly<{
    /** Opens and focuses a terminal tab where `location` says. Resolves after
     * commit.
     * @throws TypeError for a non-text cwd, location, command, or name, or
     * args, env, key, append, or windowsVerbatimArguments without a command,
     * a non-boolean append or windowsVerbatimArguments, or a non-text key; HostError with EntitlementNotDeclared
     * for a command without the `process` entitlement, InvalidUri for a
     * malformed or non-file URI, ResourceNotFound, ResourceWrongKind,
     * ProviderFailure, InvalidTarget, ContextUnavailable, or Cancelled. */
    open(options?: TerminalOptions): Promise<PresentationInfo>;
  }>;
}
