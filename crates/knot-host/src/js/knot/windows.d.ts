declare module "knot" {
  const windowIdentity: unique symbol;
  /** Opaque live window identity. Do not fabricate, serialize or persist it. */
  export type WindowId = string & { readonly [windowIdentity]: true };
  const liveWindowIdentity: unique symbol;
  const livePaneIdentity: unique symbol;
  const presentationIdentity: unique symbol;
  const viewNodeIdentity: unique symbol;
  const rootIdentity: unique symbol;
  /** Root identity retained while its normalized URI remains installed. */
  export type RootId = string & { readonly [rootIdentity]: true };
  /** Discoverable live targets have no command invocation authority.
   * Do not fabricate, copy, serialize or persist target objects. */
  export interface WindowTarget { readonly [liveWindowIdentity]: true; }
  export interface PaneTarget {
    readonly [livePaneIdentity]: true;
    readonly window: WindowTarget;
  }
  /** Exact tab presentation, the same object while the tab moves between the
   * panes of its window; `windows.findView` gives its pane. Replacement,
   * transfer to another window, or closure invalidates this target; it cannot
   * select a replacement presentation. */
  export interface ViewTarget {
    readonly [presentationIdentity]: true;
    readonly window: WindowTarget;
  }
  /** Exact view inside a tab: the tab's root view or any view nested in it.
   * Closure of the view or its tab invalidates this target. */
  export interface ViewNodeTarget {
    readonly [viewNodeIdentity]: true;
    readonly window: WindowTarget;
  }
  /** One view of a tab's view tree. */
  export interface ViewNodeInfo {
    readonly target: ViewNodeTarget;
    /** `editor`, `terminal`, `tree`, `web`, `composite`, `popover`, or `zone`. */
    readonly kind: "editor" | "terminal" | "tree" | "web" | "composite" | "popover" | "zone";
    /** The views this one contains, in layout order; empty for a leaf. An
     * editor's children are the popovers floating over it and the zones in
     * it, whose own children are their layouts' members. */
    readonly children: readonly ViewNodeInfo[];
    /** An editor's document; null for a buffer outside document identity and
     * for other views. */
    readonly document: DocumentId | null;
    /** An editor's buffer, otherwise null. */
    readonly buffer: Buffer | null;
    /** An editor's language ID, otherwise null. */
    readonly language: string | null;
    /** Whether an editor refuses edits, otherwise null. */
    readonly readOnly: boolean | null;
  }
  export interface PresentationInfo {
    readonly target: ViewTarget;
    readonly kind: "document" | "terminal" | "composite" | "tool";
    /** The tab's root view and, beneath it, the views it contains. A composite
     * view lists its views in layout order. */
    readonly root: ViewNodeInfo;
    readonly document: DocumentId | null;
    readonly buffer: Buffer | null;
    /** Stable contribution ID for a tool presentation, otherwise null. */
    readonly tool: string | null;
    /** A terminal's current directory as a file URI, otherwise null. */
    readonly directory: string | null;
  }
  export interface PaneInfo {
    readonly target: PaneTarget;
    readonly tabs: readonly PresentationInfo[];
    readonly selected: ViewTarget;
  }
  export interface WorkspaceRoot { readonly id: RootId; readonly uri: string; }
  export interface WorkspaceInfo {
    readonly window: WindowTarget;
    readonly roots: readonly WorkspaceRoot[];
    readonly generation: number;
  }
  export interface WindowInfo {
    readonly target: WindowTarget;
    readonly panes: readonly PaneInfo[];
    /** Actual focused tab surface; null for focus outside tabs. */
    readonly currentTarget: ViewTarget | null;
    /** The editor tab a status display describes: the focused editor, else the
     * last focused editor while its tab is shown; null while a terminal has
     * focus or before any editor was. */
    readonly statusTarget: ViewTarget | null;
    /** The focused leaf view of the focused tab, such as the editor in a
     * composite view that has focus; null for focus outside tabs. */
    readonly focusedView: ViewNodeTarget | null;
    /** The editor view a status display describes, at any depth: the focused
     * editor view, else the last focused one while its tab is shown; null
     * while a terminal has focus or before any editor was. */
    readonly statusView: ViewNodeTarget | null;
    /** The views of the window's modal while one is open (see
     * `workbench.openModal`); null otherwise. While a modal has focus,
     * `focusedView` is its focused view. */
    readonly modal: ViewNodeInfo | null;
    readonly workspace: WorkspaceInfo;
  }
  /** Where a view sits in a window: the view itself, the views above it, and
   * its tab and pane. */
  export interface ViewNodeLocation {
    readonly view: ViewNodeInfo;
    /** The views containing `view`, its parent first and the tab's root last;
     * empty for a root. */
    readonly parents: readonly ViewNodeInfo[];
    readonly tab: PresentationInfo;
    readonly pane: PaneInfo;
  }
  /** Only application windows; diagnostic and startup-error windows are excluded.
   * get returns null after closure; fabricated/command targets reject InvalidTarget. */
  export const windows: Readonly<{
    list(): Promise<readonly WindowInfo[]>;
    get(target: WindowTarget): Promise<WindowInfo | null>;
    /** Finds a view in a window's information, whatever its depth: a
     * `ViewNodeTarget` from the window or a tab's `ViewTarget`, which
     * locates the tab's root view. Reads `window` only, so the result is as
     * current as it is; null when the window shows no such view, including a
     * target of another window. */
    findView(window: WindowInfo, target: ViewNodeTarget | ViewTarget): ViewNodeLocation | null;
    /** Opens a focused blank window, as New Blank Window does, then applies the
     * roots like workspaces.replaceRoots. When the roots are rejected the window
     * is closed again.
     * @throws HostError with ResourceNotFound, ResourceWrongKind, InvalidUri,
     * ProviderFailure, InvalidTarget, or Cancelled. */
    open(options?: OpenWindowOptions): Promise<WindowInfo>;
    /** Activates the window and focuses its active tab.
     * @throws HostError with InvalidTarget for a closed window, or Cancelled. */
    focus(target: WindowTarget): Promise<void>;
    /** Sets the text the window's title starts with, or clears it with null.
     * The window titles itself `<text> — <active tab>`, or just one part when
     * the other is missing. The title is cleared when the package unloads;
     * when several packages set one, the latest wins.
     * @throws HostError with InvalidTarget for a closed window, or Cancelled. */
    setTitle(text: string | null, scope: { readonly window: WindowTarget }): Promise<void>;
    /** Tints the window's toolbar with the theme color key, or clears the tint
     * with null, so windows of different projects look different. It is
     * cleared when the package unloads; with several packages the latest wins.
     * @throws HostError with InvalidTarget for a closed window, or Cancelled. */
    setAccent(color: string | null, scope: { readonly window: WindowTarget }): Promise<void>;
  }>;
  export interface OpenWindowOptions {
    /** Ordered roots for the new window; omission or an empty list opens it
     * without roots. */
    readonly roots?: readonly string[];
  }
  /** Window-owned ordered roots; empty roots are valid. Closed windows return null. */
  export interface WorkspaceDestinationOptions {
    /** Omission captures the command's window or the active window at admission. */
    readonly target?: WindowTarget;
  }
  /** The folder configuration (`.knot/init.js` of a workspace root) running
   * this code. */
  export const folderConfig: Readonly<{
    /** The workspace root's URI when this code is a folder configuration,
     * else null. What a folder configuration registers applies only to windows
     * holding that root and to files under it, except themes, icons, keymap
     * presets, setting definitions, observers and package-contract providers,
     * which are global. */
    root(): Promise<string | null>;
  }>;

  export const workspaces: Readonly<{
    get(target: WindowTarget): Promise<WorkspaceInfo | null>;
    /** Validates an existing directory and replaces this window's roots. Missing
     * roots reject ResourceNotFound, files reject ResourceWrongKind. */
    openFolder(uri: string, options?: WorkspaceDestinationOptions): Promise<WorkspaceInfo>;
    /** Validates an ordered list of directory URIs before committing roots and
     * tree together. Duplicates after normalization keep their first position;
     * nested and overlapping roots are allowed. Empty roots clear; retained
     * normalized roots keep their IDs, so adding, removing, and reordering are
     * replacements of the whole list. Documents remain open. A newer Open/root
     * request or root generation invalidates pending work. */
    replaceRoots(roots: readonly string[], options?: WorkspaceDestinationOptions): Promise<WorkspaceInfo>;
    /** Presents the native directory prompt and resolves a normalized, existing
     * directory URI, or dismissal. The selected path is normalized through the
     * registered providers, so a missing directory rejects ResourceNotFound and
     * a file rejects ResourceWrongKind. Omission captures the command's window or
     * active window at admission.
     * @throws HostError with OperationInProgress when another extension
     * interaction owns the window, InvalidTarget, ContextUnavailable, Cancelled,
     * InvalidUri, ResourceNotFound, ResourceWrongKind, or ProviderFailure. */
    pickFolder(options?: WorkspaceDestinationOptions): Promise<FolderPickerResult>;
    /** Whether the user trusts the folder: its own decision, or the nearest
     * decided ancestor's. Undecided and denied folders are not trusted. Trust
     * is consent that packages honor, not a sandbox. Changes arrive as the
     * trustChanged workbench event.
     * @throws HostError with InvalidUri or ProviderFailure. */
    isTrusted(uri: string): Promise<boolean>;
    /** Asks whether the folder is trusted with the native prompt Knot shows
     * for an undecided workspace root, and resolves whether it is trusted once
     * answered. A folder with a decision, its own or an ancestor's, resolves
     * without prompting. Concurrent requests for one folder share one prompt;
     * closing its window resolves false without a decision. Omission captures
     * the command's window or the active window at admission.
     * @throws HostError with ContextUnavailable, InvalidTarget, Cancelled,
     * InvalidUri, ResourceNotFound, or ProviderFailure. */
    requestTrust(uri: string, options?: WorkspaceDestinationOptions): Promise<boolean>;
  }>;

  export interface ApplicationSnapshot {
    readonly documents: readonly DocumentInfo[];
    readonly windows: readonly WindowInfo[];
    readonly activeWindow: WindowTarget | null;
    readonly activeTarget: ViewTarget | null;
    /** The notice history, oldest first. */
    readonly notifications: readonly Notice[];
    /** True once startup has committed its restored windows and launch
     * requests. Extensions activate before any window exists; wait for the
     * launched event before reconciling state against startup windows. */
    readonly launched: boolean;
  }
  export type ApplicationChange =
    | { readonly type: "documentOpened" | "documentChanged"; readonly document: DocumentInfo }
    /** The document's file changed, as Save As and a rename do; `from` is the
     * URI it had, null for an untitled document. Follows a `documentChanged`. */
    | { readonly type: "documentMoved"; readonly document: DocumentInfo; readonly from: string | null }
    | { readonly type: "documentClosed"; readonly document: DocumentId }
    | { readonly type: "windowOpened" | "presentationsChanged"; readonly window: WindowInfo }
    | { readonly type: "windowClosed"; readonly window: WindowTarget }
    | { readonly type: "workspaceChanged"; readonly workspace: WorkspaceInfo }
    | { readonly type: "activeTargetChanged"; readonly activeWindow: WindowTarget | null; readonly activeTarget: ViewTarget | null }
    /** The window's captured layout changed: cursor, selection, scroll, focused
     * pane, dock size, window bounds, or structure. Reported about a second
     * after changes settle; structural changes also report presentationsChanged. */
    | { readonly type: "viewStateChanged"; readonly window: WindowTarget }
    /** A notice was added, read, dismissed, or cleared; carries the whole history. */
    | { readonly type: "notificationsChanged"; readonly notifications: readonly Notice[] }
    /** Sent once, when launched becomes true. */
    | { readonly type: "launched" }
    /** A folder trust decision was made, changed, or forgotten; read
     * workspaces.isTrusted again. */
    | { readonly type: "trustChanged" };
  export type ApplicationEvent = ApplicationChange & { readonly sequence: number };
  export interface WorkbenchObservation extends Disposable {
    readonly snapshot: ApplicationSnapshot;
    readonly watermark: number;
  }

  export type PresentationCloseOutcome = Readonly<{ kind: "closed" | "cancelled" }>;
  export interface CloseOptions {
    /** Close a dirty final view without the Save prompt, discarding its
     * changes. Defaults to false. */
    readonly discard?: boolean;
  }
  /** One document reference of a session window. A live document matching
   * `document` or `uri` is always presented and any capture is ignored; else
   * the capture is restored, else the file is opened. */
  export interface SessionEntry {
    readonly uri?: string | null;
    readonly document?: DocumentId | null;
    /** A capture retained by this owner. */
    readonly capture?: CaptureId | null;
  }
  /** A document presented in a released window. */
  export interface SuspendedDocument {
    readonly document: DocumentId;
    /** Required when the document is dirty or a non-empty untitled document
     * and its final view is removed; it must be retained at the document's
     * current revision. */
    readonly capture: CaptureId | null;
  }
  /** Each tab kind records only what recreates it in the same position. A
   * terminal tab records its shell's working directory as a file URI and
   * restores as a fresh shell started there, or in the window's default
   * directory when it no longer exists; no process or content survives.
   * A document tab records its document's explicit language, if any;
   * restoration applies it unless the live document already has an explicit
   * language. */
  export type LayoutTab =
    | Readonly<{ kind: "document"; document: DocumentId | null; uri: string | null; view: EditorViewState; language?: string }>
    | Readonly<{ kind: "terminal"; directory?: string }>;
  export type LayoutNode =
    | Readonly<{ kind: "pane"; selected: number; tabs: readonly LayoutTab[] }>
    | Readonly<{
        kind: "split";
        direction: "horizontal" | "vertical";
        /** The fraction of the split's extent given to `first`. */
        ratio: number;
        first: LayoutNode;
        second: LayoutNode;
      }>;
  /** Logical bounds, presentation state, and the display UUID. */
  export type WindowGeometry = Readonly<{
    x: number;
    y: number;
    width: number;
    height: number;
    state: "windowed" | "maximized" | "fullscreen";
    display: string | null;
  }>;
  /** Versioned, JSON-compatible window layout from workbench.captureLayout.
   * Store it verbatim; it holds no live handles and is assignable to JsonValue. */
  export type WindowLayout = Readonly<{
    version: 3;
    geometry: WindowGeometry | null;
    /** The document center's split tree; documents and terminals restore
     * here and in container tool windows. */
    center: LayoutNode | null;
    /** The tool windows, by slot order. */
    tools: readonly LayoutTool[];
    /** Index of the focused pane among the center's panes and the container
     * tool windows' panes, in layout order. */
    focused: number | null;
  }>;
  /** One tool window: where it docks, whether it shows and has a stripe
   * button, its size and its share of its side when both slots show, and a
   * container's split tree of terminals. A hidden tool window keeps its
   * arrangement. */
  export type LayoutTool = Readonly<{
    tool: string;
    slot: ViewLocation;
    shown: boolean;
    sidebar: boolean;
    size: number;
    share: number;
    root: LayoutNode | null;
  }>;
  export interface SessionWindow {
    /** Ordered directory roots, validated and deduplicated as in
     * workspaces.replaceRoots. */
    readonly roots: readonly string[];
    readonly entries: readonly SessionEntry[];
    /** Index of the entry whose tab is selected when no layout applies. */
    readonly selected?: number | null;
    /** A captured layout. Each document tab resolves to the entry with the
     * same document, else the same URI; unmatched document tabs, unregistered
     * tools, and repeated documents in a pane are pruned, then empty panes and
     * one-child splits collapse. Entries the layout does not place open in the
     * normal group, and tools it does not name are hidden. An unsupported
     * version or shape is ignored. Geometry is fitted to connected displays. */
    readonly layout?: WindowLayout | JsonValue | null;
  }
  export interface ReplaceWindowsOptions {
    /** Every document presented in the released windows, exactly. */
    readonly suspend: readonly SuspendedDocument[];
    /** Destination windows in order; each one is created. */
    readonly windows: readonly SessionWindow[];
    /** Windows leaving the session. They close as any window does, stopping
     * their terminals. */
    readonly release?: readonly WindowTarget[];
    /** Index of the destination window that receives focus. */
    readonly focus?: number | null;
  }
  /** How one entry resolved. "live" presented an existing document; "missing"
   * means a clean file or untitled document no longer exists; "failed" entries
   * were skipped with a host error code while the rest committed. */
  export type SessionEntryOutcome = Readonly<
    | { kind: "live" | "opened"; document: DocumentId }
    | { kind: "restored"; document: DocumentId; resource: "untitled" | "unchanged" | "missing" | "changed" }
    | { kind: "missing" }
    | { kind: "failed"; code: HostErrorCode; message: string }>;
  export interface ReplaceWindowsResult {
    /** Created windows in destination order. layout is null without a layout
     * and "ignored" for an unsupported version or shape. */
    readonly windows: readonly Readonly<{ window: WindowTarget; entries: readonly SessionEntryOutcome[];
      layout: "applied" | "ignored" | null }>[];
    /** True when every restored dirty document was durably protected by
     * automatic recovery before resolution, so its captures may be released. */
    readonly protected: boolean;
  }
  /** Contributed view registration, captured selection, and clipboard access. */
  export const workbench: Readonly<{
    /** Atomically register and capture current metadata plus sequence watermark.
     * Later committed changes arrive as asynchronous FIFO listener roots after the
     * observing root finishes. Queries may already see newer state. Exceptions are
     * isolated; disposal/unload prevents queued author callbacks. Awaiting another
     * host request or self-disposal from a listener is supported. No replay/retries.
     * Valid during activation before windows exist; operations do not await listeners.
     */
    observe(listener: (event: ApplicationEvent) => void | Promise<void>): Promise<WorkbenchObservation>;
    /** Closes this exact native tab through protected closure. Dirty final views
     * offer Save / Don't Save / Cancel. Cancel returns { kind: "cancelled" };
     * a committed close returns { kind: "closed" } without awaiting observers.
     * Other presentations keep a shared document live. Replaced/transferred/closed
     * targets reject InvalidTarget; concurrent closure rejects OperationInProgress;
     * save failures reject PersistenceFailed and leave the presentation intact.
     * Caller cancellation/unload before closure commits prevents the close; an
     * accepted save may already have persisted content and cannot be rolled back.
     * With `discard`, a dirty final view closes without asking and its changes
     * are discarded; an edit after the call keeps it open and rejects
     * InvalidTarget, and unsaved-document recovery keeps the text until the
     * close commits.
     * @throws TypeError for invalid options. */
    close(target: ViewTarget, options?: CloseOptions): Promise<PresentationCloseOutcome>;
    /**
     * Register a composite view kind: a center tab whose views the package
     * lays out and the user cannot rearrange. The ID is unique across
     * packages.
     * @throws HostError with ViewIdInUse, InvalidViewId or Cancelled; TypeError
     * for an invalid contribution.
     */
    registerComposite(contribution: CompositeContribution): Promise<CompositeRegistration>;
    /** A long-lived editor for the editor view `target` names, at any depth of
     * a tab's view tree; targets come from observation. @throws HostError with
     * InvalidTarget for a target that is not a live editor view, a tab target
     * included, or Cancelled. */
    editor(target: ViewNodeTarget): Promise<EditorHandle>;
    /** Close a set of windows and open their replacements in one foreground
     * commit, without prompts: final-view text must already be retained.
     * Resources and captures are read before the commit; a commit then
     * revalidates the released windows, the suspended documents, and each
     * retained revision, so observers see only the committed result. Every
     * destination window is created with its layout and geometry before the
     * released windows close. Restoration never changes the fresh-window tool
     * default. Rejection changes nothing.
     * @throws HostError with OperationInProgress during closure or another
     * replacement, SessionConflict when an edit, tab, or document changed after
     * the caller's capture, InvalidTarget, Cancelled (caller cancellation or
     * unload before the commit), InvalidUri, or the
     * workspaces.openFolder resource codes for a destination root. */
    replaceWindows(options: ReplaceWindowsOptions): Promise<ReplaceWindowsResult>;
    /** Capture a window's layout for a later replaceWindows.
     * @throws HostError with InvalidTarget for a closed window, or Cancelled. */
    captureLayout(window: WindowTarget): Promise<WindowLayout>;
    /**
     * Register a lifecycle-owned native view, even before windows exist. The
     * contribution ID is the native view kind and command/keybinding scope.
     * Every window receives at most one live instance. Resolution
     * acknowledges native ownership; teardown racing registration rejects
     * instead of publishing a late callable object. `show`, `hide`, `focus`,
     * `toggle`, and `setBadge` do nothing for an `emptyCenter` view.
     * @throws HostError with ViewIdInUse, EmptyCenterInUse while another
     * view has the `emptyCenter` placement, or Cancelled; TypeError for
     * invalid fields, a missing getChildren method, or an `emptyCenter`
     * placement on content other than a layout.
     */
    registerView(contribution: ViewContribution): Promise<ViewRegistration>;
    /** The document whose tab in `window` most recently had focus, or null
     * when none did. A focused terminal leaves the last editor's document
     * here. */
    lastFocusedDocument(window: WindowTarget): Promise<DocumentInfo | null>;
    /**
     * Present a searchable single-selection picker with a native text field and
     * local fuzzy matching. Resolution is a typed selection or dismissal.
     * @throws TypeError for invalid options; HostError with OperationInProgress
     * when another extension interaction owns the window, InvalidTarget for a
     * stale target, ContextUnavailable without a target or command capture, or
     * Cancelled on window closure, unload or caller cancellation.
     */
    showPicker(options: PickerOptions): Promise<PickerResult>;
    /**
     * Present a single-line text field with a title and optional initial text.
     * Accepting returns the current text; Escape returns dismissal.
     * @throws TypeError for invalid options; HostError with the same set as
     * showPicker.
     */
    showInput(options: InputOptions): Promise<InputResult>;
    /**
     * Present the native confirmation prompt. The cancel button and window
     * closure map to dismissal.
     * @throws TypeError for invalid options; HostError with the same set as
     * showPicker.
     */
    showConfirmation(options: ConfirmationOptions): Promise<ConfirmationResult>;
    /**
     * Raise a notice: a popup card in the target window, or every window, and
     * an entry in the notification history. Resolves with the notice's ID once
     * it is recorded, without waiting for the user. A `target` that is not a
     * live window rejects InvalidTarget. Notices outlive the package that
     * raised them.
     * @throws TypeError for invalid options; HostError with InvalidTarget or
     * Cancelled.
     */
    showNotice(options: NoticeOptions): Promise<number>;
    /**
     * Show a short message about a command's outcome in the target window, or
     * the active one, where `messages.placement` says. It replaces the
     * window's current message, hides after `messages.timeout`, and leaves no
     * notice in the history. A `target` that is not a live window rejects
     * InvalidTarget.
     * @throws TypeError for invalid arguments; HostError with InvalidTarget
     * or Cancelled.
     */
    showMessage(text: string, options?: TransientTargetOptions): Promise<void>;
    /** Mark notices read, which closes their popups. Unknown IDs are ignored. */
    markNotificationsRead(ids: readonly number[]): Promise<void>;
    /** Remove a notice from the history. An unknown ID is ignored. */
    dismissNotification(id: number): Promise<void>;
    /** Empty the notice history. */
    clearNotifications(): Promise<void>;
    /**
     * Add an item to the status bar of every window. The latest
     * registration of an ID defines the item and disposing it reveals the
     * previous one. The `statusBar.hiddenItems` setting hides an ID without
     * stopping its registrant, and teardown removes the item.
     * @throws TypeError for invalid options; HostError with Cancelled.
     */
    registerStatusItem(id: string, options: StatusItemOptions): Promise<StatusItem>;
    /**
     * The ID of the selected row of the tree view an admitted view-scoped
     * command handler runs in; no selection is null. Omission uses its current
     * capture; explicit target must be authorized for that invocation.
     * @throws HostError with ContextUnavailable outside a command, InvalidTarget
     * for invalid captures, UnsupportedOperation for a view that is not a tree,
     * or Cancelled after cancellation.
     */
    selectedTreeItem(target?: CommandTarget): Promise<string | null>;
    /**
     * Write application clipboard text without a window/selection requirement.
     * Valid during activation and callbacks. Resolution acknowledges the native
     * clipboard write. TypeError for nontext; HostError on cancellation/teardown.
     */
    writeClipboardText(text: string): Promise<void>;
    /**
     * Set or clear a named key context for the whole application, or for
     * `window` alone, which commands' `when` conditions require. It belongs
     * to the caller's lifecycle: other lifecycles' contexts of the same name
     * are independent, and teardown clears it.
     * @throws HostError with InvalidTarget for a closed window; TypeError for
     * an empty name or a non-boolean `active`.
     */
    setKeyContext(name: string, active: boolean, window?: WindowTarget): Promise<void>;
    /**
     * Show a modal over `window`: a native dialog (a sheet on macOS, a
     * dialog its window owns elsewhere) that blocks the window while it is
     * open. It belongs to the caller's lifecycle and closes when that ends.
     * A window holds one modal, and a modal opens only on the main window.
     * @throws HostError with OperationInProgress when the window has a modal,
     * and InvalidTarget for a closed window or a window that is not the main
     * one; TypeError for invalid options.
     */
    openModal(window: WindowTarget, modal: ModalContent): Promise<Modal>;
    /**
     * Open an `http:`, `https:`, or `mailto:` URL in the system browser or
     * mail client.
     * @throws TypeError for any other URL or a nontext value.
     */
    openExternal(url: string): Promise<void>;
    /**
     * Read the application clipboard's text, or null when it holds none.
     * Like the write, it needs no window or selection and is valid during
     * activation and callbacks.
     * @throws HostError on cancellation or teardown.
     */
    readClipboardText(): Promise<string | null>;
  }>;
}
