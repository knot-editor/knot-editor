declare module "knot" {
  /** One selectable row offered to a picker; fuzzy-matched locally by label,
   * then description. */
  export interface PickerItem {
    readonly id: string;
    readonly label: string;
    /** Muted text beside the label. */
    readonly description?: string | null;
    /** A muted second line. */
    readonly detail?: string | null;
    /** Right-aligned text, such as a keybinding. */
    readonly hint?: string | null;
    /** Painted before the label. */
    readonly icon?: IconRef | null;
    /** The picker opens with this row highlighted; the first such row wins. */
    readonly selected?: boolean;
    /** The IDs of the `tabs` this row shows in; it shows in every tab when
     * omitted or empty. Rows an `onQuery` returns are shown as given, so
     * the tag is for `items`. */
    readonly tabs?: readonly string[] | null;
    /** The ID of the `sections` entry the row belongs to; the first section
     * when omitted.
     * @throws TypeError when it names none of `sections`. */
    readonly section?: string | null;
    /** An initials pill, placed by the picker's `badgeSide`. */
    readonly badge?: PickerBadge | null;
    /** Strikes the row through and dims it, and accepting it (Enter, a click,
     * or the alternate key) does nothing. Its actions still work. */
    readonly disabled?: boolean;
    /** The IDs of the picker's `actions` this row offers, in order, starting
     * with its default. The row shows a "→" hint when it offers any and has
     * no `hint` of its own.
     * @throws TypeError when an ID names none of `actions`. */
    readonly actions?: readonly string[] | null;
    /** Accepting the row (Enter, → with the caret at the end of the query, or
     * a click) opens a list of its own in place, answered by the picker's
     * `onOpen`, instead of settling; the row shows a "›". Cmd+K still lists
     * its `actions`.
     * @throws TypeError when the picker has no `onOpen` and the row no
     * `command`. */
    readonly opens?: boolean;
    /** A command accepting the row runs, as a child of the picker's
     * command, instead of settling; the row shows a "›". The picker the
     * command shows takes the picker's place as the row's list, ← on an empty
     * query or Esc at its top returns here with the query and highlight, and
     * choosing in it closes both, this picker settling `dismissed` once the
     * command finishes, so the command outlives it. When the
     * command shows no picker, the picker stays as it was. Needs no `onOpen`. */
    readonly command?: string | null;
  }
  /** A list a row opens: the options of a picker that describe one list. Its
   * rows may open further lists. Exactly one of `items` and `onQuery` gives
   * the rows. */
  export interface PickerLevel {
    readonly title: string;
    readonly items?: readonly PickerItem[];
    readonly onQuery?: PickerOptions["onQuery"];
    readonly sections?: readonly PickerSection[];
    readonly actions?: readonly PickerAction[];
    readonly tabs?: readonly PickerTab[];
    readonly initialTab?: string;
  }
  /** One action a picker offers on its rows. */
  export interface PickerAction {
    readonly id: string;
    readonly label: string;
    readonly icon?: IconRef | null;
  }
  /** Text in a pill tinted with a theme color. */
  export interface PickerBadge {
    readonly text: string;
    /** A theme color key. */
    readonly color: string;
  }
  /** One section of a picker. */
  export interface PickerSection {
    readonly id: string;
    /** The header shown above the section's rows; a section without one
     * starts a new group with no header. */
    readonly label?: string | null;
  }
  /** An option a picker shows beside its field. */
  export interface PickerToggle {
    readonly id: string;
    readonly icon: IconRef;
    readonly tooltip?: string | null;
    /** Whether it starts on. */
    readonly toggled?: boolean;
  }
  /** One scope tab of a picker. */
  export interface PickerTab {
    readonly id: string;
    readonly label: string;
    /** Shown in the empty query field while this tab is active; the picker's
     * `title` shows when absent. Tab switches tabs, so it never accepts this. */
    readonly placeholder?: string;
  }
  /** Selection, an action chosen on a row, or explicit dismissal; dismissal
   * is not an operational failure. `alternate` is true when the row was
   * accepted with the alternate accept key, and is absent otherwise. `path`
   * is the IDs of the rows opened to reach the list the row was in, empty at
   * the top level. A picker with `acceptsQuery` settles the alternate accept
   * key as `query`: the field's text, the IDs of the toggles that were on,
   * and the highlighted row's ID, or null when no row could be accepted. */
  export type PickerResult = Readonly<
    | { kind: "selected"; id: string; path: readonly string[]; alternate?: true }
    | { kind: "action"; id: string; action: string; query: string; path: readonly string[] }
    | { kind: "query"; query: string; toggled: readonly string[]; highlighted: string | null;
        path: readonly string[] }
    | { kind: "dismissed" }>;
  /** Accepted text or explicit dismissal. `highlighted` is the index of the
   * completion highlighted when the text was accepted, or null when none was:
   * no list, or one answering earlier text than the field now holds. */
  export type InputResult = Readonly<
    { kind: "accepted"; value: string; highlighted: number | null } | { kind: "dismissed" }>;
  /** Confirmed or dismissed native confirmation. */
  export type ConfirmationResult = Readonly<
    { kind: "confirmed" } | { kind: "dismissed" }>;
  /** Selected directory URI or explicit dismissal; dismissal is not a failure. */
  export type FolderPickerResult = Readonly<
    { kind: "selected"; uri: string } | { kind: "dismissed" }>;
  /** An explicit target or the admitted command's window is required; a
   * context-free call without either rejects ContextUnavailable. */
  export interface TransientTargetOptions { readonly target?: WindowTarget; }
  /** A row a picker's `onQuery` answers with. */
  export interface PickerRow extends PickerItem {
    /** UTF-16 ranges of `label` to highlight as matched, as `completion.match`
     * returns them. */
    readonly labelMatches?: readonly (readonly [start: number, end: number])[] | null;
    /** UTF-16 ranges of `description` to highlight as matched. */
    readonly descriptionMatches?: readonly (readonly [start: number, end: number])[] | null;
  }
  /** Rows an `onQuery` answers with the sections they group into, such as
   * one per file of a search; the sections replace the picker's for these
   * rows.
   * @throws TypeError for repeated section IDs, or a row whose `section`
   * names none of them. */
  export interface PickerAnswer {
    readonly rows: readonly PickerRow[];
    readonly sections?: readonly PickerSection[];
    /** Muted text under the rows while they show, such as a match count. */
    readonly footer?: string | null;
    /** The ID of a tab to switch to along with these rows, such as the one
     * a typed prefix names; an ID that is no tab of the picker, or the
     * active one, changes nothing. The rows are the new tab's, so the switch
     * asks for nothing again. */
    readonly tab?: string | null;
  }
  export interface PickerOptions extends TransientTargetOptions {
    readonly title: string;
    /** The rows to match locally; exclusive with `onQuery`. */
    readonly items?: readonly PickerItem[];
    /**
     * Supplies the rows in place of `items`. Called with the query, first
     * with the empty one and then whenever it changes; the picker does no
     * matching of its own and shows the rows in the order returned, with the
     * ranges they carry highlighted. Each query is passed as it changes, even
     * while an earlier call runs; only the answer to the latest call applies,
     * and answers still pending when the picker settles are dropped. A throw
     * from the latest call stops further calls and is rethrown once the
     * picker settles; an earlier call's throw is dropped with its answer. A
     * call still running after the picker settles loses the command's
     * target. `tab` is the active tab's ID,
     * or null without `tabs`; a tab change calls it again, and an answer
     * applies only while the field and the tab still hold what it answers.
     * An answer of rows groups them by the picker's `sections`; a
     * `PickerAnswer` brings its own. `toggled` is the IDs of the `toggles`
     * that are on, in their order; flipping one calls it again, and an
     * answer applies only while the toggles still hold what it answers.
     * `onHighlight` works as it does with `items`.
     *
     * An async iterable, such as an async generator returns, gives several
     * answers to one query, each replacing the one before; the highlighted
     * row, found by its ID, and the scroll position stay. The next answer is
     * asked for once one shows. Iteration stops, running a generator's
     * `finally`, when the query, tab, or toggles change, when an answer
     * switches the tab, or when the picker settles; a generator still waiting
     * then stops at its next `yield`. It may start over for the same query
     * when the user returns from a nested list or a row's actions. Enter with
     * no rows yet waits for the first answer that has some, or the last.
     */
    readonly onQuery?: (
      query: string,
      tab: string | null,
      toggled: readonly string[],
    ) => readonly PickerRow[] | PickerAnswer | Promise<readonly PickerRow[] | PickerAnswer>
      | AsyncIterable<readonly PickerRow[] | PickerAnswer>;
    /**
     * Scope tabs shown under the field, the first active; by convention an
     * "All" tab leads. The IDs must be unique. Tab and Shift+Tab switch
     * tabs, as the commands `picker.next-tab` and `picker.previous-tab`
     * bound in the `picker` view; clicking a tab does too. With `items`, a
     * row shows in the tabs its `tabs` names before matching.
     */
    readonly tabs?: readonly PickerTab[];
    /**
     * Groups the rows. With `items`, rows group by their `section` in this
     * order, matching and ranking happen inside each section, and a section
     * with no match is hidden. With `onQuery`, the rows keep the order
     * returned and a header shows wherever the `section` changes. Headers
     * cannot be selected. Combined with `tabs`, tabs filter first. The IDs
     * must be unique.
     */
    readonly sections?: readonly PickerSection[];
    /**
     * Actions rows may offer. The `picker.show-actions` command (Cmd+K, and
     * → with the caret at the end of the query) replaces the rows with the
     * highlighted row's actions under a fresh query, and ← on an empty query
     * or Esc returns to the rows with the earlier query and highlight.
     * Choosing one settles the picker with `{ kind: "action", id, action, query }`;
     * `picker.run-action { action }` chooses one on the highlighted row
     * directly. Enter on a row still settles as `selected`. The IDs must be
     * unique.
     */
    readonly actions?: readonly PickerAction[];
    /**
     * Options shown as icons at the end of the field, such as match case,
     * which `onQuery` reads. A click flips one, as does the command
     * `picker.toggle { toggle }`, which a package binds in the `picker`
     * view. Every list a row opens shares them. The IDs must be unique.
     * @throws TypeError without `onQuery`.
     */
    readonly toggles?: readonly PickerToggle[];
    /** The ID of the tab that starts active; the first by default.
     * @throws TypeError when it names none of `tabs`. */
    readonly initialTab?: string;
    /** The text the field starts with, filtering the rows from the first
     * frame. Defaults to empty. */
    readonly query?: string;
    /** Whether the picker reopens with the query it last held in the
     * workspace, selected so typing replaces it, unless `query` is given or
     * the `picker.restoreQuery` setting is off. Defaults to false: the field
     * starts empty. */
    readonly restoreQuery?: boolean;
    /** The alternate accept key (Cmd+Enter) settles with the query, as
     * `{ kind: "query" }`, even with no row to accept, such as a search that
     * opens its results elsewhere. Enter settles the same way when the query is
     * not empty and no row matches it. */
    readonly acceptsQuery?: boolean;
    /** Where every row's `badge` shows: `"start"` (the default) before the
     * icon and label, or `"end"` after the description. */
    readonly badgeSide?: "start" | "end";
    /**
     * Called with the highlighted item's ID, or null when nothing matches,
     * first for the initial highlight and then whenever it changes. Calls are
     * serial; while one runs, later changes collapse into the latest, and the
     * picker's result waits for the call in flight. Undoing
     * a preview after dismissal is the caller's job. A throw stops further
     * calls and is rethrown once the picker settles.
     */
    readonly onHighlight?: (id: string | null, path: readonly string[]) => void | Promise<void>;
    /**
     * Called when a row with a `command` is accepted, before the command runs,
     * which waits for it; such a row does not settle the picker, so this is
     * how the caller learns of it. `id` is the row's and `path` the IDs of the
     * rows opened to reach its list, empty at the top level. A throw keeps the
     * command from running and is rethrown once the picker settles.
     */
    readonly onCommand?: (id: string, path: readonly string[]) => void | Promise<void>;
    /**
     * Answers the list a row with `opens` shows. `path` is the IDs of the
     * rows opened from the top, the last being the row just opened. Enter or
     * → on such a row calls it, freezes the field until the answer applies,
     * and shows the list in place under a fresh query; ← on an empty query or
     * Esc returns to the list above with its query and highlight, and Esc at
     * the top level dismisses. A list's `onQuery`, `onHighlight`, and the
     * `path` of results work as at the top level. A throw is rethrown once
     * the picker settles.
     */
    readonly onOpen?: (path: readonly string[]) => PickerLevel | Promise<PickerLevel>;
    /**
     * The IDs of rows to open when the picker shows, outermost first, so a
     * caller can start deep and still let ← climb. Calls `onOpen` for each
     * prefix before showing. `query` starts in the deepest list.
     * @throws TypeError without `onOpen`.
     */
    readonly path?: readonly string[];
  }
  /** One completion listed under an input. */
  export interface InputCompletion {
    readonly label: string;
    /** The whole new field text when the completion is accepted. */
    readonly value: string;
    /** Muted text after the label. */
    readonly description?: string;
    /** Right-aligned muted text, such as a keybinding. */
    readonly hint?: string;
    /** Painted before the label. */
    readonly icon?: IconRef;
    /** UTF-16 ranges of `label` to highlight as matched, as `completion.match`
     * returns them. */
    readonly matches?: readonly (readonly [start: number, end: number])[];
    /** UTF-16 ranges of `description` to highlight as matched. */
    readonly descriptionMatches?: readonly (readonly [start: number, end: number])[];
  }
  /** What an input's `onChange` may answer with besides a plain message. */
  export interface InputFeedback {
    /** The muted message line; omitted or null clears it. */
    readonly message?: string | null;
    /** Completions in display order; omitted or empty hides the list. */
    readonly items?: readonly InputCompletion[];
  }
  export interface InputOptions extends TransientTargetOptions {
    readonly title: string;
    /** Initial text; defaults to empty. */
    readonly value?: string;
    /**
     * Fixed text shown before the field, outside its value, as a command
     * line shows `:`. With a prompt, Backspace on an empty field dismisses
     * the input.
     */
    readonly prompt?: string;
    /**
     * Muted text shown in the empty field. Tab on an empty field copies it
     * into the field as an ordinary edit, so `onChange` runs. While a
     * completion row is highlighted (an empty field with `history` lists all
     * of it), Tab accepts that row instead.
     */
    readonly placeholder?: string;
    /**
     * Earlier entries, newest first. The entries matching the typed text, as
     * `completion.match` matches, head the completion list in that order,
     * before what `onChange` returns; an empty field lists the whole history.
     * They are chosen with the completion keys, and Enter still submits the
     * field's text. `highlighted` in the result counts only the items
     * `onChange` returned, and is null while a history row is highlighted.
     * The extension owns, caps and persists the entries.
     */
    readonly history?: readonly string[];
    /**
     * Called with the field's text, first with the initial value and then
     * whenever it changes. Calls are serial; while one runs, later changes
     * collapse into the latest, and the input's result waits for the call in
     * flight. A returned string shows as a muted message
     * line under the field; null or nothing clears it. An {@link InputFeedback}
     * object carries a message and a completion list. The list shows under
     * the field with its first row highlighted; Up, Down, Ctrl-N and Ctrl-P
     * move the highlight, and Tab replaces the field with its `value`, which
     * calls `onChange` again. Enter always submits the field as shown.
     * Feedback applies only while the field still holds the value it answers;
     * otherwise it is dropped. A throw, or a return value of another shape,
     * stops further calls and is rethrown once the input settles.
     */
    readonly onChange?: (
      value: string,
    ) => string | InputFeedback | null | void | Promise<string | InputFeedback | null | void>;
  }
  export interface ConfirmationOptions extends TransientTargetOptions {
    readonly title: string;
    readonly message?: string;
    readonly confirmLabel?: string;
    readonly cancelLabel?: string;
  }
}
