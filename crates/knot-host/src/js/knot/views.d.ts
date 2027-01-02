declare module "knot" {
  const viewIdentity: unique symbol;
  /** Opaque live extension-addressable view identity; not a native handle. */
  export type ViewId = string & { readonly [viewIdentity]: true };

  /** What a modal shows. */
  export interface ModalContent {
    /** Names the modal's key context, `modal:<id>`, which holds while it has
     * focus; Knot picks a name by default. */
    readonly id?: string;
    /** The sheet's header on macOS, the dialog's title elsewhere. */
    readonly title: string;
    /** Icon buttons above the layout; each runs its command in the modal. */
    readonly toolbar?: readonly CompositeToolbarItem[];
    /** Its content, as a composite view's, and as a popover's it may hold no
     * view. A dialog's buttons are a `controls` row, and `modal.close`
     * closes the modal of the command's target. */
    readonly layout: CompositeGroup;
    /** Logical pixels, which zoom scales; the dialog is the panel's width by
     * default. It never exceeds its window. */
    readonly width?: { readonly pixels: number };
    /** The dialog takes its content's height by default; content that does
     * not fit scrolls. */
    readonly height?: { readonly pixels: number };
    /** Whether an Escape the keymap leaves closes the modal. Default true. */
    readonly dismissable?: boolean;
  }
  /** Why Knot closed a modal: `"escape"` was left unclaimed, `"window"`
   * closed it, or `"command"` (`modal.close`) ran. */
  export type ModalCloseReason = "escape" | "window" | "command";
  /** An open modal, from `workbench.openModal`. */
  export interface Modal extends AsyncDisposable {
    /** Replace the title, the toolbar, and the layout, each when given; a
     * member with the same `key` keeps its view.
     * @throws HostError with InvalidTarget once the modal is closed. */
    update(changes: Partial<Pick<ModalContent, "title" | "toolbar" | "layout">>): Promise<void>;
    /** Close it; closing a closed modal does nothing. Its listeners are not
     * called. */
    close(): Promise<void>;
    /** Knot closed the modal, for the reason it gives; once. */
    onDidClose(listener: (event: { readonly reason: ModalCloseReason }) => void | Promise<void>): AsyncDisposable;
  }
  /** How a tree row was activated. */
  export type TreeGesture = "click" | "doubleClick" | "middleClick" | "rightClick" | "enter";
  /** The argument value of a tree row's command. */
  export interface TreeRowActivation {
    readonly gesture: TreeGesture;
    readonly arguments: JsonValue;
  }
  /**
   * One semantic command-backed action on a row, group header, or frame.
   * Arguments are JSON and are passed to the command as its argument value;
   * an absent value is null. Clicking an action never activates the row.
   * An action with an `icon` renders as an icon button that shows `label` as
   * its tooltip; otherwise it renders as a text button.
   */
  export interface TreeAction {
    readonly label: string;
    /** An icon such as `action.refresh`. */
    readonly icon?: IconRef;
    readonly command: string;
    readonly arguments?: JsonValue;
    /** Offer the action only in a menu, not as a button: a row's in its
     * context menu, a frame's in the options menu (⋮) of the tool window
     * showing the tree. */
    readonly menuOnly?: boolean;
    /** In the context menu, actions of one group sit together, groups in
     * alphabetical order and ungrouped actions last, with a separator between
     * groups. */
    readonly group?: string;
    /** Within a group, lower values come first. */
    readonly order?: number;
    /** Show the button on a row only while the row is pointed at or selected. */
    readonly showOnHover?: boolean;
    /** Draw the button pressed, or the menu entry checked. */
    readonly toggled?: boolean;
    /**
     * Whether a row's action takes several rows. Its command always receives
     * an array of the rows' `arguments`, in display order, even for one row.
     * The context menu of several selected rows shows only such actions, and
     * only those whose `command` every selected row has; a button acts on its
     * own row. Ignored for a frame action.
     */
    readonly multiple?: boolean;
  }
  /**
   * Native tree semantics. Optional description, icon and command are nullable.
   * A group is a non-activatable, non-disclosure header that organizes child
   * rows; its children are fetched immediately and remain visible.
   */
  export interface TreeItem {
    /** Author-supplied identity, stable and unique within the provider tree. */
    readonly id: string;
    /** Plain text, or pieces in their own style, such as a bold match or a
     * colored tag. A selected row keeps its pieces' font but not their color. */
    readonly label: string | readonly TextPiece[];
    readonly description?: string | null;
    /** Plain text shown while the pointer is over the row. */
    readonly tooltip?: string | null;
    /** Muted text under the label. It wraps, and the row grows to fit it. */
    readonly detail?: string | null;
    /** How many lines `detail` may wrap over before it is cut off, 1 to 255;
     * without it the whole text shows. */
    readonly detailMaxLines?: number | null;
    /** An icon such as `symbol`, `{ file: "main.rs" }`, or `{ folder: "src" }`. */
    readonly icon?: IconRef | null;
    /** Required expansion state; never inferred from child results. */
    readonly collapsibleState: "none" | "collapsed" | "expanded";
    /**
     * Activation command for ordinary item rows; ignored for groups. A row that
     * can expand toggles on click and Enter and runs no command. The command
     * receives `{ gesture, arguments }` as its argument value, with the
     * gesture that activated the row and this item's `arguments`.
     * A double click runs `click` and then `doubleClick`. `rightClick` is
     * delivered only for a row without actions, since actions open the
     * context menu instead.
     */
    readonly command?: string | null;
    /** Passed to the row's command as `arguments`; JSON, absent is null. */
    readonly arguments?: JsonValue;
    /** Row kind; defaults to "item". */
    readonly kind?: "item" | "group";
    /** How a group draws its title: `caps` (the default), small, uppercase,
     * and muted, with a line above it after other rows; or `bold`, in
     * sentence case and the text color, its rows indented under it and its
     * `statusText` a count pill that gives way to the group's actions while
     * they show. */
    readonly groupStyle?: "caps" | "bold";
    /** Whether the row can take the selection; defaults to true. Arrows skip
     * a row that cannot, as for a section title, and clicking it selects
     * nothing. */
    readonly selectable?: boolean;
    /** Set the row off as a header: a rounded band, and room above it
     * unless it opens the tree. */
    readonly header?: boolean;
    /** Paint the row dimmed, as for an ignored file. */
    readonly muted?: boolean;
    /** Paint the label in a heavier weight, as for an unread entry. */
    readonly bold?: boolean;
    /** Show a spinner in place of the row's icon while its content loads. */
    readonly loading?: boolean;
    /** Right-aligned short status text, e.g. a Git change letter. */
    readonly statusText?: string | null;
    /** A key binding as `commands.list` gives it, such as `⇧⌘P`, shown at
     * the right as one key chip per key. */
    readonly keys?: string | null;
    /** The color of the row's icon when the icon chooses none, such as
     * `text.accent`. */
    readonly iconColor?: ColorKey | null;
    /** A badge dot in this key's color; put any short label in statusText. */
    readonly badge?: ColorKey | null;
    /** Texts in tinted pills: where the icon would be for a row without an
     * icon, after `statusText` for one with an icon. */
    readonly pills?: readonly PickerBadge[];
    /** The row's part of a graph, such as a commit graph, drawn before the
     * row's content and joined to the parts of the rows around it. */
    readonly graph?: TreeGraph | null;
    /** Muted texts at the row's end, one per `columns` entry of the view's
     * content from the first; more than that reject the children. */
    readonly cells?: readonly string[];
    /** Row or group actions; frame actions belong to the contribution. */
    readonly actions?: readonly TreeAction[];
    /** Whether the row can be dragged onto a `dropTarget` row of its tree.
     * Needs the contribution's `drop` command. A selected row drags the whole
     * selection, and only if every row of it is `draggable`. */
    readonly draggable?: boolean;
    /** Whether a dragged row, or files dragged from another application, can
     * be dropped onto this row. Needs the contribution's `drop` or `dropFiles`
     * command. The space below the rows stands for the only top-level row. */
    readonly dropTarget?: boolean;
    /** The resource the row stands for: commands invoked on the row get it
     * as `CommandContext.resource`, and a `draggable` row with a file can be
     * dropped onto the editor area, which opens it as a tab. Where the
     * system supports it, a `draggable` row with a `file:` one can also be
     * dropped onto another application, which receives the file. */
    readonly resource?: TreeResource;
    /** Painted as the decoration of a resource is, in place of the one of
     * the row's `resource`: for a row that shows something else than the
     * current state, such as what a commit did to a file. An unknown field or
     * a malformed badge rejects the children. */
    readonly decoration?: Pick<ResourceDecoration, "color" | "badge" | "tooltip"> | null;
    /** What the decoration colors: the label and the badge
     * (`label`, the default), or only the badge, the label keeping the row's
     * color. */
    readonly decorationColor?: "label" | "badge";
  }
  /**
   * One row's part of a graph: a dot at its middle, and lines through its
   * upper and lower half. A line that passes the row is in both. Lanes count
   * from 0 at the left, up to 65535; the row cuts off those past the 16th.
   */
  export interface TreeGraph {
    readonly dot: { readonly lane: number; readonly color: ColorKey };
    /** Lines from the row's top edge to its middle. */
    readonly above?: readonly TreeGraphLine[];
    /** Lines from the row's middle to its bottom edge. */
    readonly below?: readonly TreeGraphLine[];
  }
  /** A line through half a row, from the lane at its upper end to the lane
   * at its lower end. */
  export interface TreeGraphLine {
    readonly from: number;
    readonly to: number;
    /** Such as `graph.color0`. */
    readonly color: ColorKey;
  }
  /** A column for the `cells` of a tree's rows. */
  export interface TreeColumn {
    /** In pixels at 100% zoom. */
    readonly width: number;
  }
  /** The resource a tree row stands for. */
  export interface TreeResource {
    readonly uri: string;
    readonly kind: "file" | "folder";
  }
  /** The argument value of a tree's `drop` command. */
  export interface TreeDrop {
    /** The dragged rows, in display order; never empty. */
    readonly sources: readonly { readonly id: string; readonly arguments: JsonValue }[];
    /** The row it was dropped onto. */
    readonly target: { readonly id: string; readonly arguments: JsonValue };
    /** Whether Option was held at drop time, asking for a copy. */
    readonly copy: boolean;
  }
  /** The argument value of a tree's `dropFiles` command. */
  export interface TreeFileDrop {
    /** The `file:` URIs of the dropped files and folders; never empty. */
    readonly files: readonly string[];
    /** The row they were dropped onto. */
    readonly target: { readonly id: string; readonly arguments: JsonValue };
  }
  /** Explicit live context supplied to a contributed view's provider. */
  export interface ViewContext {
    /** Window owning this native instance. */
    readonly window: WindowTarget;
    /** Opaque native instance identity while this presentation stays live. */
    readonly instance: ViewId;
    /** The `key` of the layout member that shows the view, which tells apart
     * several trees of one registration; null for a member without a key and
     * for a tool window. */
    readonly key: string | null;
  }
  /** What a tree asks for along with a parent's children. */
  export interface TreeChildrenContext extends ViewContext {
    /**
     * The ID of the last loaded child, to answer with the children after it;
     * null asks from the first child.
     */
    readonly after: string | null;
    /**
     * How many children are loaded. Answer with at least as many, so that a
     * refresh keeps the rows on screen; 0 leaves the length of the page to
     * the provider. A provider that answers with every child can ignore it.
     */
    readonly count: number;
  }
  /** Part of a parent's children, for a provider that loads them in pages. */
  export interface TreePage {
    readonly items: Iterable<TreeItem>;
    /**
     * Whether children follow these: the tree asks for them as the end of the
     * loaded rows comes near. A page with no new child is taken as the last.
     */
    readonly more: boolean;
  }
  /** What is selected in a tree, among the rows it shows. */
  export interface TreeSelection {
    /**
     * The ID of the row the keyboard is on, or null when it is on none. That
     * row may not be selected, so act on `ids`.
     */
    readonly lead: string | null;
    /** The IDs of the selected rows, in display order. */
    readonly ids: readonly string[];
  }
  /** What one instance of a tree has selected. */
  export interface TreeSelectionChange extends ViewContext, TreeSelection {}
  /** Whether a window shows a tool window. */
  export interface ViewShown {
    readonly window: WindowTarget;
    readonly shown: boolean;
  }
  /** Tree callbacks have no implicit window, active buffer or public signal. */
  export interface TreeDataProvider {
    /**
     * Return children of parentId; null requests roots. Must return an iterable
     * of valid items, not a string or accidental array-like object, or a
     * TreePage of them when there may be too many to load at once.
     * Context identifies the requesting window and native instance explicitly.
     * Throws, rejections and invalid items become isolated request diagnostics.
     * Native generation validation discards stale results. Receiver cancellation
     * releases pending work without promising JavaScript stack unwind.
     */
    getChildren(parentId: string | null, context: TreeChildrenContext): Iterable<TreeItem> | TreePage | Promise<Iterable<TreeItem> | TreePage>;
  }
  /**
   * Views are tool windows, each docked in one of six slots around the
   * document center. A slot shows at most one tool window.
   */
  export type ViewLocation =
    | "leftTop"
    | "leftBottom"
    | "rightTop"
    | "rightBottom"
    | "bottomLeft"
    | "bottomRight";
  /** Initial placement; remembered user layout overrides it on later windows. */
  export interface ViewPlacement {
    /**
     * Slot. Defaults to `leftTop`. `emptyCenter` is not a tool window: a
     * layout view shown in place of the document center while that has no
     * tabs, with no stripe button. At most one view has it at a time, and
     * `order` and `visible` do not apply.
     */
    readonly location?: ViewLocation | "emptyCenter";
    /** Deterministic order among the tool windows of a slot; defaults after native tools. */
    readonly order?: number;
    /** Initial visibility. Defaults to true. */
    readonly visible?: boolean;
  }
  /**
   * Native content for one contributed view. A tree is populated through its
   * provider; a layout tool window starts empty and is replaced with update.
   */
  export type ViewContent =
    | Readonly<{
      kind: "tree";
      provider: TreeDataProvider;
      density?: TreeDensity;
      /** Columns at the right edge of the tree for its rows' `cells`. In a
       * narrow view they shrink before the labels do. */
      columns?: readonly TreeColumn[];
      /**
       * Whether row menus end with the `resource` menu items for a row's
       * resource. Defaults to true; false suits rows that reference a file
       * rather than stand for it, which keep their `resource` for commands,
       * decorations, and drag.
       */
      resourceMenu?: boolean;
      /** How many rows can be selected at once. Defaults to `multiple`;
       * `single` suits rows without actions. */
      selection?: "multiple" | "single";
    }>
    | Readonly<{ kind: "layout" }>;
  /**
   * How much room a tree's rows take. `standard`, the default, suits tool
   * windows; `comfortable` rows are taller, for a short list to pick from
   * such as a start page.
   */
  export type TreeDensity = "standard" | "comfortable";
  /** One lifecycle-owned native view definition. */
  export interface ViewContribution {
    /** Stable, unique, namespaced identity; `knot.` is reserved. */
    readonly id: string;
    readonly title: string;
    /** Omitted for a container tool window, which holds the tabs opened into
     * it, such as terminals; see `terminals.open`. */
    readonly content?: ViewContent;
    /** A container's command that opens a tab in it: the `+` button runs it,
     * and so does showing the container while it has no tabs. */
    readonly newTab?: string;
    /** A tree's command that runs when `draggable` rows are dropped onto a
     * `dropTarget` row; it receives a {@link TreeDrop} and rejects a drop it
     * cannot do. */
    readonly drop?: string;
    /** A tree's command that runs when files or folders dragged from another
     * application are dropped onto a `dropTarget` row; it receives a
     * {@link TreeFileDrop} and rejects a drop it cannot do. */
    readonly dropFiles?: string;
    /** A tree's command that Enter runs when several rows are selected; it
     * receives an array of the `arguments` of those rows, in display order.
     * Without it Enter does nothing then. */
    readonly openSelection?: string;
    /** Actions shown in the frame toolbar; only meaningful for tree frames. */
    readonly actions?: readonly TreeAction[];
    readonly placement?: ViewPlacement;
    /** Whether composite views host this view instead of a tool window:
     * `show`, `hide`, `focus`, and `toggle` do nothing. A composite's `tree`
     * member takes the registration, and each composite holding it shows one
     * instance, so they share its content. Tree views only; defaults to
     * false. */
    readonly embedded?: boolean;
  }
  export interface TreeEditOptions {
    /** The initial text; defaults to empty. */
    readonly value?: string;
    /** UTF-16 range of `value` to select; all of it when omitted. */
    readonly selection?: readonly [start: number, end: number];
    /** Called with each typed value, and the initial one; a returned message
     * shows under the field and blocks the commit, nothing or null accepts.
     * Calls are serial; a throw stops further calls, accepts the values
     * typed after it, and is rethrown once the edit settles. */
    readonly validate?: (value: string) => string | null | undefined | Promise<string | null | undefined>;
  }
  export interface TreeNewItemOptions extends TreeEditOptions {
    /** The icon of the new row. */
    readonly icon?: IconRef;
  }
  /** Registration owns one contributed view across every live window. */
  export interface ViewRegistration extends Disposable {
    readonly id: string;
    /**
     * Show this view in every live window, or only in one explicit
     * window. Programmatic presentation never updates the fresh-window default.
     * @throws HostError with InvalidTarget for a stale window, or Cancelled on
     * teardown.
     */
    show(window?: WindowTarget): Promise<void>;
    /** Hide this view in every live window, or only in one window. */
    hide(window?: WindowTarget): Promise<void>;
    /**
     * Show if hidden, then focus this view in every window or one window.
     * With `member`, a layout view focuses its editor member with that key
     * instead of the view it last focused; a key that names no editor
     * focuses as without it.
     */
    focus(window?: WindowTarget, options?: { readonly member?: string }): Promise<void>;
    /** Show and focus this view where it is hidden or not focused, and hide it
     * where it is focused, returning focus to the center. */
    toggle(window?: WindowTarget): Promise<void>;
    /**
     * Paint a dot in the color of an "info", "warning", or "error" notice on
     * the tool's stripe button in every window, or clear it with null.
     * @throws HostError with OwnershipDisposed after disposal starts or
     * Cancelled on teardown.
     */
    setBadge(badge: "info" | "warning" | "error" | null): Promise<void>;
    /**
     * Replace the toolbar actions of a tree view in every window, including
     * windows opened later.
     * @throws HostError with OwnershipDisposed after disposal starts,
     * ContentKindMismatch for a view that isn't a tree, or Cancelled on
     * teardown.
     */
    setActions(actions: readonly TreeAction[]): Promise<void>;
    /**
     * Invalidate root children when parentId is omitted/null, otherwise that
     * parent's children. Omitting window invalidates every live instance; an
     * explicit window must own a live instance. `key` limits it to the
     * instances that a layout member of that key shows, of which there must
     * be one.
     * Resolution acknowledges native invalidation, not fetch or paint. Calls
     * accepted before disposal retain request order and settle before cleanup
     * acknowledgement.
     * @throws HostError with OwnershipDisposed after disposal starts,
     * ViewRegistrationNotFound for stale native ownership, ViewNotFound for a
     * window or key without a live instance, or Cancelled on teardown.
     */
    invalidate(parentId?: string | null, window?: WindowTarget, key?: string): Promise<void>;
    /**
     * Turn the label of row `id` into a text field in the window the command
     * runs in. Enter or losing focus commits, and Escape dismisses. While
     * `validate` has not answered the typed value, a commit waits; a message
     * it returns shows under the field and blocks the commit. Keys typed
     * while a key-invoked command waits for the edit go to the field.
     * @throws HostError with ContextUnavailable outside a command,
     * TreeItemNotFound for a row that is not loaded, ViewNotFound, or
     * Cancelled.
     */
    editLabel(id: string, options?: TreeEditOptions): Promise<InputResult>;
    /**
     * Expand the row `parentId` and show a temporary row with an empty field
     * first among its children, in the window the command runs in. Committing
     * an empty field dismisses; otherwise it behaves like `editLabel`. The
     * caller creates the item and invalidates the parent.
     */
    editNewItem(parentId: string, options?: TreeNewItemOptions): Promise<InputResult>;
    /**
     * Expand each ancestor named by `idPath`, waiting for its children, then
     * select and scroll to the last ID, in every live window or one explicit
     * window, and only in layout members keyed `key` when given. The path is the IDs from a root row down to the target; the
     * reveal stops where a row is missing. Resolution acknowledges the request,
     * not the expansion. Tree frames only.
     * @throws HostError with OwnershipDisposed after disposal starts,
     * ViewRegistrationNotFound for stale native ownership, ViewNotFound for a
     * window or key without a live instance, ContentKindMismatch for a non-tree view, or
     * Cancelled on teardown.
     */
    reveal(idPath: readonly string[], window?: WindowTarget, key?: string): Promise<void>;
    /**
     * Call `listener` when the selection of a tree or its lead changes in a
     * window, by the user or by `reveal`: also when a refresh leaves out a
     * selected row, which is selected again if it comes back. The selection at
     * the time of the call is not reported. Calls are serial: while the
     * listener's promise is pending, only the latest selection of each
     * instance is kept for the next call.
     * @throws HostError with OwnershipDisposed after disposal starts,
     * ContentKindMismatch for a view that isn't a tree, or Cancelled on
     * teardown.
     */
    onDidChangeSelection(listener: (selection: TreeSelectionChange) => void | Promise<void>): Promise<Disposable>;
    /**
     * Call `listener` for each window that shows this tool window, then
     * whenever a window shows or hides it, however that came about. A window
     * it was not called for does not show it, and one that closes is not
     * reported. Calls are serial: a window that changes twice while the
     * listener's promise is pending is reported as it is after that, and not
     * at all if it is back to what the listener knows.
     * @throws HostError with OwnershipDisposed after disposal starts,
     * ContentKindMismatch for a view that is not a tool window (`embedded` or
     * placed in the `emptyCenter`), or Cancelled on teardown.
     */
    onDidChangeShown(listener: (change: ViewShown) => void | Promise<void>): Promise<Disposable>;
    /**
     * Replace what a layout tool window, or the `emptyCenter` view, shows
     * (both "the tool window" below): its `layout`, a row or column
     * as in a composite view's, and the `toolbar` of buttons above it, each
     * when given. A keyed member that shows the same thing keeps its view,
     * with its handle, state, and focus; the same rules as a composite's
     * `update`. Embedded views of this package that the layout names are
     * hosted by this window's tool window, and a click on a control or
     * toolbar button runs its command with the tool window as the target and
     * the view focused there as its focus. The tool window is empty until
     * the first update.
     *
     * Without `window`, every live window changes and the last such
     * `layout` and `toolbar` are retained for windows created later;
     * an update to one window is not retained. A web view shows in one
     * window, so a layout with a `web` member names its window. Other
     * content kinds reject with ContentKindMismatch.
     * @throws TypeError for invalid fields or layout, or a `web` member
     * without `window`; HostError with
     * ContentKindMismatch, ViewNotFound (explicit window without a live
     * instance), BufferClosed, InvalidUri, DocumentNotFound, InvalidTarget for
     * a view whose registration ended, OwnershipDisposed, or Cancelled. A
     * failed update changes nothing.
     */
    update(
      changes: {
        readonly layout?: CompositeGroup;
        readonly toolbar?: readonly CompositeToolbarItem[];
      },
      options?: { readonly window?: WindowTarget },
    ): Promise<void>;
  }
}
