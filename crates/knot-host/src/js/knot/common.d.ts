declare module "knot" {
  /**
   * JSON-compatible data: finite numbers, dense arrays and plain string-keyed
   * records recursively. Cycles, undefined, functions, symbols, bigint,
   * nonplain objects and custom toJSON conversion are rejected.
   */
  export type JsonValue = null | boolean | number | string | readonly JsonValue[]
    | { readonly [key: string]: JsonValue };

  /** Stable host failure codes; names, messages and stacks are diagnostics.
   * Checked against native handler descriptors and common transport failures. */
  export type HostErrorCode = "ContextUnavailable" | "InvalidTarget" | "OwnershipDisposed"
    | "Cancelled" | "UnsupportedOperation" | "BufferClosed" | "BufferReadOnly"
    | "InvalidRange" | "InvalidEditBatch" | "RevisionConflict" | "ContributionSetNotFound"
    | "ViewNotFound" | "ViewIdInUse" | "InvalidViewId" | "EmptyCenterInUse"
    | "ViewRegistrationNotFound" | "ContentKindMismatch" | "TreeItemNotFound"
    | "ProviderRegistrationNotFound"
    | "ContractNotFound" | "PackageNotInstalled" | "ContractViolation" | "PersistKeyInUse"
    | "CommandNameInUse" | "CommandNotFound"
    | "InvalidUri" | "DocumentNotFound" | "DocumentUnsaved" | "OperationInProgress" | "PersistenceFailed" | "ResourceNotFound" | "ResourceWrongKind" | "ResourceAlreadyExists" | "InvalidUtf8" | "ProviderFailure" | "StorageUnavailable"
    | "CaptureNotFound" | "RecoveryUnavailable" | "SessionConflict"
    | "UnknownGrammar" | "InvalidQuery" | "InvalidGlob" | "LanguageRegistrationNotFound"
    | "DuplicateSetting" | "SettingTypeMismatch" | "UndefinedSetting" | "InvalidSettingPath"
    | "UnknownCapture" | "DuplicateColor" | "ThemeRegistrationNotFound"
    | "DuplicateIcon" | "IconRegistrationNotFound"
    | "StatusItemRegistrationNotFound" | "DecorationSourceNotFound" | "MenuItemRegistrationNotFound"
    | "BarNotFound"
    | "KeymapPresetRegistrationNotFound"
    | "WebViewClosed" | "WebViewInUse"
    | "EntitlementNotDeclared" | "ProgramNotFound" | "WorkingDirectoryNotFound"
    | "ProcessFailed" | "ProcessInputClosed";
  /**
   * Native operation failure. Narrow a caught Error by name === "KnotHostError"
   * and its string code property, then dispatch on code. No error constructor
   * is exported. Author-side TypeError/RangeError are separate errors.
   */
  export interface HostError extends Error {
    readonly name: "KnotHostError";
    /** Stable category for handling a failure independently of its message. */
    readonly code: HostErrorCode;
    /** Optional handler-specific JSON diagnostics; may be null. Narrow fields
     * before inspecting them. Use code for categories; message is diagnostic. */
    readonly details?: JsonValue;
  }
  /** The `code` of a caught error, or undefined when it has none or the value
   * is not an error. */
  export function errorCode(error: unknown): HostErrorCode | (string & {}) | undefined;
  /**
   * Whether an error says that what a call acted on went away meanwhile: its
   * window, view, or buffer closed, its package unloaded, or the call was
   * cancelled. Background work that follows a view can end quietly on one.
   * The codes are InvalidTarget, ViewNotFound, BufferClosed, OwnershipDisposed,
   * and Cancelled.
   */
  export function isGone(error: unknown): boolean;
  /**
   * A lifecycle-owned registration, subscription or contribution set; native IDs
   * are hidden and must not be persisted. Unload/failed activation/shutdown release
   * ownership independently of extension awaits or final JavaScript callbacks.
   *
   * Release it with `await handle[Symbol.asyncDispose]()`, or bind it with
   * `await using handle = await ...` to release it when the scope exits. If the
   * release fails at scope exit, the failure is thrown after the body; when the
   * body threw too, both arrive as a `SuppressedError` whose `error` is the
   * release failure and `suppressed` the body error.
   */
  export interface Disposable extends AsyncDisposable {
    /**
     * Mark inactive immediately and release native ownership.
     * Resolution acknowledges release, not completion of an executing callback;
     * awaiting disposal from that callback is safe. No new callback is admitted.
     * Repeated/concurrent calls share one promise and perform no second mutation.
     * Failure is retained for repeated calls; the object stays inactive and
     * lifecycle teardown releases any remaining ownership. No automatic retry.
     * Pending provider work is cancelled; an already-running callback may finish
     * or be cancelled under its own callback contract.
     *
     * @throws HostError for cancellation or stale native ownership. Command,
     * tree, completion and language registrations use their resource-specific
     * not-found codes; disposing a subscription the host already released
     * succeeds. Contribution cleanup
     * can fail with BufferClosed; an absent contribution set is already released.
     */
    [Symbol.asyncDispose](): Promise<void>;
  }
  /** The operating system Knot runs on, for platform-specific configuration. */
  export const platform: "macos" | "windows" | "linux";
  /** The user's home directory as a normalized `file:` URI, in the same form
   * document and resource URIs use, so plain string comparison applies; null
   * when no home directory is known. */
  export const homeUri: string | null;
}
