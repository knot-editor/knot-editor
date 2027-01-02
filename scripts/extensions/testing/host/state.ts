// Everything the fake host holds, and what its domains share.
import type * as Knot from "knot";
import { NATIVE_SETTINGS } from "./native.js";

type HostErrorCode = Knot.HostErrorCode;

/** Every value the "knot" module exports, without its private identity brands. */
export type KnotApi = {
  [K in keyof typeof Knot as (typeof Knot)[K] extends symbol ? never : K]: (typeof Knot)[K];
};

export type FakeDocument = {
  id: Knot.DocumentId;
  title: string;
  kind: Knot.DocumentInfo["kind"];
  resourceUri: string | null;
  dirty: boolean;
  revision: number;
  /** The text it was given; the fake edits none. */
  text: string;
  language: string;
};

export type FakeTab = {
  target: Knot.ViewTarget;
  document: Knot.DocumentId;
  /** For a composite view's tab, the target of its root; its editor shows
   * the extension buffer `document` names. */
  composite?: Knot.ViewNodeTarget;
};

/** A `bind` or `bindText` call; text bindings have a null key. */
export type FakeBinding = {
  key: string | null;
  command: string | Knot.KeybindingCommand | null;
  view: string | null;
  context: string | null;
};

export type FakeWindow = {
  target: Knot.WindowTarget;
  pane: Knot.PaneTarget;
  roots: Knot.WorkspaceRoot[];
  generation: number;
  tabs: FakeTab[];
  selected: number;
};

export type FakeView = {
  contribution: Knot.ViewContribution;
  visible: boolean;
  /** The dot on the tool's stripe button. */
  badge: "info" | "warning" | "error" | null;
  /** The toolbar actions of a tree view, as last set. */
  actions: readonly Knot.TreeAction[];
  invalidations: number;
  /** The invalidated parents (null for the root), oldest first. */
  invalidated: { parent: string | null; window: Knot.WindowTarget | undefined; key?: string }[];
  /** The ID paths passed to `reveal`, oldest first. */
  reveals: (readonly string[])[];
  selectionListeners: Set<(selection: Knot.TreeSelectionChange) => void | Promise<void>>;
  /** The `onDidChangeShown` listeners, each with the windows it was last told show the view. */
  shownListeners: Map<(change: Knot.ViewShown) => void | Promise<void>, Set<Knot.WindowTarget>>;
  /** The windows that differ from `visible`, by `showViewIn`. */
  shownIn: Map<Knot.WindowTarget, boolean>;
  /** The layout members `focus` asked for, `null` for the view itself. */
  focuses: (string | null)[];
  /** What a layout view shows, from its `update`s without a window: the layout
   * and toolbar last given. */
  layout: Knot.CompositeGroup | null;
  toolbar: readonly Knot.CompositeToolbarItem[];
  /** Every `update` of a layout view, oldest first. */
  updates: { layout?: Knot.CompositeGroup; toolbar?: readonly Knot.CompositeToolbarItem[]; window: Knot.WindowTarget | undefined }[];
};

/** A scripted picker result; `path` defaults to empty, the top level. */
type PickerAnswer = Knot.PickerResult extends infer Result
  ? Result extends { path: readonly string[] }
    ? Omit<Result, "path"> & { path?: readonly string[] }
    : Result
  : never;

export type Answers = {
  showPicker: PickerAnswer;
  showInput: Knot.InputResult;
  showConfirmation: Knot.ConfirmationResult;
  pickFolder: Knot.FolderPickerResult;
  editLabel: Knot.InputResult;
  editNewItem: Knot.InputResult;
};

export type Prompt = { kind: keyof Answers; options: unknown };

type Handler = Knot.CommandHandler;

/** Everything the fake host holds. `reset()` replaces it. */
function emptyState() {
  return {
    nextId: 1,
    records: new Map<string, string>(),
    documents: new Map<Knot.DocumentId, FakeDocument>(),
    /** The text of each extension buffer, which `documents` does not list. */
    bufferDocuments: new Map<Knot.DocumentId, FakeDocument>(),
    windows: [] as FakeWindow[],
    focused: null as Knot.WindowTarget | null,
    /** The title prefix each window was given. */
    windowTitles: new Map<Knot.WindowTarget, string>(),
    /** The accent color key each window was given. */
    windowAccents: new Map<Knot.WindowTarget, string>(),
    /** The folders the fake user trusts, with everything below them. */
    trustedFolders: new Set<string>(),
    /** The folders packages asked to trust, with the window each named. */
    trustRequests: [] as { uri: string; target: Knot.WindowTarget | undefined }[],
    captures: new Map<Knot.CaptureId, Knot.RetainedCapture & { text: string }>(),
    views: new Map<string, FakeView>(),
    commands: new Map<string, Handler>(),
    commandOptions: new Map<string, Knot.CommandOptions>(),
    /** The key shown for a command by `commands.list`, keyed `view:name` for a listing of a view and `:name` otherwise. */
    commandKeys: new Map<string, string>(),
    viewCommands: new Map<string, Handler>(),
    listeners: [] as ((event: Knot.ApplicationEvent) => void | Promise<void>)[],
    sequence: 0,
    launched: false,
    answers: new Map<keyof Answers, unknown[]>(),
    prompts: [] as Prompt[],
    pickerHighlights: [] as (string | null)[],
    pickerCommandRows: [] as string[],
    pickerQueries: [] as ({ query: string } | { tab: string })[],
    pickerRows: [] as (readonly Knot.PickerRow[])[],
    pickerTabs: [] as (string | null)[],
    inputValues: [] as string[],
    inputMessages: [] as (string | null)[],
    inputFeedback: [] as (readonly Knot.InputCompletion[])[],
    notices: [] as Knot.Notice[],
    nextNotice: 1,
    systemNotices: [] as string[],
    messages: [] as { text: string; target: Knot.WindowTarget | null }[],
    clipboard: null as string | null,
    revealed: [] as string[],
    files: new Map<string, string>(),
    /** The `files.stat` version of each stored file. */
    fileVersions: new Map<string, string>(),
    directories: new Set<string>(),
    fileWatches: [] as {
      uri: string;
      /** Whether it is a `files.onIndexChanged` feed rather than a `files.watch`. */
      index: boolean;
      listener: (uris: readonly string[]) => void | Promise<void>;
    }[],
    /** The `documents.open` calls, oldest first. */
    opens: [] as { uri: string; options: Knot.OpenDocumentOptions }[],
    terminalOpens: [] as Knot.TerminalOptions[],
    /** The composite kinds registered, and the instances opened of them, oldest first. */
    compositeKinds: new Set<string>(),
    composites: [] as FakeComposite[],
    treeSelection: { lead: null, ids: [] } as Knot.TreeSelection,
    /** The resource of the selected row, which a command run in a tool acts on. */
    selectedTreeResource: null as Knot.CommandResource | null,
    failures: new Map<string, HostErrorCode[]>(),
    languages: [] as Knot.LanguageDefinition[],
    associations: [] as { id: string; patterns: Knot.LanguagePatterns }[],
    settingDefinitions: new Map<string, Knot.SettingDefinition>(NATIVE_SETTINGS.map((setting) => [setting.key, setting])),
    settingValues: [] as FakeSettingValue[],
    settingListeners: [] as { key: string; listener: (key: Knot.SettingKey) => void | Promise<void> }[],
    themes: [] as Knot.ThemeDefinition[],
    iconDefaults: new Map<string, Knot.IconDefinition>(),
    iconOverrides: [] as { name: string; definition: Knot.IconDefinition }[],
    iconPacks: [] as Knot.IconPack[],
    keymapPresets: [] as Knot.KeymapPresetDefinition[],
    bindings: [] as FakeBinding[],
    colors: new Map<string, Knot.ColorDefinition>(),
    statusItems: [] as FakeStatusItem[],
    menuItems: [] as FakeMenuItem[],
    decorationSources: [] as Map<string, Knot.ResourceDecoration>[],
    served: [] as FakeProvider[],
  };
}

export type FakeProvider = { key: string; implementation: object; methods: string[] };
export type FakePage = {
  options: Knot.CreateWebViewOptions;
  posts: Knot.JsonValue[];
  listeners: Set<(message: Knot.JsonValue) => void | Promise<void>>;
};

/** A composite view opened through a `workbench.registerComposite` registration; the fake keeps it outside the window's tabs,
 * unless its layout has an editor on an extension buffer. */
export type FakeComposite = {
  kind: string;
  options: Knot.OpenCompositeOptions;
  /** What the tab shows now, after any `update`. */
  tab: { title: string; icon: Knot.IconRef | null; resource: string | null; toolbar: readonly Knot.CompositeToolbarItem[] };
  /** The scroll link now, after any `update`; the fake does not scroll. */
  scrollLink: Knot.CompositeScrollLink | null;
  /** The layout now, after any `update`. */
  layout: Knot.CompositeGroup;
  /** Whether `keep` made a preview request regular. */
  kept: boolean;
  closed: boolean;
};

export type FakeMenuItem = { location: Knot.MenuLocation; item: Knot.MenuItemOptions };

export type FakeStatusItem = {
  id: string;
  value: Knot.StatusItemOptions;
  windows: Map<Knot.WindowTarget, Knot.StatusItemOptions>;
};

export type FakeSettingValue = {
  key: string;
  language: string | null;
  view: string | null;
  document: string | null;
  path: string | null;
  value: Knot.JsonValue;
};

export let state = emptyState();

/** The fake home directory URI extension code sees through `homeUri`. */
export let homeUri: string | null = null;

/** Clears every record, window, registration, and scripted answer. */
export function reset() {
  state = emptyState();
  homeUri = null;
}

export function nextId(prefix: string) {
  return `${prefix}-${state.nextId++}`;
}

/** The members of a disposable handle, as the real host implements them. */
export function disposers(release: () => Promise<void>) {
  return { [Symbol.asyncDispose]: release };
}

export function hostError(code: HostErrorCode, message: string = code): Knot.HostError {
  const error = new Error(message) as Error & { name: string; code: HostErrorCode };
  error.name = "KnotHostError";
  error.code = code;
  return error as Knot.HostError;
}

export function notFaked(name: string): (...args: any[]) => never {
  return () => {
    throw new Error(`not faked: ${name}`);
  };
}

/** An object of the "knot" module with only `members`; any other is not faked. */
export function faked<T extends object>(name: string, members: Partial<T>): T {
  return new Proxy(members as T, {
    get: (target, member) => {
      // A promise resolving to the object asks it for `then`.
      if (member in target || typeof member === "symbol" || member === "then") return Reflect.get(target, member);
      return notFaked(`${name}.${member}`);
    },
  });
}

/** Makes the next call to `operation` (for example "storage.write") reject with `code`. */
export function failNext(operation: string, code: HostErrorCode) {
  const queued = state.failures.get(operation) ?? [];
  queued.push(code);
  state.failures.set(operation, queued);
}

export function maybeFail(operation: string) {
  const code = state.failures.get(operation)?.shift();
  if (code !== undefined) throw hostError(code, `${operation} failed`);
}

export const json = (value: Knot.JsonValue): Knot.JsonValue => JSON.parse(JSON.stringify(value));

/** Sets the fake `homeUri` seen by extension code; `reset()` restores null. */
export function setHomeUri(uri: string | null) {
  homeUri = uri;
}

/** A signal that never aborts: the fake runs no cancellation. */
export function neverAborts(): Knot.CancellationSignal {
  return {
    aborted: false,
    reason: undefined,
    addEventListener() {},
    removeEventListener() {},
    throwIfAborted() {},
  };
}
