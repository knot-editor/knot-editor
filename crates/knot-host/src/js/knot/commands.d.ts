declare module "knot" {
  const targetAuthority: unique symbol;
  /**
   * Host-issued capture, valid only in its originating command invocation tree.
   * Contextual methods validate both authority and the live presentation.
   * Copying this object or retaining it after invocation does not grant access.
   */
  export interface CommandTarget {
    readonly [targetAuthority]: true;
    /** Originating window identity, captured before palette/focus changes. */
    readonly window: WindowId;
    /** Live target for the same window, accepted by window-targeted operations. */
    readonly windowTarget: WindowTarget;
    /** The tab presentation the command was captured on, or null when no tab
     * was focused. It identifies that exact tab; it never follows a later
     * focus change. */
    readonly viewTarget: ViewTarget | null;
    /** The view with focus inside that tab when the command was captured: an
     * editor when `CommandContext.editor` is set, so the command acts on that
     * exact editor and never on the side that gains focus later. Null when no
     * tab was focused. */
    readonly focusedView: ViewNodeTarget | null;
    /** The views above `focusedView`, its parent first and the tab's root view
     * last; empty when the focused view is the root. A composite view's
     * package finds its instance here. */
    readonly viewChain: readonly ViewNodeTarget[];
    /** The editor view of the window's active center tab when the command
     * was captured, the one that has or last had focus there; null when that
     * tab shows no editor. A command that acts on a document can use it
     * while focus is outside the center, as in the file tree. */
    readonly activeEditor: ViewNodeTarget | null;
    /** Captured extension-addressable view, or null when none is available. */
    readonly view: ViewId | null;
    /** Stable contributed view ID, or null for non-contributed surfaces. */
    readonly tool: string | null;
  }
  /**
   * Command cancellation signal with the supported interface below.
   * No browser AbortSignal inheritance, listener options or onabort property.
   * Cancellation does not roll back committed mutations.
   */
  export interface CancellationSignal {
    /** True after cancellation has been signalled. */
    readonly aborted: boolean;
    /** Cancellation reason, undefined before cancellation. */
    readonly reason: unknown;
    /** Subscribe before cancellation; no replay for an already-aborted signal. */
    addEventListener(type: "abort", listener: (event: CancellationEvent) => void): void;
    /** Remove the same listener function previously registered. */
    removeEventListener(type: "abort", listener: (event: CancellationEvent) => void): void;
    /** Throw reason when aborted; otherwise return normally. */
    throwIfAborted(): void;
  }
  /** Event delivered to cancellation listeners. */
  export interface CancellationEvent {
    readonly type: "abort";
    readonly target: CancellationSignal;
  }
  /**
   * Context captured at command admission, preserved across awaits and children.
   * Root, inline and cross-lifecycle handlers receive equivalent target authority.
   */
  export interface CommandContext {
    /** Originating window/presentation; unrelated targets are not authorized. */
    readonly target: CommandTarget;
    /** Captured text buffer, or null for a surface without a text buffer. */
    readonly buffer: Buffer | null;
    /** Captured document editor, or null for any other surface. */
    readonly editor: Editor | null;
    /**
     * The resource the command acts on: the tab or tree row it was invoked
     * on, else the selected row of the focused tree, else the focused
     * editor's document; null when none has one, and when the command acts
     * on several rows. A row's resource is its
     * `TreeItem.resource`, and a folder that is a root of the window's
     * workspace is a `root`.
     */
    readonly resource: CommandResource | null;
    /**
     * Every resource the command acts on: that of `resource`, or of several
     * rows each one's, in display order, without the rows that have none.
     */
    readonly resources: readonly CommandResource[];
    /** Caller-supplied JSON value, defaulting to null when omitted. */
    readonly arguments: JsonValue;
    /** Cancellation of this admitted command. */
    readonly signal: CancellationSignal;
  }
  /** A resource a command acts on. */
  export interface CommandResource {
    readonly uri: string;
    readonly kind: "file" | "folder" | "root";
  }
  /**
   * Awaited handler; return values do not become command results.
   * Throws become handlerFailure; invalidArguments produces invalidArgument
   * and unavailable produces unavailable.
   */
  export type CommandHandler = (context: CommandContext) => void | Promise<void>;
  /** How a command presents itself in the command palette. */
  export interface CommandOptions {
    /** Palette title; defaults to the command name. */
    readonly title?: string;
    /** Muted text shown beside the title. */
    readonly description?: string | null;
    /** False hides the command from the palette; it stays invocable. */
    readonly palette?: boolean;
    /**
     * Search hints the palette matches beside the title, such as `revert` for
     * a command titled Discard. Never shown, and never invoke anything.
     */
    readonly keywords?: readonly string[];
    /** The icon menus show beside the command's title: a native icon name or
     * one defined with `icons.define`. */
    readonly icon?: string;
    /**
     * Terms that must all hold for the command to be available: a key
     * context name, `!name`, `view:<kind>`, `!view:<kind>`, `language:<id>`,
     * `!language:<id>`, `resource:<kind>`, or `!resource:<kind>`. A key
     * context holds when set in the application (`workbench.setKeyContext`),
     * the target's window, or its focused view (`Editor.setKeyContext`);
     * `view:<kind>` holds for the focused view's kind, `language:<id>` while
     * the focused editor's language ID is `<id>`, or, with focus on no
     * editor, `activeEditor`'s, and `resource:<kind>` while the command
     * has `CommandContext.resources` and each is a `file`, `folder`, or
     * `root`. While one is false the command is unavailable and the palette and `commands.list` omit it.
     * @throws TypeError for a term that is not a name, in `register`.
     */
    readonly when?: readonly string[];
    /** The command shows a picker, so the palette lists its row as one that
     * opens that picker in place (`PickerItem.command`). */
    readonly opens?: boolean;
  }
  /**
   * Execution status rather than a semantic result. Unavailable includes declined
   * routing and unsupported composition; invalidTarget identifies a stale capture.
   * InvalidArgument and handlerFailure include diagnostics in message.
   */
  export type CommandOutcome = Readonly<
    { kind: "completed" | "unavailable" | "invalidTarget" | "cancelled" }
    | { kind: "invalidArgument" | "handlerFailure"; message: string }
  >;
  /** A command as `commands.list` reports it. */
  export interface CommandInfo {
    readonly name: string;
    readonly title: string;
    readonly description: string | null;
    /** Search hints the title lacks; never shown. */
    readonly keywords: readonly string[];
    /** The command's icon name; null when it has none. */
    readonly icon: string | null;
    /** The key binding shown for the view given to `commands.list`, formatted
     * for display; null when it has none. */
    readonly key: string | null;
    /** Whether the command was registered with `opens`. */
    readonly opens: boolean;
  }
  /** Register handlers and compose child invocations with captured context. */
  export const commands: Readonly<{
    /**
     * Register a global command name. The palette shows its title, which
     * defaults to the name, and description, and matches the name too.
     * Valid during activation. Resolves when native ownership exists;
     * teardown races reject instead of publishing a late callable handler.
     * @throws TypeError for invalid arguments; HostError with CommandNameInUse
     * when the name is already owned, or Cancelled on teardown.
     */
    register(name: string, handler: CommandHandler, options?: CommandOptions): Promise<Disposable>;
    /**
     * Handle an existing command for one registered contribution ID. Native
     * routing binds live instances and preserves the captured presentation.
     * Resolution acknowledges registration; disposal removes its bindings.
     * @throws HostError with ViewNotFound, CommandNotFound, CommandNameInUse
     * or Cancelled; TypeError for invalid argument types.
     */
    registerForView(viewKind: string, name: string, handler: CommandHandler): Promise<Disposable>;
    /**
     * Invoke a child of the current command; arguments default to null.
     * Inherits the originating window/buffer and resolves with execution status.
     * Children may run at once (for example under `Promise.all`), and
     * cancelling the command cancels each of them; a handler already running
     * in the command's own ancestry is unavailable.
     * @throws HostError with ContextUnavailable outside a command, or Cancelled
     * for transport cancellation; TypeError for arguments that are not JSON
     * data or nest more than 128 deep.
     */
    invoke(name: string, arguments_?: JsonValue): Promise<CommandOutcome>;
    /** The commands the palette lists, by title: the ones that did not opt out
     * of the palette. Any of them can be run with `invoke`. `key` is the
     * binding shown for `view`'s kind of view, or the global one without it.
     * @throws HostError with InvalidTarget when `view` is not live. */
    list(view?: ViewTarget): Promise<readonly CommandInfo[]>;
    /** Throw an author diagnostic converted by the handler to invalidArgument. */
    invalidArguments(message: string): never;
    /** Throw to end the handler with the unavailable outcome, as a command
     * that does not apply to its target reports. */
    unavailable(): never;
  }>;
  /**
   * Optional focused view scope; omission/null means application-wide. A
   * `context` additionally requires the focused view to hold that key
   * context (see `Editor.setKeyContext`) and needs a `view`. While an editor
   * bar's field has focus, the view is "bar" and its only context is the
   * bar's ID.
   */
  export interface KeybindingOptions {
    readonly view?: string | null;
    readonly context?: string | null;
  }
  /** Command name and JSON arguments, defaulting to null when omitted. */
  export interface KeybindingCommand { readonly name: string; readonly arguments?: JsonValue; }
  /** One preset binding; a null command unbinds the key. A view scope names
   * a view kind; a binding for a kind that is not declared is skipped. A
   * context applies the binding only where the focused view has that key
   * context. */
  export interface KeymapPresetBinding {
    readonly key: string;
    readonly command: string | KeybindingCommand | null;
    readonly view?: string | null;
    readonly context?: string | null;
  }
  /** A named set of default bindings. Title defaults to the name. */
  export interface KeymapPresetDefinition {
    readonly name: string;
    readonly title?: string;
    readonly bindings: readonly KeymapPresetBinding[];
  }
  /** A preset as `getPreset` returns it, with every field present. */
  export interface KeymapPreset {
    readonly name: string;
    readonly title: string;
    readonly bindings: readonly {
      readonly key: string;
      readonly command: { readonly name: string; readonly arguments: JsonValue } | null;
      readonly view: string | null;
      readonly context: string | null;
    }[];
  }
  export interface KeymapPresetInfo { readonly name: string; readonly title: string; }
  /**
   * Key bindings and keymap presets. The selected preset supplies default
   * bindings beneath every `bind`; the `keymap.preset` setting selects it,
   * resolved when startup completes and whenever the setting changes. An
   * unregistered name selects the native `"knot"` preset.
   */
  export const keymaps: Readonly<{
    /**
     * Bind a gpui key sequence, e.g. "cmd-g", in the caller's lifecycle-owned slot.
     * Null command masks earlier bindings and leaves raw input available.
     * Every binding outranks the preset. Among the rest, the binding whose
     * scope requires the most facts of the focused view wins (view and
     * context beat view, which beats global), then the latest write, so
     * personal config overrides a package's binding from post-init, which
     * runs after packages start. Contexts resolve against the view's state
     * when the key arrives; a key nothing binds in the view's contexts falls
     * through to the remaining bindings and then to typing. Teardown
     * reveals the previous write. Keys and text typed while a key-invoked
     * extension command runs wait for it and then apply in order; the wait
     * ends early when focus leaves the view or after one second.
     * Synchronous void call: mutations commit atomically at the end of the V8 turn.
     * Invalid input fails the whole batch through its turn/startup/command result,
     * with no partial map. No separate promise or asynchronous HostError is returned.
     */
    bind(key: string, command: string | KeybindingCommand | null, options?: KeybindingOptions | null): void;
    /**
     * Remove only the caller's slot for this key/scope, revealing lower owners.
     * Same synchronous atomic turn-batch validation/completion as bind.
     * Lifecycle teardown removes its slots without requiring explicit removal.
     */
    unbind(key: string, options?: KeybindingOptions | null): void;
    /**
     * Route committed text typed in a matching editor to `command` instead
     * of inserting it, with `{ text }` as the command's arguments, where
     * `text` is what the editor would have inserted after keyboard layout
     * and IME. Keys bound in the same scope still win, because text arrives
     * only for keys nothing binds. Null masks a lower text binding so the
     * view types natively. Text bindings resolve by the same scope rule as
     * `bind`; a composition's preedit is not shown where one applies.
     * Same synchronous atomic turn batch as bind; teardown removes it.
     */
    bindText(command: string | null, options?: KeybindingOptions | null): void;
    /** Remove only the caller's text binding for this scope. */
    unbindText(options?: KeybindingOptions | null): void;
    /** Register a lifecycle-owned preset. The latest registration of a name
     * wins and teardown reveals the previous one. A derived preset spreads
     * `getPreset`'s bindings. Registering the selected name takes effect at
     * the next selection change.
     * @throws TypeError for invalid fields or key sequences, or the reserved
     * name "knot"; HostError with Cancelled. */
    registerPreset(definition: KeymapPresetDefinition): Promise<Disposable>;
    /** The preset `name` selects, including the native "knot" preset for
     * the current platform; null when no preset has that name. */
    getPreset(name: string): Promise<KeymapPreset | null>;
    /** "knot" and every registered preset, sorted by name. */
    listPresets(): Promise<readonly KeymapPresetInfo[]>;
  }>;
}
