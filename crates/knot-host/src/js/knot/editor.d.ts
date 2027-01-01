declare module "knot" {
  /**
   * What a decoration draws: `background` behind the range's text on each
   * row, `line` as a band across every line the range touches (a range ending
   * at column 0 of a later line leaves that line out, and an empty range
   * paints its own line), a straight `underline` or `wavy` underline, or the
   * range's characters in the color, `text`.
   */
  export type DecorationStyle = "background" | "line" | "underline" | "wavy" | "text";
  /** The weight and slant of text; what it leaves out keeps the surface's own. */
  export interface FontFace {
    /** From 100 to 900; 700 is bold and 300 light. */
    readonly fontWeight?: number;
    readonly fontStyle?: "normal" | "italic";
  }
  /** How a piece of text draws over its surface's own style. */
  export interface TextStyle extends FontFace {
    /** The characters' color, such as `text.accent`. */
    readonly color?: ColorKey | null;
    /** A line under the characters, in their color. */
    readonly underline?: boolean;
    /** A line through the characters, in their color. */
    readonly strikethrough?: boolean;
  }
  /** One part of a text given as pieces, in its own style. */
  export interface TextPiece extends TextStyle {
    readonly text: string;
  }
  /** How a contribution paints its range, in the color of a theme key. An
   * `underline`, `wavy`, or `text` decoration also draws the range's
   * characters in its font face; overlapping decorations apply in their
   * paint order. */
  export interface Decoration extends FontFace {
    readonly color: ColorKey;
    readonly style: DecorationStyle;
  }
  /**
   * What a gutter mark draws: a `dot` on the range's first line in the marker
   * lane; a `bar` along every line of the range, wrapped rows included, in the
   * bar lane (a range ending at column 0 of a later line leaves that line
   * out); or a `deletion` wedge on the boundary above the range's start line,
   * in the bar lane, below the last line at the end of a text. A zero-width
   * range is the usual form of a deletion.
   */
  export type GutterStyle = "dot" | "bar" | "deletion";
  /** How a contribution marks the gutter, in the color of a theme key. */
  export interface GutterMark {
    readonly color: ColorKey;
    readonly style: GutterStyle;
    /**
     * Plain text, newlines allowed, that a tooltip shows while the pointer is
     * over the mark. Where marks share a line, the one painted shows its own.
     * It must be nonempty when given.
     */
    readonly hover?: string | null;
  }
  /**
   * The command a click on a contribution runs: a name, or a name with an
   * `arguments` object. The host adds `range`, the contribution's current
   * range, to the arguments.
   */
  export type ContributionCommand =
    | string
    | { readonly name: string; readonly arguments?: { readonly [key: string]: JsonValue } };
  /**
   * Anchored semantic range. Optional decoration, gutter and command may be null.
   * Edits stabilize its anchors.
   */
  export interface EditorContribution {
    readonly range: ByteRange;
    /**
     * Paints the range. Where decorations overlap, `error`, `warning`, and
     * `info` paint above other keys, the most severe on top; backgrounds paint
     * beneath the selection.
     */
    readonly decoration?: Decoration | null;
    /**
     * Marks the gutter. Each of the two lanes shows one mark per line, chosen
     * like decorations by severity and then by the latest; a `bar` claims
     * every line it spans and a `deletion` its start line.
     */
    readonly gutter?: GutterMark | null;
    /** Runs when a gutter mark or the range's text is clicked. */
    readonly command?: ContributionCommand | null;
    /**
     * How the range differs from the version-control baseline. Saving with
     * `files.trimTrailingWhitespace` set to `modified` trims the lines of
     * `added` and `modified` ranges.
     */
    readonly change?: "added" | "modified" | "removed" | null;
    /** Text drawn beside the range that is not in the buffer. */
    readonly virtualText?: VirtualText | null;
  }
  /**
   * Where virtual text draws. `before` and `after` draw it among the
   * characters, at the range's start or end, pushing the text aside, as
   * inlay hints do; the caret steps over it, and text typed at its place
   * goes before it. `endOfLine` draws it after the content of the range's last
   * line, and `rightAligned` at the text area's right edge on that line's
   * last row, or after the content when the content reaches that far. Texts
   * sharing a place draw in the order given, those of view decorations after
   * the buffer's.
   */
  export type VirtualTextPlacement = "before" | "after" | "endOfLine" | "rightAligned";
  /**
   * Text a contribution draws that is not in the buffer, such as an inlay
   * hint, a diagnostic message, or blame. It is not selectable. Inline text
   * wraps with the line; the other placements never wrap and are clipped at
   * the editor's edge.
   */
  export interface VirtualText {
    /** Nonempty and on one line. A piece without a color, and plain text,
     * paint in `editor.virtualText`. */
    readonly text: string | readonly TextPiece[];
    readonly placement: VirtualTextPlacement;
    /** Plain text a tooltip shows while the pointer is over the text. It must
     * be nonempty when given. */
    readonly hover?: string | null;
  }
  /** A decoration, gutter mark, or virtual text one view paints; see
   * `Editor.setDecorations`. Needs at least one of them. */
  export interface ViewDecoration {
    readonly range: ByteRange;
    /** Paints the range, ordered among overlaps as contributions are. */
    readonly decoration?: Decoration | null;
    /** Marks the gutter as a contribution's does, in this view only. */
    readonly gutter?: GutterMark | null;
    /** Draws text as a contribution's does, in this view only. */
    readonly virtualText?: VirtualText | null;
  }
  /** A run of lines the annotation lane labels; see `Editor.setAnnotations`. */
  export interface EditorAnnotation {
    /** The 0-based lines of the run, `end` exclusive and after `start`. Lines
     * past the editor's last are left out. */
    readonly lines: LineRange;
    /** Painted on the run's first line, held at the top of the view while the run scrolls, clipped past the lane's width. On one
     * line; it may be empty. */
    readonly text: string;
    /** The theme key of the text; the lane's own color without one. */
    readonly color?: string | null;
    /** A theme key that fills the run's rows in the lane. */
    readonly background?: string | null;
    /** Plain text a tooltip shows while the pointer is over the run. It must
     * be nonempty when given. */
    readonly hover?: string | null;
    /** Runs when the run is clicked, with only the arguments given. */
    readonly command?: ContributionCommand | null;
  }
  /**
   * Lines of a source buffer that an editor shows above one of its own lines;
   * see `Editor.setBlocks`.
   */
  export interface EditorBlockRows {
    /** The 0-based line of the editor the rows sit above. A line past the
     * last shows them above the last line. */
    readonly line: number;
    /** The buffer whose text and syntax highlighting the rows show. */
    readonly source: Buffer;
    /** The 0-based lines of `source` to show, `end` exclusive. Lines past the
     * source's last are left out, and an empty range shows nothing. */
    readonly lines: { readonly start: number; readonly end: number };
    /** Bands the rows in the color of a theme key, as a `line` decoration
     * does; without one they have no band. */
    readonly color?: ColorKey | null;
    /** Stronger backgrounds over parts of the shown text, painted over the
     * band and behind the text. Each range is in bytes of `source`, may span
     * lines, and one outside the shown lines paints nothing.
     * @throws RangeError for a range that ends before it starts. */
    readonly highlights?: readonly {
      readonly range: { readonly startByteOffset: number; readonly endByteOffset: number };
      readonly color: ColorKey;
    }[];
  }
  /** One replaceable set per buffer and extension lifecycle. */
  export interface EditorContributions extends Disposable {
    /**
     * Atomically replace this lifecycle's entire set at the required revision.
     * Empty items clear it. Overlap is allowed; nonempty items on an empty buffer
     * are invalid; empty ranges on a nonempty buffer follow anchored-range rules.
     * Accepted replacements precede subsequent disposal in order; new calls after
     * disposal starts reject with OwnershipDisposed.
     * Resolution acknowledges native replacement, not paint.
     * @throws HostError with BufferClosed, RevisionConflict or InvalidRange;
     * OwnershipDisposed after this object's disposal starts; Cancelled on teardown.
     */
    replace(items: readonly EditorContribution[], options: RevisionOptions): Promise<void>;
  }
  /**
   * The 0-based first row wholly inside an editor's viewport, how many rows
   * are, and `top`, the fractional row at the viewport's top edge (12.25 when
   * a quarter of row 12 is scrolled out). `line` is the top edge as a
   * fractional buffer line: the line, plus how far down its rows the edge is.
   * A row is one screen line of a possibly wrapped line, so without soft wrap
   * rows and buffer lines coincide.
   */
  export type Viewport = Readonly<{ first: number; rows: number; top: number; line: number }>;
  /** Where a document row starts: its 0-based buffer line and UTF-8 byte column. */
  export type RowStart = Readonly<{ line: number; column: number }>;
  /**
   * A fold over buffer lines: the 0-based `start` line through the `end` line.
   * A collapsed fold keeps `start` visible and hides the lines after it
   * through `end`; a hidden one hides them all, `start` included.
   */
  export type FoldRange = Readonly<{ start: number; end: number }>;
  /** A fold as `folds` and `onDidChangeFolds` report it. */
  export type Fold = Readonly<{ start: number; end: number; hidden: boolean }>;
  /** A selection's ends as UTF-8 byte offsets; equal for a bare caret. */
  export type EditorSelection = Readonly<{ anchor: number; caret: number }>;
  /** One line of a buffer: its 0-based number, the UTF-8 byte offset where it starts, and its text without the
   * `\n` or `\r\n` terminator. */
  export type BufferLine = Readonly<{ line: number; startByteOffset: number; text: string }>;
  /** A selection read with `lines`: the caret's 0-based line and the lines from that many above it to that many
   * below it, clamped to the buffer, in order. */
  export type EditorSelectionWithLines = EditorSelection & Readonly<{ line: number; lines: readonly BufferLine[] }>;
  /** How an editor draws its caret. */
  export type CursorStyle = "bar" | "block" | "underline";
  export interface SetSelectionOptions {
    /**
     * How the view scrolls to show the caret. "nearest" (the default) scrolls
     * the minimum, as ordinary caret movement does; "center" centers the
     * caret's row when it is outside the viewport and otherwise keeps scroll;
     * "always-center" centers it even when it is on screen (Vim's `zz`);
     * "top" and "bottom" always put the caret's line at that edge of the
     * viewport, as far as the text allows (Vim's `zt` and `zb`).
     */
    readonly reveal?: "nearest" | "center" | "always-center" | "top" | "bottom";
    /** Record the caret before the move in the window's jump history, so Back
     * returns to it, however short the move. Moves of more than 10 lines
     * record without it. */
    readonly jump?: boolean;
    /** Move only if the buffer is still at this revision, for offsets read
     * from it earlier, such as a match `buffer.find` returned. */
    readonly ifRevision?: number;
  }
  /** A single-line text field of an editor bar. */
  export interface EditorBarField {
    /** Names the field within its bar; unique and non-empty. */
    readonly id: string;
    /** Shown while the field is empty. */
    readonly placeholder?: string;
    /**
     * Earlier entries, newest first. While the field has focus, Up replaces
     * its text with the next older entry that starts with the text typed
     * before recalling began, and Down steps back to newer ones, then to the
     * typed text. The entries are those of the call that opened the bar;
     * the extension owns, caps and persists them.
     */
    readonly history?: readonly string[];
    /** The text a new field starts with, line breaks dropped; a field an
     * update keeps keeps its own text. Defaults to empty. */
    readonly text?: string;
  }
  /** A command a click on a bar's toggle or button runs, with the bar's
   * editor and buffer captured as the editor's own commands have them. */
  export interface EditorBarCommand {
    readonly name: string;
    readonly arguments?: JsonValue;
  }
  /** An icon button of an editor bar that runs a command. */
  export interface EditorBarButton {
    /** Names the button within its bar; unique among the bar's toggles and
     * buttons, and non-empty. */
    readonly id: string;
    readonly icon: IconRef;
    /** Shown while the pointer rests on the button. */
    readonly tooltip?: string;
    readonly command: EditorBarCommand;
  }
  /** An icon button of an editor bar that shows whether an option is on. A
   * click only runs `command`; the extension shows the new state by opening
   * the bar again with `active` changed. */
  export interface EditorBarToggle extends EditorBarButton {
    /** Defaults to false. */
    readonly active?: boolean;
  }
  /** What an editor bar shows: its fields, then its toggles, a line of text,
   * and its buttons. */
  export interface EditorBar {
    readonly fields?: readonly EditorBarField[];
    readonly toggles?: readonly EditorBarToggle[];
    readonly buttons?: readonly EditorBarButton[];
    readonly message?: string | null;
  }
  /** What an editor popover shows and where it floats. */
  export interface EditorPopover {
    /** The lines of the editor's buffer the popover is anchored to, `start`
     * through `end` exclusive. The anchor follows edits; deleting all of it
     * closes the popover. The popover floats below the last line, or above
     * the first when it does not fit below and does fit above, or on the
     * side with more room. It follows the anchor as the editor scrolls and
     * hides while the anchor is out of view or folded away. */
    readonly anchor: { readonly start: number; readonly end: number };
    /** How wide the popover is: logical pixels, which zoom scales, or
     * `"editor"` for the editor's text-area width (the default). It never
     * exceeds the text area. The height is the content's, up to the room
     * beside the anchor: an editor member is as tall as its lines up
     * to `maxLines`, a tree as its rows up to `maxRows`, a row as its tallest
     * member, a column the sum of its members, plus the toolbar. A member's
     * `size.pixels` in the popover are logical pixels as well. */
    readonly width?: "editor" | { readonly pixels: number };
    /** The view ID whose settings scope the popover's editors resolve in;
     * see `CompositeEditor`. */
    readonly view?: string;
    /** Whether the popover's focused member (the first, or the one marked
     * `focused`) takes focus when the popover opens, instead of the editor
     * keeping it. Default false. While the popover is open the editor holds
     * the key context `popover:<id>`. */
    readonly focus?: boolean;
    /** Icon buttons above the layout; each runs its command with the
     * anchoring editor's tab as its target and the editor as its editor,
     * wherever focus is. */
    readonly toolbar?: readonly CompositeToolbarItem[];
    /** Its content, as a composite view's: the members of a row or column,
     * with `key`s that keep their views when the popover is updated. Each
     * view is an ordinary view of the view tree, and an editor on a document
     * counts the popover's tab as one of the document's views. Unlike a
     * composite's, it may hold no view, leaving the toolbar alone. */
    readonly layout: CompositeGroup;
  }
  /** Why Knot closed a popover: `"escape"` was pressed, `"click"` landed outside
   * every popover, `"edit"` changed the anchoring editor's buffer (any edit
   * but one typed into a view inside a popover closes all of the editor's
   * popovers), or `"deleted"` removed its anchor. */
  export type EditorPopoverCloseReason = "escape" | "click" | "edit" | "deleted";
  /** Knot closed the caller's popover `popover`. */
  export type EditorPopoverClose = Readonly<{ popover: string; reason: EditorPopoverCloseReason }>;
  /** What an editor zone shows and where it sits. */
  export interface EditorZone {
    /** The line of the editor's buffer the zone sits above, between that
     * line and the one before it; the line count, or any larger number, puts
     * it below the last line. The zone follows edits as block rows do: a zone
     * whose line is deleted moves to the start of the edit. */
    readonly line: number;
    /** The view ID whose settings scope the zone's editors resolve in; see
     * `CompositeEditor`. */
    readonly view?: string;
    /** Whether the zone's focused member (the first, or the one marked
     * `focused`) takes focus when the zone opens, instead of the editor
     * keeping it. Default false. */
    readonly focus?: boolean;
    /** The theme color key of a strip the gutter draws beside the zone's
     * rows, in the bar lane, to tie the zone to the lines it explains. */
    readonly gutter?: string;
    /** Icon buttons above the layout; each runs its command with the
     * editor's tab as its target and the editor as its editor, wherever focus
     * is. */
    readonly toolbar?: readonly CompositeToolbarItem[];
    /** Its content, as a popover's: the members of a row or column, with
     * `key`s that keep their views when the zone is updated. It may hold no
     * view, leaving the toolbar alone. */
    readonly layout: CompositeGroup;
  }
  /** The user dismissed the caller's zone `zone` with Escape. */
  export type EditorZoneClose = Readonly<{ zone: string }>;
  /** The user edited a field of the bar `bar`; `fields` holds every field's
   * text by ID. */
  export type EditorBarEdit = Readonly<{ bar: string; fields: Readonly<Record<string, string>> }>;
  /**
   * The document editor a command captured. It is usable within that
   * command's invocation tree, as CommandTarget is; every call rejects with
   * InvalidTarget once the editor's tab closes or moves, or the command ends.
   */
  export interface Editor {
    /**
     * The selection; with `lines`, also the caret's line and the lines around it, so a motion needs no further
     * read for them.
     * @throws HostError with InvalidTarget or Cancelled.
     */
    selection(): Promise<EditorSelection>;
    selection(options: { lines: number }): Promise<EditorSelectionWithLines>;
    /**
     * The text pasting `text` over `range` (UTF-8 offsets, default the selection) would insert: what the
     * paste provider of the language at the range's start answers, or `text` itself without
     * one or when it throws. The editor is not changed; the caller applies the text.
     * @throws HostError with InvalidTarget, InvalidRange, or Cancelled.
     */
    preparePaste(text: string, range?: [start: number, end: number]): Promise<string>;
    /**
     * Move the selection. Not an edit: it ends the current typing undo group,
     * as other caret moves do, and changes no revision.
     * @throws HostError with InvalidTarget, InvalidRange for an offset past the
     * end or splitting a UTF-8 scalar, RevisionConflict when `ifRevision` is not
     * the current revision, or Cancelled; TypeError for an invalid reveal.
     */
    setSelection(selection: EditorSelection, options?: SetSelectionOptions): Promise<void>;
    /**
     * The rows wholly visible in the viewport, from the view's last layout,
     * so it may lag a scroll or resize by one frame. Always at least one row;
     * an editor that has not been laid out yet reports the first row.
     * @throws HostError with InvalidTarget or Cancelled.
     */
    viewport(): Promise<Viewport>;
    /**
     * The 0-based buffer line the document row `row` belongs to and the UTF-8
     * byte `column` where the row starts in it; a row past the last is the
     * last. Rows count as `viewport` and `scrollBy` do.
     * @throws HostError with InvalidTarget or Cancelled; TypeError for a
     * negative or non-integer row.
     */
    rowAt(row: number): Promise<RowStart>;
    /**
     * The document row that UTF-8 byte `column` of buffer line `line` shows on.
     * A column at a break shows on the row that starts there, as the view draws
     * the caret. Lines are 0-based.
     * @throws HostError with InvalidRange for a line past the last or a column
     * past the line's end or inside a character, or Cancelled.
     */
    rowOf(line: number, column: number): Promise<number>;
    /**
     * The display cells from the start of buffer line `line` to the UTF-8 byte
     * `column` in it, with tabs expanded from the line's start, measured as soft
     * wrap measures rows: a wide character takes two cells. Uses this editor's tab
     * size. Lines are 0-based.
     * @throws HostError with InvalidRange for a line past the last or a column
     * past the line's end or inside a character, or Cancelled.
     */
    cellsBefore(line: number, column: number): Promise<number>;
    /**
     * The UTF-8 byte column of the character covering display cell `cells` in
     * buffer line `line`, under the same measure as `cellsBefore`. A cell inside a
     * tab lands on the tab, and a cell past the line's end lands on its last
     * character, or on 0 for an empty line.
     * @throws HostError with InvalidRange for a line past the last, or Cancelled.
     */
    columnAtCells(line: number, cells: number): Promise<number>;
    /**
     * Collapse the lines of `range` into its first line, which shows a
     * placeholder. Rows, `viewport`, `rowAt`, `rowOf`, and `scrollBy` then
     * count only the lines no fold hides. A caret or selection end in the
     * hidden lines moves to the end of the first line and the selection is
     * cleared. Anything that puts the caret in hidden lines, such as
     * `setSelection`, expands the folds hiding it. A fold is per view, not an
     * edit, and follows the text as edits move it. Folding a range already
     * collapsed changes nothing; folds may nest.
     * @throws HostError with InvalidRange for a range that ends past the last
     * line, or Cancelled/InvalidTarget as other editor calls; TypeError for a
     * range that is not a safe-integer `start` below `end`.
     *
     * With `hidden: true` the fold hides every line of `range`, `start`
     * included, and the view shows one row, `⋯ N hidden lines`, in their
     * place, with buttons that reveal lines above it, below it, or all
     * (`editor.foldRevealLines` lines at a time). A hidden fold may span one
     * line, so `start` may equal `end`. A caret in its lines moves to the line
     * before it, or after it at the start of the text.
     */
    fold(range: FoldRange, options?: { hidden?: boolean }): Promise<void>;
    /**
     * Expand the collapsed fold over exactly the lines of `range`, if there is
     * one. Folds nested inside it stay collapsed.
     * @throws HostError with InvalidTarget or Cancelled; TypeError as `fold`.
     */
    unfold(range: FoldRange): Promise<void>;
    /**
     * The folds, collapsed and hidden, ordered by first line and then
     * outermost first.
     * @throws HostError with InvalidTarget or Cancelled.
     */
    folds(): Promise<readonly Fold[]>;
    /**
     * The regions of the text that can fold, ordered by first line and then
     * outermost first, from the language's `folds` query or, without one,
     * from indentation. The Fold, Unfold, and Fold All commands choose among
     * them; `fold` accepts any range.
     * @throws HostError with InvalidTarget or Cancelled.
     */
    foldRegions(): Promise<readonly FoldRange[]>;
    /**
     * Scroll by rows, negative upward, without moving or revealing the
     * caret; the scroll stays within the text. Not an edit and not a caret
     * move, so it does not end an undo group.
     * @throws HostError with InvalidTarget or Cancelled; TypeError for a
     * non-integer.
     */
    scrollBy(rows: number): Promise<void>;
    /**
     * Put the document row `row` at the top of the viewport, as far as the
     * text allows, without moving or revealing the caret. Rows count as
     * `viewport` does, and a fractional row scrolls as `viewport().top`
     * reports.
     * @throws HostError with InvalidTarget or Cancelled; TypeError for a row
     * that is not a non-negative finite number.
     */
    scrollTo(row: number): Promise<void>;
    /**
     * Put the fractional buffer line `line`, as `viewport().line` reports it,
     * at the top of the viewport, as far as the text allows, without moving
     * or revealing the caret.
     * @throws HostError with InvalidTarget or Cancelled; TypeError for a line
     * that is not a non-negative finite number.
     */
    scrollToLine(line: number): Promise<void>;
    /**
     * Set or clear a named key context on this editor, which bindings with a
     * matching `context` option require. The context belongs to the caller's
     * lifecycle: other lifecycles' contexts of the same name are independent,
     * and teardown clears it. It is presentation state, never recorded, and
     * lasts until cleared or the view closes.
     * @throws HostError with InvalidTarget or Cancelled; TypeError for an
     * empty name or a non-boolean `active`.
     */
    setKeyContext(name: string, active: boolean): Promise<void>;
    /**
     * Atomically replace the caller's decorations on this editor at the
     * required revision; empty items clear them. Only this view paints them,
     * so other views of the buffer stay clean, and they paint above the
     * buffer's contributions of equal precedence. Ranges follow the rules of
     * `EditorContributions.replace` and edits move them the same way. The set
     * belongs to the caller's lifecycle, as key contexts do: teardown clears
     * it. It is presentation state, never recorded, and lasts until replaced
     * or the view closes.
     * @throws HostError with RevisionConflict, InvalidRange, InvalidTarget, or
     * Cancelled; TypeError for a malformed item.
     */
    setDecorations(items: readonly ViewDecoration[], options: RevisionOptions): Promise<void>;
    /**
     * Atomically replace the caller's block rows on this editor; an empty list
     * clears them. Each block shows lines of a source buffer, in that buffer's
     * syntax highlighting, as read-only rows above a line of this editor. The
     * rows belong to no line of the text: the caret skips them, a click on one
     * lands at the start of the line below, and they take no line number. Rows
     * of several blocks on one line stack in the order given. They follow
     * their line through edits, repaint when the source's text or syntax
     * changes, and wrap with the editor. If the source ends, its rows keep the
     * text they last showed. The set belongs to the caller's lifecycle, as
     * decorations do: teardown clears it. It is presentation state, never
     * recorded, and lasts until replaced or the view closes.
     * @throws HostError with BufferClosed, InvalidTarget, or Cancelled;
     * TypeError for a malformed block or a source that is not a buffer;
     * RangeError for lines that end before they start.
     */
    setBlocks(blocks: readonly EditorBlockRows[]): Promise<void>;
    /**
     * Atomically replace the caller's annotations on this editor; an empty
     * list clears them. They fill the annotation lane, a gutter column left of
     * the line numbers that shows while the editor has any, such as blame:
     * each run's text on its first line (held at the top of the view while the run scrolls), its background over all its rows,
     * and its hover and command over all its lines. Runs follow their lines
     * through edits: lines typed inside a run join it, and a run whose lines
     * are all deleted goes away. With several lifecycles' sets, the latest
     * shows. The set belongs to the caller's lifecycle, as decorations do:
     * teardown clears it. It is presentation state, never recorded, and lasts
     * until replaced or the view closes.
     * @throws HostError with InvalidTarget or Cancelled; TypeError for a
     * malformed annotation; RangeError for empty or overlapping lines.
     */
    setAnnotations(items: readonly EditorAnnotation[]): Promise<void>;
    /**
     * Draw this editor's caret as a thin "bar" (the default), a "block" over
     * the character under it, or an "underline" beneath it; `null` clears the
     * caller's choice. Like key contexts the choice belongs to the caller's
     * lifecycle: other lifecycles' choices are independent, the latest set wins,
     * clearing reveals the previous one, and teardown clears it. It is
     * presentation state, never recorded, and lasts until cleared or the view
     * closes.
     * @throws HostError with InvalidTarget or Cancelled; TypeError for an
     * unknown style.
     */
    setCursorStyle(style: CursorStyle | null): Promise<void>;
    /**
     * Open a bar above this editor's text, or update the caller's bar `id` in
     * place. Bars stack in the order they were opened. An update keeps the
     * text of fields whose IDs it keeps; new fields start empty. The bar
     * belongs to the caller's lifecycle, as key contexts do: other lifecycles'
     * bars of the same ID are independent, and teardown closes it. It is
     * presentation state, never recorded, and lasts until closed or the view
     * closes. The editor stays editable while bars are open.
     * @throws HostError with InvalidTarget or Cancelled; TypeError for an
     * empty ID or a malformed bar; RangeError for empty or repeated field IDs, or empty or repeated toggle and button IDs.
     */
    openBar(id: string, bar: EditorBar): Promise<void>;
    /** Close the caller's bar `id`; closing a bar that is not open does
     * nothing. A field of it with focus returns focus to the text.
     * @throws HostError with InvalidTarget or Cancelled. */
    closeBar(id: string): Promise<void>;
    /**
     * Open a popover floating over this editor's text, anchored to a range of
     * its lines, or update the caller's popover `id` in place. Popovers
     * paint in the order they were opened, newest on top. The popover belongs
     * to the caller's lifecycle, as bars do: other lifecycles' popovers of
     * the same ID are independent, and teardown closes it. It is presentation
     * state, never recorded, and lasts until closed, its anchor is deleted,
     * or the view closes. Escape closes the focused popover, else the newest;
     * a click outside every popover closes all; any edit of the buffer except
     * one typed into a view inside a popover closes all of the editor's. Use
     * `onDidClosePopover` on a handle to learn of these.
     * @throws HostError with InvalidTarget, BufferClosed, or Cancelled;
     * TypeError for an empty ID, a malformed popover, or an anchor without
     * lines.
     */
    openPopover(id: string, popover: EditorPopover): Promise<void>;
    /** Close the caller's popover `id`; closing one that is not open does
     * nothing.
     * @throws HostError with InvalidTarget or Cancelled. */
    closePopover(id: string): Promise<void>;
    /**
     * Open a zone in this editor: a toolbar over a layout of views, shown in
     * whole rows reserved between its lines, above a line or below the last
     * one, or update the caller's zone `id` in place. Rows count in line
     * heights: the zone is as tall as its content, rounded up to whole rows
     * and at most the editor's viewport, so members past that scroll
     * themselves; the member heights follow a popover's (`maxLines`,
     * `maxRows`). It spans the text area's width and stays put when the text
     * scrolls sideways. A wheel over it scrolls the member under the pointer
     * when that can scroll, else the editor. The zone has no caret, and the
     * editor's caret steps over its rows. It belongs to the caller's
     * lifecycle, as popovers do, and teardown closes it. It is presentation
     * state, never recorded, and lasts until closed or the view closes; an
     * edit or a click elsewhere does not close it. While it is open, the
     * editor and the views inside the zone hold the key context `zone:<id>`.
     * Escape in a zone's view goes to the keymap first, so a modal package's
     * binding wins; if none takes it, Escape closes the focused zone. Use
     * `onDidCloseZone` on a handle to learn of that.
     * @throws HostError with InvalidTarget, BufferClosed, or Cancelled;
     * TypeError for an empty ID or a malformed zone.
     */
    openZone(id: string, zone: EditorZone): Promise<void>;
    /** Close the caller's zone `id`; closing one that is not open does
     * nothing.
     * @throws HostError with InvalidTarget or Cancelled. */
    closeZone(id: string): Promise<void>;
    /**
     * Make the editor's tab its pane's active tab and focus it; for an editor
     * in a composite, also make it the composite's focused member.
     * @throws HostError with InvalidTarget or Cancelled.
     */
    focus(): Promise<void>;
    /**
     * Give a field of the caller's bar `id` the editor's focus in place of its
     * text, first replacing the field's text with `text`, all selected, when
     * given; line breaks are dropped. Clicking the text or a field moves focus
     * too. Replacing the text this way is not an edit `onDidEditBar` reports.
     * @throws HostError with BarNotFound when the caller has no such bar or
     * field, InvalidTarget, or Cancelled.
     */
    focusBarField(id: string, field: string, options?: { readonly text?: string }): Promise<void>;
    /** The text of each field of the caller's bar `id`, by field ID.
     * @throws HostError with BarNotFound, InvalidTarget, or Cancelled. */
    barFields(id: string): Promise<Readonly<Record<string, string>>>;
    /**
     * Make everything committed to this editor's buffer until the returned
     * group is disposed one undo step: this caller's edit batches, native
     * typing, paste and deletion, and other views' edits. Caret moves and
     * other native history breaks do not end it. Undoing the step restores
     * this view's selection from when the group began, and redoing it the
     * selection from when the group ended; a group with no commit leaves no
     * step. Undo and redo end an open group first.
     * The group belongs to the caller's lifecycle and also ends when its
     * lifecycle ends, when the editor handle is released, or when the handle's
     * tab closes.
     * @throws HostError with InvalidTarget, Cancelled, or OperationInProgress
     * when the buffer already has an open group.
     */
    beginUndoGroup(): Promise<Disposable>;
    /**
     * Start recording the input this editor receives from the keyboard: each
     * command a key or text binding runs (native commands that act on the window
     * rather than the editor, such as opening the palette, are left out), text typed or committed by an input
     * method, and each accepted completion, in order. Palette, menu,
     * scripted, and nested command invocations, mouse input, and composition
     * preedit are not recorded. Recordings are independent, so several can
     * be active at once. A recording ends when it is stopped or disposed,
     * when the editor handle is released, when the handle's tab closes, and
     * when the caller's lifecycle ends; stopping one that ended resolves with
     * no entries.
     * @throws HostError with InvalidTarget or Cancelled.
     */
    record(): Promise<Recording>;
    /** Selection and scroll, restorable exactly while the text is unchanged.
     * @throws HostError with InvalidTarget or Cancelled. */
    viewState(): Promise<EditorViewState>;
    /** Apply a view state; offsets clamp to the current text.
     * @throws HostError with InvalidTarget or Cancelled. */
    restoreViewState(state: EditorViewState): Promise<void>;
  }
  /** One recorded step of an editor's input, replayable with
   * `commands.invoke(command, arguments)` on the same editor. Typed text is
   * `editor.type` with `{ text }`, plus `replace`, the number of characters
   * before the caret an accepted completion replaced. */
  export interface RecordedCommand {
    readonly command: string;
    readonly arguments?: unknown;
  }
  /** An input recording of one editor; see `EditorHandle.record`. */
  export interface Recording extends Disposable {
    /** End the recording and resolve with its entries in order. Calling it
     * again, or after the recording ended, resolves with no entries. */
    stop(): Promise<readonly RecordedCommand[]>;
  }
  /** Explicit buffers. */
  export const editor: Readonly<{
    /**
     * Resolve the originating command's text buffer; a valid nontext capture
     * returns null. Omission uses the current frame; an explicit target must be
     * its host-issued capture or authorized inherited capture. Never reads focus.
     * @throws HostError with ContextUnavailable outside a command, InvalidTarget
     * for forged/stale/closed/replaced captures, or Cancelled after cancellation.
     */
    activeBuffer(target?: CommandTarget): Promise<Buffer | null>;
  }>;
  /** Restorable editor state as UTF-8 byte offsets; top is the start of the
   * first visible line. Offsets clamp to shorter text on restore. */
  export type EditorViewState = Readonly<{
    anchor: number;
    caret: number;
    top: number;
    /** Horizontal scroll in logical pixels. */
    scrollX: number;
    /** Collapsed folds as byte ranges, in a window layout's tab records. The
     * editor handle's `viewState` omits them and `restoreViewState` leaves
     * folds as they are; use `folds` and `fold` there. */
    folds?: readonly Readonly<{ start: number; end: number }>[];
  }>;
  /**
   * An editor that outlives the command that found it, bound to one exact
   * editor view. Every call resolves that view and rejects InvalidTarget once
   * the view leaves its tab's tree or its window closes; it never follows
   * focus or retargets a replacement. Disposing it, its lifecycle ending, or
   * its view going away releases its listeners, though a key context it set
   * stays until cleared or the lifecycle ends.
   */
  export interface EditorHandle extends Editor, Disposable {
    /** Runs once when the view goes away, so a mode can drop its
     * per-editor state. Not run for disposal or lifecycle teardown. Registered
     * after the view already went away, it runs asynchronously once. */
    onDidClose(listener: () => void | Promise<void>): Disposable;
    /**
     * Runs after the selection changes for any reason, including caret motion
     * caused by edits. The listener receives the selection as of when its turn
     * starts, so it needs no `selection()` read. Notifications coalesce: changes while one is queued join it, and a
     * listener still running when more arrive gets one further notification,
     * never a queue. Native painting and input never wait on a listener.
     * Resolves once the editor is being followed; changes before then are not
     * reported. @throws HostError with InvalidTarget or Cancelled.
     */
    onDidChangeSelection(listener: (selection: EditorSelection) => void | Promise<void>): Promise<Disposable>;
    /**
     * As above, and `lines` asks for the lines around the caret as `Editor.selection` does. A handle reads the
     * widest window any of its listeners asked for, so a listener may receive more lines than it asked for.
     */
    onDidChangeSelection(
      listener: (selection: EditorSelectionWithLines) => void | Promise<void>,
      options: { lines: number },
    ): Promise<Disposable>;
    /**
     * Runs after this editor's folds change, by this package, the user, an
     * edit, or a reveal, with the folds as `folds` reports them when the
     * listener turn starts. Notifications coalesce as `onDidChangeSelection`'s
     * do. Resolves once the editor is being followed; changes before then are
     * not reported.
     * @throws HostError with InvalidTarget or Cancelled.
     */
    onDidChangeFolds(listener: (folds: readonly Fold[]) => void | Promise<void>): Promise<Disposable>;
    /**
     * Runs after a layout of the view changes the viewport, its `top`
     * included, by a scroll, a resize, a fold, or an edit, with the viewport
     * as `viewport` reports it when the listener turn starts. Notifications
     * coalesce as `onDidChangeSelection`'s do. Resolves once the editor is
     * being followed; changes before then are not reported.
     * @throws HostError with InvalidTarget or Cancelled.
     */
    onDidChangeViewport(listener: (viewport: Viewport) => void | Promise<void>): Promise<Disposable>;
    /**
     * Runs after the user edits a field of one of the caller's bars on this
     * editor, by typing, deleting, or pasting, with the bar's field texts at
     * the time the listener turn starts. Notifications coalesce as
     * `onDidChangeSelection`'s do: edits to one bar while a notification is
     * queued join it, and a bar is reported once per turn.
     * @throws HostError with InvalidTarget or Cancelled.
     */
    onDidEditBar(listener: (edit: EditorBarEdit) => void | Promise<void>): Promise<Disposable>;
    /**
     * Runs after Knot closes one of the caller's popovers on this editor, with
     * the popover's ID and the reason. Closing it with `closePopover`, the
     * editor closing, and the package unloading report nothing. Closes while
     * a notification is queued join it, one call per popover.
     * @throws HostError with InvalidTarget or Cancelled.
     */
    onDidClosePopover(listener: (close: EditorPopoverClose) => void | Promise<void>): Promise<Disposable>;
    /**
     * Runs after the user dismisses one of the caller's zones on this editor
     * with Escape, with the zone's ID. Closing it with `closeZone`, the
     * editor closing, and the package unloading report nothing. Dismissals
     * while a notification is queued join it, one call per zone.
     * @throws HostError with InvalidTarget or Cancelled.
     */
    onDidCloseZone(listener: (close: EditorZoneClose) => void | Promise<void>): Promise<Disposable>;
  }
}
