declare module "knot" {
  const bufferIdentity: unique symbol;
  /**
   * Half-open absolute UTF-8 byte range [startByteOffset, endByteOffset).
   * Endpoints must be ordered, within the buffer and on Unicode scalar boundaries.
   * Offsets are not JavaScript string indices or grapheme positions.
   */
  export interface ByteRange {
    readonly startByteOffset: number;
    readonly endByteOffset: number;
  }
  /**
   * The length of `text` in UTF-8 bytes, the unit of buffer offsets, as the
   * host encodes it: an unpaired surrogate counts as U+FFFD.
   */
  export function utf8Length(text: string): number;
  /** Replacement in the precommit buffer coordinates of one edit batch. */
  export interface TextEdit { readonly range: ByteRange; readonly text: string; }
  /** Optimistic concurrency: the current buffer revision must match exactly. */
  export interface RevisionOptions {
    /** Required; never defaults to the current revision. */
    readonly ifRevision: number;
  }
  /** Immutable text and revision captured together for the requested range. */
  export interface TextSnapshot {
    /** JavaScript UTF-16 text for range. */
    readonly text: string;
    /** Absolute byte range in the original buffer. */
    readonly range: ByteRange;
    /** Buffer revision when this snapshot was captured. */
    readonly revision: number;
    /**
     * Convert a UTF-16 code-unit index in text to a relative UTF-8 byte offset.
     * Add range.startByteOffset to obtain a whole-buffer coordinate.
     * @throws TypeError for a nonnumber; RangeError for invalid numeric values,
     * out-of-bounds offsets or an index splitting a surrogate pair.
     */
    byteOffsetAtUtf16(offset: number): number;
    /**
     * Convert a byte offset relative to text to a relative UTF-16 index.
     * @throws TypeError for a nonnumber; RangeError for invalid numeric values,
     * out-of-bounds offsets or an offset splitting a UTF-8 scalar.
     */
    utf16OffsetAtByte(offset: number): number;
  }
  /** One committed edit batch, delivered to a listener in order. */
  export interface BufferChange {
    readonly buffer: Buffer;
    /** Revision used by the original batch. */
    readonly beforeRevision: number;
    readonly revision: number;
    /** Ordered replacements in beforeRevision coordinates. */
    readonly edits: readonly TextEdit[];
  }
  export interface FindOptions {
    /**
     * Compare characters exactly. The default folds case one character at a
     * time (Unicode simple case folding), so `ς`, `σ` and `Σ` agree but `ß`
     * does not match `ss` and `İ` and `ı` match only themselves.
     */
    readonly caseSensitive?: boolean;
    /**
     * Accept a match only at word boundaries, by the word classes that double
     * click and word movement use: a match edge that is not a word character
     * needs no boundary, and the text around a `range` counts.
     */
    readonly wholeWord?: boolean;
    /**
     * Read the query as a Rust `regex` pattern, matched natively in multi-line
     * mode: `^` and `$` match at line boundaries and `\n` matches across
     * lines. `caseSensitive` is the pattern's case flag, and `wholeWord`
     * checks each match's edges. Empty matches are returned; a search resumes
     * one character after one. Anchors and `\b` at a `range` edge look at the
     * text outside it.
     */
    readonly regex?: boolean;
    /**
     * Keep at most one match starting on each line, the first. After a match
     * that spans lines, the line it ends on is a candidate again, past the
     * match's end. For `replace`, one replacement per line.
     */
    readonly perLine?: boolean;
    /** Search only here; a match must lie wholly inside. Defaults to the whole buffer. */
    readonly range?: ByteRange;
    /** Most matches to return, 1000 by default and at most 100000 whatever is asked. */
    readonly limit?: number;
  }
  /** Options of `Buffer.replace`: those of `find`, with its own limit. */
  export interface ReplaceOptions extends Omit<FindOptions, "limit"> {
    /** Most replacements to make; every match up to 100000 by default. */
    readonly limit?: number;
    /**
     * The revision the matches must come from; defaults to the current one,
     * which suits a replacement made from the query alone.
     */
    readonly ifRevision?: number;
  }
  export type ReplaceResult = Readonly<{
    /** The revision after the replacement; unchanged when nothing was replaced. */
    revision: number;
    /** The matches replaced. */
    count: number;
    /** Whether a match followed the last replaced, cut off by the limit. */
    more: boolean;
  }>;
  /** A unit of text that double click selects; see `Buffer.wordAt`. */
  export type WordSegment = Readonly<{
    range: ByteRange;
    kind: "word" | "separator" | "space";
  }>;
  export type FindResult = Readonly<{
    /** The revision of the text searched. */
    revision: number;
    matches: readonly ByteRange[];
    /** Whether a match followed the last returned, cut off by the limit. */
    more: boolean;
  }>;
  /** A position in a buffer's text that follows edits. */
  export interface Mark extends Disposable {
    /**
     * The mark's byte offset now, or null once a deletion removed the text it
     * sat in (undo does not bring it back) or it was disposed.
     * @throws HostError with BufferClosed or Cancelled on teardown.
     */
    position(): Promise<number | null>;
  }
  /**
   * Opaque live text-buffer proxy. Each operation uses this buffer, never focus.
   * May be retained for asynchronous work within the extension lifecycle.
   * Closing one presentation does not invalidate a still-live shared buffer.
   * Do not persist it; it is not a persistent document identity.
   */
  export interface Buffer {
    readonly [bufferIdentity]: true;
    /**
     * Capture immutable text and revision. Omitted/null range means whole buffer.
     * @throws HostError with BufferClosed or InvalidRange, or Cancelled on teardown.
     */
    snapshot(range?: ByteRange | null): Promise<TextSnapshot>;
    /**
     * Atomically apply ordered, nonoverlapping replacements at ifRevision.
     * Repeated empty insertions at one position retain input order. A real batch
     * advances revision once; an empty/no-op batch keeps it and emits no change.
     * Resolution acknowledges the commit and returns its resulting revision.
     * @throws HostError with BufferClosed, BufferReadOnly, RevisionConflict,
     * InvalidRange or InvalidEditBatch; Cancelled before mutation or on teardown.
     */
    applyEdits(edits: readonly TextEdit[], options: RevisionOptions): Promise<Readonly<{ revision: number }>>;
    /**
     * Subscribe to committed changes; resolves once native ownership exists.
     * Use change.buffer inside asynchronous callbacks. A listener rejection
     * diagnoses only that callback; later FIFO deliveries continue.
     * Disposal stops new admission and discards queued unowned deliveries.
     * Registration racing teardown rejects instead of publishing a late listener.
     * @throws TypeError for a nonfunction; HostError with BufferClosed or Cancelled.
     */
    onDidChange(listener: (change: BufferChange) => void | Promise<void>): Promise<Disposable>;
    /**
     * Number of lines, from the line index; always at least one. Lines are
     * 0-based and split at `\n`, so a trailing newline adds an empty last line.
     * @throws HostError with BufferClosed, or Cancelled on teardown.
     */
    lineCount(): Promise<number>;
    /**
     * Range of a 0-based line without its `\n` or `\r\n` terminator.
     * @throws HostError with BufferClosed, InvalidRange for a line at or past
     * lineCount(), or Cancelled on teardown.
     */
    lineRange(line: number): Promise<ByteRange>;
    /**
     * Lines `first` through `last` (0-based, inclusive) in one read.
     * @throws HostError with BufferClosed, InvalidRange unless `first <= last` and `last` is below lineCount(), or
     * Cancelled on teardown.
     */
    lines(first: number, last: number): Promise<readonly BufferLine[]>;
    /**
     * The 0-based line holding a byte offset; the buffer length is the last line.
     * @throws HostError with BufferClosed, InvalidRange for an offset past the
     * end or splitting a UTF-8 scalar, or Cancelled on teardown.
     */
    lineAt(offset: number): Promise<number>;
    /**
     * The word, run of separators, or run of whitespace at a byte offset: the
     * unit double click selects, within the offset's line. A word ending at the
     * offset is preferred over what follows it. Null on a line without text.
     * @throws HostError with BufferClosed, InvalidRange for an offset past the
     * end or splitting a UTF-8 scalar, or Cancelled on teardown.
     */
    wordAt(offset: number): Promise<WordSegment | null>;
    /**
     * Find the occurrences of a query (literal, or a pattern with
     * `options.regex`), in order and without overlap,
     * in the whole buffer or `options.range`. Matching is native, so the text
     * never crosses the boundary. The result carries the revision it searched,
     * for the revision-checked calls that use it; `more` is true when a match
     * followed the last one returned. An empty query matches nothing.
     * @throws TypeError for a non-string query or an invalid limit; HostError
     * with BufferClosed, InvalidRange for a range past the end, reversed, or
     * splitting a UTF-8 scalar, InvalidQuery with the parser's message for an
     * invalid pattern (`details.message`), or Cancelled on teardown.
     */
    find(query: string, options?: FindOptions): Promise<FindResult>;
    /**
     * Replace the occurrences `find` would return for `query` and `options`
     * (`limit` and `range` included) with `replacement`, in one commit: one
     * undo step and one change notification. Matching and expansion are
     * native, so no text crosses the boundary. A literal query inserts the
     * replacement as typed. With `options.regex` the replacement expands `$1`,
     * `${name}` and `$$` from the match's groups (a missing group is empty;
     * write `${1}x`, since `$1x` names the group `1x`), and `\n`, `\t` and
     * `\\` to a line break, a tab and a backslash. Nothing is committed
     * when nothing matches or each replacement equals its match.
     * @throws TypeError for a non-string query or replacement or an invalid
     * limit or revision; HostError with BufferClosed, BufferReadOnly,
     * InvalidRange as for `find`, InvalidQuery with the parser's message for
     * an invalid pattern (`details.message`), RevisionConflict when
     * `ifRevision` is not the current revision, or Cancelled on teardown.
     */
    replace(query: string, replacement: string, options?: ReplaceOptions): Promise<ReplaceResult>;
    /**
     * Mark a byte offset. The mark stays with the character after it as edits
     * move that character, so text inserted before or at the mark moves it, and
     * undo and redo restore it with the text. It belongs to the caller's
     * lifecycle, ends with it, and is not persisted; names, listing, and
     * storage across restarts are the caller's.
     * @throws HostError with BufferClosed, or InvalidRange for an offset past
     * the end, splitting a UTF-8 scalar, or in an empty buffer; or Cancelled on
     * teardown.
     */
    createMark(offset: number): Promise<Mark>;
    /** Lifecycle-owned semantic data; disposing it does not dispose this buffer. */
    readonly contributions: EditorContributions;
  }

  /** Options of `buffers.create`. */
  export interface CreateBufferOptions {
    /** The initial text. Defaults to empty. A stored `persist` text replaces it. */
    readonly text?: string;
    /** A language ID, as `documents.setLanguage` takes. Defaults to plaintext. */
    readonly language?: string | null;
    /** Rejects every edit with BufferReadOnly. Defaults to false. */
    readonly readOnly?: boolean;
    /** A key, private to this package, under which the text persists across
     * restarts. Not for a read-only buffer. */
    readonly persist?: string;
  }
  /** Options of `ExtensionBuffer.setText`. */
  export interface SetTextOptions {
    /**
     * The command each line of the new text runs in an editor on the buffer,
     * on a click on the line that selects nothing or on Enter with the caret
     * on it; entry `i` is line `i`, and a null or missing entry leaves a line
     * without one. Enter runs it ahead of a package's own key contexts. The
     * command receives its `arguments` as given, or null when it has none.
     * Read-only buffers only.
     * Each `setText` replaces the actions, so leaving this out removes them.
     */
    readonly lineActions?: readonly (ContributionCommand | null)[];
  }
  /**
   * A buffer this package owns. It belongs to no document: it is never dirty,
   * has no closing prompt, and Save does not touch it. Ending it, by disposal
   * or by the package's unload, makes its operations reject with BufferClosed.
   */
  export interface ExtensionBuffer extends Buffer, AsyncDisposable {
    /**
     * Makes the text `text`, even for a read-only buffer, which only its
     * owner can change this way. It is one edit of what differs, so editors
     * on the buffer keep their caret, scroll, and folds outside it.
     * @throws TypeError for `lineActions` on a buffer that is not read-only,
     * or with more entries than `text` has lines; HostError with
     * BufferClosed, or Cancelled on teardown.
     */
    setText(text: string, options?: SetTextOptions): Promise<void>;
    /**
     * Removes the text stored under the `persist` key and cancels a pending
     * write; later edits persist again. Does nothing without a key. Disposal
     * keeps the stored text.
     * @throws HostError with BufferClosed, or Cancelled on teardown.
     */
    clearPersisted(): Promise<void>;
  }
  export const buffers: Readonly<{
    /**
     * Creates a buffer outside document identity, owned by this lifecycle.
     * With `persist`, the text is kept in this package's storage, written
     * shortly after edits and at shutdown, and a buffer created with the same
     * key later starts from it. An empty buffer stores nothing.
     * @throws TypeError for invalid options or `persist` with `readOnly`;
     * HostError with PersistKeyInUse when a live buffer of this package has the
     * key, StorageUnavailable, or Cancelled on teardown.
     */
    create(options?: CreateBufferOptions): Promise<ExtensionBuffer>;
  }>;
  /** A range of 0-based line numbers, half-open, numbered as `Buffer.lines` does. */
  export type LineRange = Readonly<{ start: number; end: number }>;
  /**
   * One changed region: the `old` lines are replaced by the `new` lines. An
   * empty `old` range is an insertion before `old.start`; an empty `new`
   * range is a deletion.
   */
  export type DiffHunk = Readonly<{
    old: LineRange;
    new: LineRange;
    /**
     * With `inline`, the words that changed inside a hunk that replaces lines
     * on both sides, as byte ranges absolute in the old text, ascending and
     * never spanning a line break. Absent for insertions, removals, hunks of
     * over 100 lines on either side, and without `inline`.
     */
    oldRanges?: readonly ByteRange[];
    /** Like `oldRanges`, in the new text. */
    newRanges?: readonly ByteRange[];
  }>;
  export type DiffResult = Readonly<{
    /** The changed regions, ascending and disjoint; empty when the sides are equal. */
    hunks: readonly DiffHunk[];
    /** The revision of the old side when it is a buffer, otherwise absent. */
    oldRevision?: number;
    /** The revision of the new side when it is a buffer, otherwise absent. */
    newRevision?: number;
  }>;
  export interface DiffOptions {
    /**
     * Treat lines as equal when they match after removing all whitespace (as
     * `git diff -w`), which also ignores `\r\n` against `\n`; lines that
     * differ only in whitespace then fall inside no hunk. Lines compare
     * exactly, terminators included, by default.
     */
    readonly ignoreWhitespace?: boolean;
    /**
     * Also report the words that changed inside each replacement hunk, as
     * `oldRanges` and `newRanges`. Words are runs of letters, digits, and `_`,
     * runs of whitespace, or single other characters; with `ignoreWhitespace`
     * whitespace is never reported. Text one side merely lacks has no range.
     */
    readonly inline?: boolean;
  }
  /**
   * Compare two texts by line and return the hunks that turn `old` into
   * `updated`. Each side is a string or a live `Buffer`; a buffer is read
   * natively, so its text never crosses the boundary. The comparison runs off
   * the foreground and has no size limit. Changes inside a line are
   * reported only with `inline`.
   * @throws TypeError for a side that is neither a string nor a buffer or a
   * non-boolean `ignoreWhitespace` or `inline`; HostError with BufferClosed or Cancelled
   * on teardown.
   */
  export function diff(
    old: string | Buffer,
    updated: string | Buffer,
    options?: DiffOptions,
  ): Promise<DiffResult>;
}
