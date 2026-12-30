declare module "knot" {
  /** A composite view kind, registered with `workbench.registerComposite`. */
  export interface CompositeContribution {
    /** Stable, unique, namespaced identity; `knot.` is reserved. */
    readonly id: string;
  }
  /** What a composite view's tab shows. */
  export interface CompositeTab {
    /** The tab title; long titles truncate, with the full title in a tooltip. */
    readonly title: string;
    readonly icon?: IconRef;
    /** A resource URI whose decorations, such as a Git status color, the tab
     * shows as a document tab does. */
    readonly resource?: string;
    /** Plain text, newlines allowed, the tab's tooltip shows; the title when
     * absent. */
    readonly tooltip?: string;
  }
  /** An icon button of a composite's toolbar. Clicking it runs the command
   * with the composite's tab as the target and the view focused there as its
   * focus, wherever focus is. */
  export interface CompositeButton {
    /** The tooltip. */
    readonly label: string;
    readonly icon: IconRef;
    readonly command: string;
    readonly arguments?: JsonValue;
    /** Shows the button pressed: always when true, or while the view with the
     * given ID is shown in the window, in the toolbar of a layout tool window.
     * Defaults to false. */
    readonly toggled?: boolean | { readonly view: string };
    /** Dims the button and ignores clicks. Defaults to false. */
    readonly disabled?: boolean;
  }
  /** A label in a toolbar: `text` in a pill tinted with the theme color key
   * `color`. It runs nothing. */
  export interface CompositeBadge {
    readonly badge: { readonly text: string; readonly color: string };
  }
  /** Flexible space in a toolbar: the items after it sit at its right end. */
  export interface CompositeSpacer {
    readonly spacer: true;
  }
  /** What a toolbar holds, in order. */
  export type CompositeToolbarItem = CompositeButton | CompositeBadge | CompositeSpacer;
  /** How much of its group's main axis a layout member takes. */
  export type CompositeSize =
    /** A share of the space the `pixels` and `fit` members leave, in
     * proportion to the other weights. Defaults to `{ weight: 1 }`. */
    | { readonly weight: number }
    | { readonly pixels: number }
    /** As tall as the member's content: every line of an editor and row of
     * a tree, or the members of a group. A column without weighted members
     * scrolls as a whole when they don't fit, and an arrow key scrolls it to
     * show the selected tree row. Only for a member of a `column`. */
    | "fit";
  /** A command a part of a layout runs, with the tab or tool window as the
   * target and the view focused there as its focus. */
  export interface CompositeCommand {
    readonly command: string;
    readonly arguments?: JsonValue;
  }
  interface CompositeLayoutMember {
    /** In a popover or zone, the most lines an `editor` or `text` member shows
     * before it scrolls (default 12). Not for composite views. */
    readonly maxLines?: number;
    /** In a popover or zone, the most rows a `tree` member shows before it scrolls
     * (default 12). Not for composite views. */
    readonly maxRows?: number;
    /** Names the member across `update`. A member of the new layout with the
     * key of one in the old and the same content keeps its view, with its
     * handle, state, and focus. Unique in the layout and not empty; a member
     * without a key is always new. */
    readonly key?: string;
    readonly size?: CompositeSize;
    /** The member that has focus when the tab opens; a group gives it to its
     * first view, and tabs show the member. At most one member of a group
     * sets it. When none does, the first view in layout order has focus.
     * Later, the view focused last has it when the tab is selected again. */
    readonly focused?: boolean;
    /** The label of the member's tab. Required for a member of `tabs`, and
     * for no other member. */
    readonly title?: string;
    /** Gives the tab of a member of `tabs` a close button, which runs the
     * command, as a middle click on the tab does. The command closes the tab
     * by leaving the member out of an `update`. */
    readonly close?: CompositeCommand;
    /** Names a size the user can drag. A member sized in `pixels`, other than
     * the first, shows a handle on its top edge in a column and on its left
     * edge in a row. Dragging it sets a height from 40 to 480 pixels or a width
     * from 40 to 1600, remembered under this name for the whole application,
     * across restarts. Members with the same name share it. In a row too narrow
     * for it, the member shrinks to leave weighted members 40 pixels. */
    readonly resize?: string;
  }
  /** An editor on a buffer of `buffers.create` or on a document. A document's
   * editor edits the document and counts the composite as one of its views,
   * once however many editors the composite holds on it: the tab asks about
   * unsaved changes when closing it would close the document's last view. */
  export type CompositeEditor = CompositeLayoutMember & {
    readonly type: "editor";
    /** Muted text shown while the buffer is empty. */
    readonly placeholder?: string;
    /** The editor resolves its settings (`editor.rulers`, `editor.gutter`,
     * `editor.renderWhitespace`) in the scope of the view that holds it: a
     * package writes them with `settings.set(key, value, { view })`. */
    /** Draws the editor as a text field: inset from the edges of its place,
     * in a rounded border that shows focus. A text field is a keyboard focus
     * stop and holds the `field` key context, where Tab and Shift+Tab run
     * `layout.focus-next` and `layout.focus-previous`. Defaults to false. */
    readonly frame?: boolean;
    /** Shows the end of the buffer after each replacement of the text of a
     * read-only buffer, as a log does. Defaults to false, which keeps the
     * position. */
    readonly follow?: boolean;
  } & (
    | { readonly buffer: ExtensionBuffer; readonly document?: never }
    | { readonly document: DocumentId; readonly buffer?: never }
  );
  /** A tree of a view registered with `embedded`. */
  export interface CompositeTree extends CompositeLayoutMember {
    readonly type: "tree";
    readonly view: ViewRegistration;
  }
  /** A web view of `web.create`. It shows in one place at a time: a layout
   * that would show it while another composite or tool window does, or show
   * it twice, rejects with WebViewInUse. Not in a popover or zone. */
  export interface CompositeWeb extends CompositeLayoutMember {
    readonly type: "web";
    readonly view: ExtensionWebView;
  }
  /** A group of members side by side (`row`) or stacked (`column`). A group
   * inside another is a composite view of its own in the view tree. */
  export interface CompositeGroup extends CompositeLayoutMember {
    readonly type: "row" | "column";
    readonly children: readonly CompositeLayout[];
    /** The widest the group is, in pixels; it is centered horizontally in
     * the space it is given. */
    readonly maxWidth?: number;
    /** For a column: with `continuous`, Up on a tree member's first row
     * moves focus to the nearest tree member above that has a row to select,
     * selecting its last row, and Down on the last row moves to the next,
     * selecting its first. The tree it leaves selects nothing. Other members
     * are passed over. */
    readonly navigation?: "continuous";
    /** Whether a line separates the members. Defaults to true. */
    readonly dividers?: boolean;
  }
  /** Members of which one shows at a time, chosen from a strip of their
   * titles. A composite view of its own in the view tree, whose children are
   * all the members; the shown one holds focus. */
  export interface CompositeTabs extends CompositeLayoutMember {
    readonly type: "tabs";
    readonly children: readonly CompositeLayout[];
    /** The `key` of the member to show. When that hides the view with focus,
     * focus moves to the first view of the member. Without it an `update`
     * keeps the member shown, so leave it out unless the package changes
     * which one shows: the user may have picked another meanwhile. */
    readonly selected?: string;
    /** Runs when the user shows another member, whose `key` is added to the
     * arguments as `choice`; the arguments must be an object if given, and
     * every member needs a `key`. An `update` that changes the shown member
     * does not run it. */
    readonly change?: CompositeCommand;
  }
  /**
   * A strip that joins line ranges of two editor members of the layout, as
   * a band between the lines of each, following both editors' scrolling. It
   * is not a view: it has no key, focus, or place in the view tree, and is
   * not a member of `tabs`. Place it between the editors in a `row`. Its
   * `size` defaults to `{ pixels: 72 }`, room for a link action at each
   * edge. It joins editors by `key`, so both
   * keys must name editor members of the layout, and different ones; a
   * connector that does not is a TypeError. Send the links again with an
   * `update` of the layout when the texts change.
   */
  export interface CompositeConnector {
    readonly type: "connector";
    readonly size?: CompositeSize;
    /** The `key` of the editor whose lines the left edge follows. */
    readonly first: string;
    /** The `key` of the editor whose lines the right edge follows. */
    readonly second: string;
    readonly links: readonly CompositeConnectorLink[];
  }
  export interface CompositeConnectorLink {
    /** The lines of the first editor the band's left edge spans. */
    readonly first: LineRange;
    /** The lines of the second editor the band's right edge spans. */
    readonly second: LineRange;
    /** The theme color key the band is filled with, such as
     * `diff.added.background`. */
    readonly color: string;
    /** Buttons that show while the pointer is over the band, at most one at
     * each edge. */
    readonly actions?: readonly CompositeConnectorAction[];
  }
  /**
   * An icon button at the top of a link's band, at one edge of the strip.
   * A click, a press and release on the same button without dragging or
   * scrolling, runs `command` with `arguments` and the composite's tab as
   * the target.
   */
  export interface CompositeConnectorAction {
    /** The edge the button sits at: the first editor's or the second's. A
     * link's only button sits in the middle of the strip. */
    readonly edge: "first" | "second";
    readonly icon: IconRef;
    /** The tooltip. */
    readonly label: string;
    readonly command: string;
    readonly arguments?: JsonValue;
  }
  /** A piece of a controls label. With a `command` it draws as a link, and a
   * click runs it with the composite's tab or the tool window as the target,
   * as a button does. With `options`, a click lists them under the text as a
   * dropdown does, and `command` runs with the chosen option's ID as the
   * `choice` argument. */
  export interface CompositeControlTextPiece extends TextPiece {
    readonly command?: string;
    readonly arguments?: JsonValue;
    readonly options?: readonly CompositeDropdownOption[];
  }
  /** Text in a controls member, which runs nothing itself: muted unless its style
   * gives a color. A member of only labels with no style, and icon buttons or
   * dropdowns, draws as a compact header, such as a title above an editor; styled labels draw as text, such
   * as a large light title. */
  export interface CompositeControlLabel extends TextStyle {
    readonly type: "label";
    /** Plain text, or pieces in their own style over the label's, such as a
     * bold name or a link. */
    readonly text: string | readonly CompositeControlTextPiece[];
    /** Times the size of interface text, from 0.5 to 4. */
    readonly size?: number;
    /** Lets the mouse select the text, which Copy copies: a drag selects, a
     * double click a word, and a triple click the whole label. A press on
     * the label gives the row focus. A selectable label has no links.
     * Defaults to false. */
    readonly selectable?: boolean;
  }
  /** An icon of a controls member, in its own colors when it is defined
   * with them, such as the native `knot`, Knot's application icon. */
  export interface CompositeControlIcon {
    readonly type: "icon";
    readonly icon: IconRef;
    /** Its width and height in logical pixels, which zoom scales, from 8 to
     * 512. */
    readonly size: number;
  }
  /** A checkbox of a controls member. Clicking it runs `command` with the
   * composite's tab or the tool window as the target; the package sends the
   * controls again to change `checked`. */
  export interface CompositeCheckbox {
    readonly type: "checkbox";
    readonly label: string;
    /** Defaults to false. */
    readonly checked?: boolean;
    readonly command: string;
    readonly arguments?: JsonValue;
    readonly tooltip?: string;
    /** Has focus when the layout opens, unless a member is `focused`.
     * Defaults to false. */
    readonly focused?: boolean;
  }
  /** A button of a controls member, which runs `command` as a toolbar
   * button does. With an `icon` it draws as a toolbar button does, showing
   * `label` as its tooltip. */
  export interface CompositeControlButton {
    readonly type: "button";
    readonly label: string;
    /** An icon such as `action.refresh`, drawn in place of the label. */
    readonly icon?: IconRef;
    /** Draws the button as the main action. Defaults to false. */
    readonly primary?: boolean;
    /** Dims the button, ignores clicks, and takes no keyboard focus.
     * Defaults to false. */
    readonly disabled?: boolean;
    readonly command: string;
    readonly arguments?: JsonValue;
    /** Has focus when the layout opens, unless a member is `focused`.
     * Defaults to false. */
    readonly focused?: boolean;
  }
  /** An option of a controls dropdown. */
  export interface CompositeDropdownOption {
    /** Passed to the dropdown's command as `choice`. */
    readonly id: string;
    readonly label: string;
    /** Muted text beside the label. */
    readonly description?: string;
    /** A muted second line. */
    readonly detail?: string;
    /** The list opens on this option. */
    readonly selected?: boolean;
  }
  /** An icon button of a controls member, showing `label` as its tooltip,
   * whose click lists `options` under it. Typing filters them; choosing one
   * runs `command` as a button does, with `{ ...arguments, choice: id }` as
   * its arguments. */
  export interface CompositeDropdown {
    readonly type: "dropdown";
    readonly label: string;
    readonly icon: IconRef;
    readonly command: string;
    /** Must be an object. */
    readonly arguments?: { readonly [key: string]: JsonValue };
    readonly options: readonly CompositeDropdownOption[];
    /** Has focus when the layout opens, unless a member is `focused`.
     * Defaults to false. */
    readonly focused?: boolean;
  }
  /**
   * A row of labels, icons, checkboxes, buttons, and dropdowns, as tall as its content. It
   * has no key, size, or `focused` of its own, and is not a member of `tabs`
   * or in a popover. A click runs the item's command with the tab or tool
   * window as the target, and the view focused there as its focus, without
   * moving focus. Each checkbox, dropdown, and enabled button is a keyboard
   * focus stop: Tab and Shift+Tab move through the controls, trees, and
   * framed editors of the layout, Space toggles a checkbox or presses a
   * button, Enter presses a button, and Space, Enter, or Down opens a
   * dropdown. A command run from the keyboard has the row as its focus.
   */
  export interface CompositeControls {
    readonly type: "controls";
    /** `"start"`, the default, puts the items at the start of the row and
     * its buttons at its end; `"center"` gathers them all at its center. */
    readonly align?: "start" | "center";
    /** `false` keeps the items on one line, at the top of the row: labels
     * share the width the others leave and wrap their text in it. The row
     * then never draws as a compact header. Defaults to true, which moves an
     * item that does not fit to a new line. */
    readonly wrap?: boolean;
    readonly items: readonly (CompositeControlLabel | CompositeControlIcon | CompositeCheckbox | CompositeControlButton | CompositeDropdown)[];
  }
  /** Space along its group's axis that draws nothing, such as a margin above
   * a title. It takes no focus and arrows pass over it. Its `size` defaults to
   * `{ weight: 1 }`; `"fit"` is a TypeError, and it has no key, `focused`, or
   * `title`, so it is not a member of `tabs`, and it is not in a popover or
   * zone. */
  export interface CompositeLayoutSpacer {
    readonly type: "spacer";
    readonly size?: Exclude<CompositeSize, "fit">;
  }
  export type CompositeLayout = CompositeEditor | CompositeTree | CompositeWeb | CompositeGroup | CompositeTabs | CompositeConnector | CompositeControls | CompositeLayoutSpacer;
  /** Which lines of two editors lie side by side, so scrolling one scrolls
   * the other to the same place. */
  export interface CompositeScrollLink {
    /** The `key` of the first editor member. */
    readonly first: string;
    /** The `key` of the second editor member, another one. */
    readonly second: string;
    /**
     * The regions where the two texts differ, ascending and disjoint, as
     * `diff` returns them with `old` as the first editor's lines and `new`
     * as the second's. Lines between regions match one for one; the lines of
     * a region map proportionally onto the other side's, and a region with
     * no lines on one side sits at the boundary the other's lines belong to.
     */
    readonly map: readonly { readonly first: LineRange; readonly second: LineRange }[];
  }
  export interface OpenCompositeOptions extends DocumentDestinationOptions, CompositeTab {
    /** Links the scrolling of two editor members; the first leads at the
     * start. A link naming a key that no editor member has, or the same twice,
     * is an InvalidTarget. */
    readonly scrollLink?: CompositeScrollLink;
    /** The layout, which the user cannot rearrange: a row or column holding at
     * least one editor, tree, or web view at any depth. */
    readonly layout: CompositeGroup;
    /** The buttons of a bar above the layout, in order; none shows no bar. */
    readonly toolbar?: readonly CompositeToolbarItem[];
    /** Open the view as the center pane's preview tab, replacing that pane's
     * current preview, a document's or another composite view's, in place. A
     * replaced view closes as closing its tab does. A preview becomes a
     * regular tab when pinned, double-clicked, dragged, kept with `keep`, or
     * when a document its editors show is edited. With the
     * `workbench.previewTabs` setting off, a preview request opens a regular
     * tab. */
    readonly preview?: boolean;
    /** Move focus to the opened tab. Defaults to true; false opens the tab
     * and leaves the focus where it was. */
    readonly focus?: boolean;
    /** Open the tab in the pane right of the destination's pane, splitting
     * that pane when there is none. Overrides `preview`. */
    readonly beside?: boolean;
  }
  /** An open composite view. Disposing it closes the tab, as `close` does. */
  export interface CompositeInstance extends AsyncDisposable {
    readonly target: ViewTarget;
    /**
     * Change what the tab shows; a field left out keeps its value and a
     * `null` icon or resource clears it. A `layout` replaces the old one:
     * a keyed member that shows the same thing, the same buffer or document
     * for an editor and the same embedded view for a tree,
     * keeps its view, and a group keeps its identity with its members
     * replaced the same way. Other members are new views, and views left out
     * close. The view that had focus keeps it; when it closes, the new
     * layout's initial focus takes over as on open, and a `focused` member
     * that is not that does not move focus. A `toolbar` replaces the buttons,
     * so state changes by sending the list again; `[]` removes the bar. A
     * `scrollLink` replaces the link and brings the second editor in line with
     * the first; `null` removes it. A layout
     * without a key the link names needs a new link or `null` with it.
     * @throws TypeError for invalid fields or layout; HostError with
     * InvalidTarget for a tab that was closed or a scroll link, given or kept, that
     * does not join two editors of the layout, InvalidUri, BufferClosed, DocumentNotFound,
     * DocumentUnsaved when the layout drops the final view of
     * a document with unsaved changes, OwnershipDisposed after disposal, or
     * Cancelled. A failed update changes nothing.
     */
    update(changes: Partial<Omit<CompositeTab, "icon" | "resource">> & {
      readonly icon?: IconRef | null;
      readonly resource?: string | null;
      readonly layout?: CompositeGroup;
      readonly toolbar?: readonly CompositeToolbarItem[];
      readonly scrollLink?: CompositeScrollLink | null;
    }): Promise<void>;
    /** The target of the instance's tab now, or `null` once it is closed.
     * The instance keeps working when its tab moves to another pane, where
     * `target` no longer names it.
     * @throws OwnershipDisposed after disposal. */
    currentTarget(): Promise<ViewTarget | null>;
    /** Make a preview tab regular, as Keep Tab Open does; a regular tab stays
     * as it is.
     * @throws HostError with InvalidTarget for a tab that was closed, or
     * OwnershipDisposed after disposal. */
    keep(): Promise<void>;
    /** Show the tab: it becomes its pane's active tab and takes the focus,
     * unless `focus` is false.
     * @throws HostError with InvalidTarget for a tab that was closed, or
     * OwnershipDisposed after disposal. */
    activate(options?: { readonly focus?: boolean }): Promise<void>;
    /** Close the tab as `workbench.close` does; a tab already closed resolves
     * as closed. */
    close(options?: CloseOptions): Promise<PresentationCloseOutcome>;
  }
  /** Owns a composite view kind. Disposing it closes its instances. */
  export interface CompositeRegistration extends AsyncDisposable {
    readonly id: string;
    /**
     * Open an instance as a center tab of the destination's window and focus
     * it. Instances are not restored with their window. The caller's
     * lifecycle owns the tab: it closes when the extension unloads, the
     * instance or this registration is disposed.
     * @throws TypeError for invalid options, a layout without a view, a buffer
     * that is not this package's, or a view that is not embedded; HostError with
     * BufferClosed, InvalidUri, InvalidTarget for a stale destination or a
     * view whose registration ended, OwnershipDisposed after disposal, or
     * Cancelled.
     */
    open(options: OpenCompositeOptions): Promise<CompositeInstance>;
  }
}
