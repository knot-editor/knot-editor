// An in-memory Knot host for extension tests. Under `node --test`, extension
// code importing "knot" receives `api` (through ./knot.ts), while tests import
// "knot/testing" to arrange windows and documents, script prompt answers, run
// commands, emit application events, and inspect what the extension did.
//
// The fake holds state and records calls. It never computes what native code
// computes, such as edits, matches, diffs, or a restored session: an
// unsupported call throws `not faked`, and a product test covers the behavior.
// It does not reproduce host validation, scheduling, or durability either.
import type * as Knot from "knot";

type HostErrorCode = Knot.HostErrorCode;

/** Every value the "knot" module exports, without its private identity brands. */
type KnotApi = {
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

type FakeTab = {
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

type FakeWindow = {
  target: Knot.WindowTarget;
  pane: Knot.PaneTarget;
  roots: Knot.WorkspaceRoot[];
  generation: number;
  tabs: FakeTab[];
  selected: number;
};

type FakeView = {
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
  selectionListeners: Set<(selection: Knot.TreeSelection) => void | Promise<void>>;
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

type Answers = {
  showPicker: PickerAnswer;
  showInput: Knot.InputResult;
  showConfirmation: Knot.ConfirmationResult;
  pickFolder: Knot.FolderPickerResult;
  editLabel: Knot.InputResult;
  editNewItem: Knot.InputResult;
};

type Prompt = { kind: keyof Answers; options: unknown };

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
    selectedTreeItem: null as string | null,
    /** The resource of the selected row, which a command run in a tool acts on. */
    selectedTreeResource: null as Knot.CommandResource | null,
    failures: new Map<string, HostErrorCode[]>(),
    languages: [] as Knot.LanguageDefinition[],
    associations: [] as { id: string; patterns: Knot.LanguagePatterns }[],
    settingDefinitions: new Map<string, Knot.SettingDefinition>([
      ["font.size", { key: "font.size", type: "number", default: 14, description: "Text size in pixels" }],
      ["editor.tabSize", { key: "editor.tabSize", type: "integer", default: 4, description: "Columns per tab stop in editor views" }],
      ["editor.indentSize", { key: "editor.indentSize", type: "integerOrString", default: "tabSize", description: "Columns per indentation level, or \"tabSize\" to follow editor.tabSize" }],
      ["editor.insertSpaces", { key: "editor.insertSpaces", type: "boolean", default: true, description: "Indent with spaces rather than tabs; a document whose text shows a clear style gets its own value" }],
      ["editor.autoClosingBrackets", { key: "editor.autoClosingBrackets", type: "boolean", default: true, description: "Insert the closer of a typed bracket or quote where the language allows, and step over or delete it with the opener" }],
      ["editor.autoSurround", { key: "editor.autoSurround", type: "boolean", default: true, description: "Wrap the selection when typing an opening bracket or quote over it" }],
      ["editor.softWrap", { key: "editor.softWrap", type: "boolean", default: false, description: "Wrap long lines at the viewport width" }],
      ["editor.lineNumbers", { key: "editor.lineNumbers", type: "string", default: "on", description: "Line numbers in the editor gutter" }],
      ["editor.folding", { key: "editor.folding", type: "boolean", default: true, description: "Show the fold lane in the editor gutter" }],
      ["editor.foldRevealLines", { key: "editor.foldRevealLines", type: "integer", default: 20, description: "Lines that revealing above or below a hidden fold shows" }],
      ["editor.showFoldingControls", { key: "editor.showFoldingControls", type: "string", default: "mouseover", description: "When the fold lane shows chevrons on foldable lines" }],
      ["theme.mode", { key: "theme.mode", type: "string", default: "dark", description: "Which theme applies" }],
      ["theme.dark", { key: "theme.dark", type: "string", default: "Knot Islands Dark", description: "The theme used in dark mode" }],
      ["theme.light", { key: "theme.light", type: "string", default: "Knot Islands Light", description: "The theme used in light mode" }],
      ["chrome.cardRadius", { key: "chrome.cardRadius", type: "number", default: -1, description: "Corner radius of the center and dock cards. From 0 to 24; -1 follows the theme" }],
      ["chrome.cardGap", { key: "chrome.cardGap", type: "number", default: -1, description: "Gap between cards, which is also their resize handle. From 0 to 24; -1 follows the theme" }],
      ["chrome.cardInset", { key: "chrome.cardInset", type: "number", default: -1, description: "Margin around the cards at the window edges. From 0 to 24; -1 follows the theme" }],
      ["chrome.cardBorder", { key: "chrome.cardBorder", type: "number", default: -1, description: "Width of the card border, painted in the `border` color. From 0 to 4; -1 follows the theme" }],
      ["chrome.tabBarHeight", { key: "chrome.tabBarHeight", type: "number", default: -1, description: "Height of tab bars and dock headers. From 20 to 48; -1 follows the theme" }],
      ["chrome.stripeWidth", { key: "chrome.stripeWidth", type: "number", default: -1, description: "Width of the tool stripes. From 24 to 64; -1 follows the theme" }],
      ["chrome.accentWidth", { key: "chrome.accentWidth", type: "number", default: -1, description: "Thickness of the accent line under the active tab. From 0 to 6; -1 follows the theme" }],
      ["chrome.tabRadius", { key: "chrome.tabRadius", type: "number", default: -1, description: "Corner radius of a tab, so the active tab can be a rounded pill. From 0 to 12; -1 follows the theme" }],
      ["chrome.tabInset", { key: "chrome.tabInset", type: "number", default: -1, description: "Space above and below the tabs inside the tab bar. From 0 to 12; -1 follows the theme" }],
      ["chrome.toolbarTint", { key: "chrome.toolbarTint", type: "number", default: -1, description: "How much of a window's accent color tints its toolbar, from 0 (none) to 1. From 0 to 1; -1 follows the theme" }],
      ["icons.pack", { key: "icons.pack", type: "string", default: "", description: "The icon pack that restyles icons" }],
      ["keymap.preset", { key: "keymap.preset", type: "string", default: "knot", description: "The keymap preset that supplies default key bindings" }],
      ["breadcrumbs.visible", { key: "breadcrumbs.visible", type: "boolean", default: true, description: "Show the path of a file above its editor's text" }],
      ["statusBar.visible", { key: "statusBar.visible", type: "boolean", default: true, description: "Show the status bar below the workbench" }],
      ["statusBar.hiddenItems", { key: "statusBar.hiddenItems", type: "strings", default: [], description: "IDs of status bar items the bar skips" }],
      ["notifications.popups", { key: "notifications.popups", type: "boolean", default: true, description: "Show notices as popup cards" }],
      ["notifications.position", { key: "notifications.position", type: "string", default: "bottomRight", description: "Where popups stack from" }],
      ["notifications.timeout", { key: "notifications.timeout", type: "number", default: 8, description: "Seconds before a popup that dismisses itself hides" }],
      ["messages.timeout", { key: "messages.timeout", type: "number", default: 4, description: "Seconds before a message hides" }],
      ["messages.placement", { key: "messages.placement", type: "string", default: "editor", description: "Where messages show" }],
      ["notifications.maxVisible", { key: "notifications.maxVisible", type: "integer", default: 3, description: "How many popups show at once" }],
      ["files.hidden", { key: "files.hidden", type: "strings", default: [".git", ".hg", ".svn", ".jj", "CVS", ".DS_Store", "Thumbs.db"], description: "Entries that file listings never show" }],
      ["files.ignored", { key: "files.ignored", type: "strings", default: [], description: "Entries that listings mark ignored" }],
      ["editor.detectIndentation", { key: "editor.detectIndentation", type: "boolean", default: true, description: "Detect a document's indentation from its text when it opens" }],
      ["files.trimTrailingWhitespace", { key: "files.trimTrailingWhitespace", type: "string", default: "modified", description: "Which lines saving trims of trailing whitespace" }],
      ["files.insertFinalNewline", { key: "files.insertFinalNewline", type: "boolean", default: false, description: "Whether saving ends the file with a newline" }],
      ["files.respectGitignore", { key: "files.respectGitignore", type: "boolean", default: true, description: "Treat repository ignore file matches as ignored" }],
      ["completion.styles", { key: "completion.styles", type: "strings", default: ["prefix", "flex"], description: "How pickers and completion lists match, in order: prefix, substring, flex, or orderless" }],
    ]),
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

type FakeProvider = { key: string; implementation: object; methods: string[] };

// The fake cannot tell packages apart, so a contract is keyed by its name, or
// by `knot:<name>` for the contracts Knot defines. It validates no schema.
// Calls run in the same module world, with arguments and results passed
// through JSON as across isolates, and the focused window (or the first) as
// the caller's window. A client stays bound to the registration it found, and
// the fake never rejects a package calling a contract it serves itself.
/** What a method or a callback receives after its argument. */
const callContext = () =>
  Object.freeze({ window: state.focused ?? state.windows[0]?.target ?? null, signal: neverAborts() });

/** A value as it crosses a contract: JSON data copied, a callback a function
 * that answers asynchronously with a copy, and a disposable a handle that
 * disposes the sender's once. */
function carry(value: any): any {
  if (typeof value === "function") {
    return async (...args: unknown[]) => {
      if (args.length > 1) throw new TypeError("callbacks take at most one argument");
      return carry(await value(carry(args[0] ?? null), callContext()));
    };
  }
  if (Array.isArray(value)) return value.map(carry);
  if (value === null || typeof value !== "object") return value;
  const dispose = value[Symbol.asyncDispose] ?? value[Symbol.dispose];
  if (typeof dispose === "function") {
    let disposed: Promise<void> | undefined;
    return Object.freeze({ [Symbol.asyncDispose]: () => (disposed ??= Promise.resolve(dispose.call(value))) });
  }
  return Object.fromEntries(
    Object.entries(value).filter(([, item]) => item !== undefined).map(([key, item]) => [key, carry(item)]),
  );
}

function clientHandle(provider: FakeProvider): any {
  const handle: Record<string, (argument?: Knot.JsonValue) => Promise<Knot.JsonValue | undefined>> = {};
  for (const method of provider.methods) {
    handle[method] = async (...args: (Knot.JsonValue | undefined)[]) => {
      if (args.length > 1) throw new TypeError("contract methods take at most one argument");
      if (!state.served.includes(provider)) throw hostError("ContractNotFound");
      const argument = carry(args[0] ?? null);
      try {
        const result = await (provider.implementation as any)[method](argument, callContext());
        return result === undefined ? undefined : carry(result);
      } catch (error) {
        throw hostError("ProviderFailure", error instanceof Error ? error.message : String(error));
      }
    };
  }
  return Object.freeze(handle);
}

/** The serve and client of the contract `key` whose methods are `methods`. */
export function bindContract(key: string, methods: string[]) {
  return {
    serve: async (implementation: object) => {
      if (implementation === null || typeof implementation !== "object") {
        throw new TypeError(`serve requires an object with the methods of ${key}`);
      }
      for (const method of methods) {
        if (typeof (implementation as any)[method] !== "function") {
          throw new TypeError(`serve requires a ${method} method for ${key}`);
        }
      }
      const provider = { key, implementation, methods };
      state.served.push(provider);
      return {
        ...disposers(async () => {
          state.served = state.served.filter((candidate) => candidate !== provider);
        }),
      };
    },
    client: async () => {
      const provider = [...state.served].reverse().find((candidate) => candidate.key === key);
      if (provider === undefined) throw hostError("ContractNotFound", `no package serves ${key}`);
      return clientHandle(provider);
    },
  };
}

/** A client of the contract `key`, as the consuming package's `client()` binds
 * it: Knot's own contracts are `knot:completion` and `knot:paste.<languageId>`. */
export function contractClient(key: string): Promise<any> {
  return bindContract(key, []).client();
}

function hasView(layout: Knot.CompositeLayout): boolean {
  if (layout.type === "connector" || layout.type === "controls") return false;
  return "children" in layout ? layout.children.some(hasView) : true;
}

function hasWebView(layout: Knot.CompositeLayout): boolean {
  return layout.type === "web" || ("children" in layout && layout.children.some(hasWebView));
}

/** Throws a TypeError for a connector that does not join two different editor members by key. */
function checkConnectors(layout: Knot.CompositeLayout) {
  const editors = new Set<string>();
  const connectors: Knot.CompositeConnector[] = [];
  const walk = (node: Knot.CompositeLayout) => {
    if (node.type === "connector") {
      if ("key" in node || "focused" in node) throw new TypeError("a composite connector has no key or focus");
      connectors.push(node);
    } else if ("children" in node) {
      if (node.type === "tabs" && node.children.some((child) => child.type === "connector")) {
        throw new TypeError("a composite connector is not in tabs");
      }
      node.children.forEach(walk);
    } else if (node.type === "editor" && node.key !== undefined) {
      editors.add(node.key);
    }
  };
  walk(layout);
  for (const { first, second } of connectors) {
    if (first === second || !editors.has(first) || !editors.has(second)) {
      throw new TypeError("a composite connector joins two editors of the layout by key");
    }
  }
}

/** The fake's web views, live until disposed. The fake has no page: tests
 * read what the package posts with `pagePosts` and stand in for the page
 * with `postFromPage`; links never arrive. */
const webViews = new WeakMap<Knot.ExtensionWebView, boolean>();
type FakePage = {
  options: Knot.CreateWebViewOptions;
  posts: Knot.JsonValue[];
  listeners: Set<(message: Knot.JsonValue) => void | Promise<void>>;
};
const webPages = new WeakMap<Knot.ExtensionWebView, FakePage>();

function page(view: Knot.ExtensionWebView): FakePage {
  const found = webPages.get(view);
  if (found === undefined) throw new Error("not a web view of web.create");
  return found;
}

/** The options `view` was created with. */
export function pageOptions(view: Knot.ExtensionWebView): Knot.CreateWebViewOptions {
  return page(view).options;
}

/** The messages the package posted to `view`'s page, oldest first. */
export function pagePosts(view: Knot.ExtensionWebView): readonly Knot.JsonValue[] {
  return page(view).posts;
}

/** Posts `message` from `view`'s page to the package, as the page's script
 * would, and runs its listeners. */
export async function postFromPage(view: Knot.ExtensionWebView, message: Knot.JsonValue) {
  for (const listener of [...page(view).listeners]) await listener(message);
}

/** Throws a TypeError for a tree member whose view was not registered with `embedded`. */
function checkEmbedded(layout: Knot.CompositeLayout, views: Map<string, FakeView>) {
  if ("children" in layout) {
    for (const child of layout.children) checkEmbedded(child, views);
  } else if (layout.type === "controls") {
    for (const name of ["key", "size", "focused"]) {
      if (name in layout) throw new TypeError("composite controls have no key, size, or focus");
    }
  } else if (layout.type === "spacer") {
    for (const name of ["key", "focused", "title"]) {
      if (name in layout) throw new TypeError("a composite spacer has no key, focus, or title");
    }
    if ((layout.size as unknown) === "fit") throw new TypeError("a composite spacer is not fit");
  } else if (layout.type === "web") {
    if (!(webViews.get(layout.view) ?? false)) throw new TypeError("composite web view must be a live view of web.create");
  } else if (layout.type !== "editor" && layout.type !== "connector" && views.get(layout.view.id)?.contribution.embedded !== true) {
    throw new TypeError(`composite ${layout.type} must be a ${layout.type} view registered with embedded`);
  }
}

/** A composite view opened through a `workbench.registerComposite` registration; the fake keeps it outside the window's tabs. */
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

type FakeMenuItem = { location: Knot.MenuLocation; item: Knot.MenuItemOptions };

type FakeStatusItem = {
  id: string;
  value: Knot.StatusItemOptions;
  windows: Map<Knot.WindowTarget, Knot.StatusItemOptions>;
};

type FakeSettingValue = {
  key: string;
  language: string | null;
  view: string | null;
  document: string | null;
  path: string | null;
  value: Knot.JsonValue;
};

let state = emptyState();

/** The fake home directory URI extension code sees through `homeUri`. */
export let homeUri: string | null = null;

/** Clears every record, window, registration, and scripted answer. */
export function reset() {
  state = emptyState();
  homeUri = null;
}

function nextId(prefix: string) {
  return `${prefix}-${state.nextId++}`;
}

/** The members of a disposable handle, as the real host implements them. */
function disposers(release: () => Promise<void>) {
  return { [Symbol.asyncDispose]: release };
}

export function hostError(code: HostErrorCode, message: string = code): Knot.HostError {
  const error = new Error(message) as Error & { name: string; code: HostErrorCode };
  error.name = "KnotHostError";
  error.code = code;
  return error as Knot.HostError;
}

function notFaked(name: string): (...args: any[]) => never {
  return () => {
    throw new Error(`not faked: ${name}`);
  };
}

/** An object of the "knot" module with only `members`; any other is not faked. */
function faked<T extends object>(name: string, members: Partial<T>): T {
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

function maybeFail(operation: string) {
  const code = state.failures.get(operation)?.shift();
  if (code !== undefined) throw hostError(code, `${operation} failed`);
}

const json = (value: Knot.JsonValue): Knot.JsonValue => JSON.parse(JSON.stringify(value));

// Records ------------------------------------------------------------------

/** Every stored record, parsed. */
export function records(): Record<string, Knot.JsonValue> {
  return Object.fromEntries([...state.records].map(([key, value]) => [key, JSON.parse(value)]));
}

export function record(key: string): Knot.JsonValue | undefined {
  const value = state.records.get(key);
  return value === undefined ? undefined : JSON.parse(value);
}

export function setRecord(key: string, value: Knot.JsonValue) {
  state.records.set(key, JSON.stringify(value));
}

// A fake buffer holds the text it was given and hands it back whole: it never
// edits, slices, or measures it, so its change listeners never run.
const buffers = new WeakMap<FakeDocument, Knot.Buffer>();

function buffer(document: FakeDocument): Knot.Buffer {
  let proxy = buffers.get(document);
  if (proxy === undefined) {
    buffers.set(document, (proxy = faked<Knot.Buffer>("buffer", bufferMembers(document))));
    bufferDocuments.set(proxy, document);
  }
  return proxy;
}

const bufferDocuments = new WeakMap<object, FakeDocument>();

function bufferMembers(document: FakeDocument) {
  return {
    snapshot: async (range?: Knot.ByteRange) => {
      if (range !== undefined) return notFaked("buffer.snapshot of a range")();
      return faked<Knot.TextSnapshot>("snapshot", { text: document.text, revision: document.revision });
    },
    onDidChange: async () => disposers(async () => {}),
  };
}

function indentSize(context: ReturnType<typeof settingScope>): number {
  const size = resolveSetting("editor.indentSize", context);
  return typeof size === "number" ? size : (resolveSetting("editor.tabSize", context) as number);
}

function documentInfo(document: FakeDocument): Knot.DocumentInfo {
  const { text: _text, ...info } = document;
  const context = settingScope({ language: document.language, view: "editor", document: document.id });
  return {
    ...info,
    buffer: buffer(document),
    indentation: {
      style: resolveSetting("editor.insertSpaces", context) === false ? "tabs" : "spaces",
      indentSize: indentSize(context),
      tabSize: resolveSetting("editor.tabSize", context) as number,
    },
  };
}

/** Adds a live document. A URI makes it persisted unless a kind is given. */
export function addDocument(
  options: {
    uri?: string;
    kind?: FakeDocument["kind"];
    dirty?: boolean;
    text?: string;
    language?: string;
  } = {},
): Knot.DocumentId {
  const id = nextId("doc") as Knot.DocumentId;
  const resourceUri = options.uri ?? null;
  state.documents.set(id, {
    id,
    title: resourceUri?.split("/").pop() ?? "Untitled",
    kind: options.kind ?? (resourceUri === null ? "untitled" : "persisted"),
    resourceUri,
    dirty: options.dirty ?? false,
    revision: 0,
    text: options.text ?? "",
    language: options.language ?? "plaintext",
  });
  return id;
}

export function document(id: Knot.DocumentId): FakeDocument {
  const found = state.documents.get(id) ?? state.bufferDocuments.get(id);
  if (found === undefined) throw new Error(`no document ${id}`);
  return found;
}

/** Closes a live document, as its last tab closing does. */
export function closeDocument(id: Knot.DocumentId) {
  state.documents.delete(id);
}

export function documentIds(): Knot.DocumentId[] {
  return [...state.documents.keys()];
}

function rootsFor(uris: readonly string[], previous: Knot.WorkspaceRoot[] = []) {
  const unique = [...new Set(uris)];
  return unique.map(
    (uri) =>
      previous.find((root) => root.uri === uri) ?? { id: nextId("root") as Knot.RootId, uri },
  );
}

/** Opens a window presenting the documents as tabs of one pane, the first selected. */
export function openWindow(
  options: { roots?: readonly string[]; documents?: readonly Knot.DocumentId[] } = {},
): Knot.WindowTarget {
  const target = { id: nextId("window") } as unknown as Knot.WindowTarget;
  const pane = { window: target } as unknown as Knot.PaneTarget;
  const window: FakeWindow = {
    target,
    pane,
    roots: rootsFor(options.roots ?? []),
    generation: 0,
    tabs: [],
    selected: 0,
  };
  state.windows.push(window);
  for (const id of options.documents ?? []) present(target, id);
  return target;
}

function fakeWindow(target: Knot.WindowTarget): FakeWindow {
  const found = state.windows.find((window) => window.target === target);
  if (found === undefined) throw hostError("InvalidTarget", "window is closed");
  return found;
}

/** The window a document destination names, defaulting to the first window. */
function destinationWindow(target: Knot.WindowTarget | Knot.PaneTarget | Knot.ViewTarget | undefined): FakeWindow {
  if (target === undefined) {
    const first = state.windows[0];
    if (first === undefined) throw hostError("ContextUnavailable");
    return first;
  }
  const window = state.windows.find((candidate) => candidate.target === target);
  return window ?? fakeWindow((target as unknown as { window: Knot.WindowTarget }).window);
}

/** Selects the document's tab in the window, adding one when it has none. */
function presentIn(
  window: FakeWindow,
  document: FakeDocument,
): Knot.DocumentPresentation {
  let tab = window.tabs.find((candidate) => candidate.document === document.id);
  if (tab === undefined) {
    present(window.target, document.id);
    tab = window.tabs.at(-1)!;
  }
  window.selected = window.tabs.indexOf(tab);
  return {
    document: documentInfo(document),
    presentation: windowInfo(window).panes[0]!.tabs[window.selected]!,
  };
}

/** Adds a tab for the document to the window and selects it. */
export function present(target: Knot.WindowTarget, id: Knot.DocumentId) {
  const window = fakeWindow(target);
  const view = { window: target, pane: window.pane } as unknown as Knot.ViewTarget;
  window.tabs.push({
    target: view,
    document: id,
  });
  window.selected = window.tabs.length - 1;
}

/** Closes one tab. */
export function closeTab(target: Knot.ViewTarget) {
  for (const window of state.windows) {
    const index = window.tabs.findIndex((tab) => tab.target === target);
    if (index < 0) continue;
    window.tabs.splice(index, 1);
    window.selected = Math.max(0, Math.min(window.selected, window.tabs.length - 1));
    return;
  }
  throw hostError("InvalidTarget");
}

/** The view target of the tab at `index` in the window. */
export function tabTarget(window: Knot.WindowTarget, index: number): Knot.ViewTarget {
  const tab = fakeWindow(window).tabs[index];
  if (tab === undefined) throw new Error(`the window has no tab ${index}`);
  return tab.target;
}

/** Closes a window; documents no longer presented anywhere close with it. */
export function closeWindow(target: Knot.WindowTarget) {
  state.windows = state.windows.filter((window) => window.target !== target);
  if (state.focused === target) state.focused = null;
  for (const id of [...state.documents.keys()]) {
    if (!state.windows.some((window) => window.tabs.some((tab) => tab.document === id))) {
      state.documents.delete(id);
    }
  }
}

export function setRoots(target: Knot.WindowTarget, roots: readonly string[]): Knot.WorkspaceInfo {
  const window = fakeWindow(target);
  window.roots = rootsFor(roots, window.roots);
  window.generation += 1;
  return workspaceInfo(window);
}

function isTrusted(uri: string) {
  const folder = checkedFileUri(uri);
  return [...state.trustedFolders].some((trusted) => folder === trusted || folder.startsWith(`${trusted}/`));
}

/** The trust requests packages made, oldest first. */
export function trustRequests(): readonly { uri: string; target: Knot.WindowTarget | undefined }[] {
  return state.trustRequests;
}

/** Trusts `folder` and everything below it, or stops trusting it. */
export function setTrusted(folder: string, trusted: boolean) {
  const key = folder.replace(/\/+$/, "");
  if (trusted) state.trustedFolders.add(key);
  else state.trustedFolders.delete(key);
}

export function windowTargets(): Knot.WindowTarget[] {
  return state.windows.map((window) => window.target);
}

export function rootsOf(target: Knot.WindowTarget): string[] {
  return fakeWindow(target).roots.map((root) => root.uri);
}

export function documentsIn(target: Knot.WindowTarget): Knot.DocumentId[] {
  return fakeWindow(target).tabs.map((tab) => tab.document);
}

export function focusedWindow() {
  return state.focused;
}

function workspaceInfo(window: FakeWindow): Knot.WorkspaceInfo {
  return { window: window.target, roots: [...window.roots], generation: window.generation };
}

const rootTargets = new WeakMap<FakeTab, Knot.ViewNodeTarget>();

function rootTarget(window: FakeWindow, tab: FakeTab): Knot.ViewNodeTarget {
  let target = rootTargets.get(tab);
  if (target === undefined) {
    target = { window: window.target } as unknown as Knot.ViewNodeTarget;
    rootTargets.set(tab, target);
  }
  return target;
}

function viewPath(node: Knot.ViewNodeInfo, target: Knot.ViewNodeTarget): Knot.ViewNodeInfo[] | null {
  if (node.target === target) return [node];
  for (const child of node.children) {
    const path = viewPath(child, target);
    if (path !== null) return [node, ...path];
  }
  return null;
}

function windowInfo(window: FakeWindow): Knot.WindowInfo {
  const tabs = window.tabs.map((tab) => {
    const document = state.documents.get(tab.document);
    const target = rootTarget(window, tab);
    const editorNode = {
      target,
      kind: "editor" as const,
      children: [],
      document: tab.document,
      buffer: document === undefined ? null : buffer(document),
      language: document?.language ?? "plaintext",
      readOnly: false,
    };
    if (tab.composite !== undefined) {
      return {
        target: tab.target,
        kind: "composite" as const,
        root: { target: tab.composite, kind: "composite" as const, children: [editorNode] },
        document: null,
        buffer: null,
        tool: null,
        directory: null,
      } as unknown as Knot.PresentationInfo;
    }
    return {
      target: tab.target,
      kind: "document" as const,
      root: editorNode,
      document: tab.document,
      buffer: document === undefined ? null : buffer(document),
      tool: null,
      directory: null,
    };
  });
  const selected = window.tabs[window.selected]?.target ?? null;
  const shown = window.tabs[window.selected];
  const root = shown === undefined ? null : rootTarget(window, shown);
  return {
    target: window.target,
    panes: [{ target: window.pane, tabs, selected: selected as Knot.ViewTarget }],
    currentTarget: selected,
    statusTarget: selected,
    focusedView: root,
    statusView: root,
    modal: null,
    workspace: workspaceInfo(window),
  };
}

// Recovery -----------------------------------------------------------------

export function captureIds(): Knot.CaptureId[] {
  return [...state.captures.keys()];
}

// Prompts, messages, and views ---------------------------------------------

/** Queues the result of the next prompt of this kind. */
export function answer<K extends keyof Answers>(kind: K, result: Answers[K]) {
  const queued = state.answers.get(kind) ?? [];
  queued.push(result);
  state.answers.set(kind, queued);
}

/** Highlights the next picker reports to its `onHighlight`, in order,
 * before it settles with its scripted answer. */
export function highlight(...ids: (string | null)[]) {
  state.pickerHighlights.push(...ids);
}

/** Rows with a `command` the next picker accepts, in order, by their ID among
 * the rows it last showed, before it settles with its scripted answer. */
export function acceptCommandRow(...ids: string[]) {
  state.pickerCommandRows.push(...ids);
}

/** Queries the next picker with `onQuery` reports after the empty one, in
 * order, before it settles with its scripted answer. */
export function query(...queries: string[]) {
  state.pickerQueries.push(...queries.map((query) => ({ query })));
}

/** Tabs the next picker with `tabs` and `onQuery` switches to after the
 * empty query, in order, interleaved with `query`; each asks again with the
 * typed text. */
export function selectTab(...ids: string[]) {
  state.pickerQueries.push(...ids.map((tab) => ({ tab })));
}

/** The rows of each `onQuery` answer, in order; an async iterable gives
 * several to one call. */
export function pickerRows(): readonly (readonly Knot.PickerRow[])[] {
  return state.pickerRows;
}

/** The active tab after each `onQuery` answer, in order: the tab asked for,
 * or the one the answer switched to. */
export function pickerTabs(): readonly (string | null)[] {
  return state.pickerTabs;
}

/** Values the next input reports to its `onChange` after its initial value,
 * in order, before it settles with its scripted answer. */
export function type(...values: string[]) {
  state.inputValues.push(...values);
}

/** The message each `onChange` call returned, in order; null when it
 * returned nothing. */
export function inputMessages(): readonly (string | null)[] {
  return state.inputMessages;
}

function recentIds(name: string): string[] {
  const stored = state.records.get(`history/${name}`);
  return stored === undefined ? [] : (JSON.parse(stored) as string[]);
}

/** Only a blank query, which matches every candidate, in order: ranking is native. */
function matchCandidates(query: string, candidates: readonly string[]): Knot.CompletionMatch[] {
  if (query.trim() !== "") return notFaked("matching a query")();
  return candidates.map((_, index) => ({ index, ranges: [] }));
}

/** The completions each `onChange` call returned, in order; empty when it
 * returned none. */
export function inputFeedback(): readonly (readonly Knot.InputCompletion[])[] {
  return state.inputFeedback;
}

/** Settles an inline edit with its scripted answer, after validating the
 * initial value and each `type`d one. */
async function editTree(kind: "editLabel" | "editNewItem", id: string, options: Knot.TreeNewItemOptions = {}) {
  const result = prompt(kind, { id, ...options });
  const values = [options.value ?? "", ...state.inputValues];
  state.inputValues = [];
  if (options.validate !== undefined) {
    for (const value of values) state.inputMessages.push((await options.validate(value)) ?? null);
  }
  return result;
}

function prompt<K extends keyof Answers>(kind: K, options: unknown): Answers[K] {
  state.prompts.push({ kind, options });
  const result = state.answers.get(kind)?.shift();
  if (result === undefined) throw new Error(`no scripted answer for ${kind}`);
  return result as Answers[K];
}

export function prompts(): readonly Prompt[] {
  return state.prompts;
}

/** The messages of the notices in the history, oldest first. */
export function messages(): string[] {
  return state.notices.map((notice) => notice.message);
}

/** The transient messages shown, oldest first, with the window each targeted. */
export function shownMessages(): readonly { text: string; target: Knot.WindowTarget | null }[] {
  return state.messages;
}

/** The notice history, oldest first. */
export function notices(): readonly Knot.Notice[] {
  return state.notices;
}

const realSetTimeout = globalThis.setTimeout;
const realClearTimeout = globalThis.clearTimeout;
const BOUND_MS = 5000;

/** Fails a step of a test that never settles, naming it, instead of hanging. */
async function bounded<T>(step: string, work: Promise<T>): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const expired = new Promise<never>((_, reject) => {
    timer = realSetTimeout(
      () => reject(new Error(`${step} did not settle within ${BOUND_MS} ms: a deadlock between a handler and an observer`)),
      BOUND_MS,
    );
  });
  try {
    return await Promise.race([work, expired]);
  } finally {
    realClearTimeout(timer);
  }
}

// Like the application, a request does not wait for observers to handle the
// event it raises; the test's next step does.
const deliveries: Promise<unknown>[] = [];

function noticesChanged() {
  deliveries.push(emit({ type: "notificationsChanged", notifications: [...state.notices] }));
  return Promise.resolve();
}

async function drainDeliveries() {
  while (deliveries.length > 0) await deliveries.shift();
}

/**
 * The items a window's status bar shows, in display order: each ID's latest
 * registration with the window's own value in place of the shared one, minus
 * the IDs in `statusBar.hiddenItems`.
 */
export function statusItems(target: Knot.WindowTarget): (Knot.StatusItemOptions & { id: string })[] {
  return barItems(target, "statusBar");
}

/** The decorations the packages under test hold on `uri`, oldest source first. */
export function decorationsOf(uri: string): Knot.ResourceDecoration[] {
  const key = checkedFileUri(uri);
  return state.decorationSources.flatMap((source) => source.get(key) ?? []);
}

/** The items added to a menu location, in registration order. */
export function menuItems(location: Knot.MenuLocation): Knot.MenuItemOptions[] {
  return state.menuItems.filter((entry) => entry.location === location).map((entry) => entry.item);
}

/** The title prefix a window was given, or null. */
export function windowTitle(target: Knot.WindowTarget): string | null {
  return state.windowTitles.get(target) ?? null;
}

/** The accent color key a window was given, or null. */
export function windowAccent(target: Knot.WindowTarget): string | null {
  return state.windowAccents.get(target) ?? null;
}

/** The items a window's toolbar shows, chosen like `statusItems`. */
export function toolbarItems(target: Knot.WindowTarget): (Knot.StatusItemOptions & { id: string })[] {
  return barItems(target, "toolbar");
}

function barItems(
  target: Knot.WindowTarget,
  placement: "statusBar" | "toolbar",
): (Knot.StatusItemOptions & { id: string })[] {
  const hidden = (resolveSetting("statusBar.hiddenItems", settingScope(undefined)) ?? []) as string[];
  const latest = new Map<string, FakeStatusItem>();
  for (const item of state.statusItems) latest.set(item.id, item);
  return [...latest.values()]
    .filter((item) => !hidden.includes(item.id))
    .sort((a, b) => state.statusItems.indexOf(a) - state.statusItems.indexOf(b))
    .map((item) => ({ id: item.id, ...(item.windows.get(target) ?? item.value) }))
    .filter((item) => (item.placement ?? "statusBar") === placement)
    .filter((item) => item.text !== "" || item.icon !== undefined)
    .sort((a, b) => (b.priority ?? 0) - (a.priority ?? 0));
}

/** Seeds a stored file for `files`; its parent directories exist implicitly.
 * No watcher hears of it: a test reports changes with `notifyWatchers`. */
export function seedFile(uri: string, text: string) {
  storeFile(uri, text);
}

/** Makes `commands.list` report `key` for `command`, as listed for a view when `forView` is true. */
export function bindKey(command: string, key: string, forView = true) {
  state.commandKeys.set(`${forView ? "view" : ""}:${command}`, key);
}

/** The `when` terms a command was registered with; empty without a condition. */
export function commandWhen(command: string): readonly string[] {
  return state.commandOptions.get(command)?.when ?? [];
}

/** The URIs with a live `files.watch`. */
export function watchedUris(): string[] {
  return state.fileWatches.filter((watch) => !watch.index).map((watch) => watch.uri);
}

/** The roots with a live `files.onIndexChanged` feed. */
export function indexFeedRoots(): string[] {
  return state.fileWatches.filter((watch) => watch.index).map((watch) => watch.uri);
}

/** Delivers a batch of changed URIs to the watches and index feeds of
 * `watched`, as when the platform drops events and names the watched URI
 * itself. */
export function notifyWatchers(watched: string, uris: readonly string[]) {
  for (const watch of [...state.fileWatches]) {
    if (watch.uri === watched) void watch.listener([...uris]);
  }
}

function storeFile(uri: string, text: string) {
  state.files.set(uri, text);
  state.fileVersions.set(uri, nextId("version"));
}

/** Removes a stored file. */
export function removeFile(uri: string) {
  state.files.delete(uri);
  state.fileVersions.delete(uri);
}

function fileKind(uri: string): Knot.FileKind | null {
  if (state.files.has(uri)) return "file";
  if (state.directories.has(uri)) return "directory";
  const directory = uri.endsWith("/") ? uri : `${uri}/`;
  for (const file of state.files.keys()) if (file.startsWith(directory)) return "directory";
  return null;
}

/** The stored files and directories at or under `uri`, which may itself be a file. */
function storedUnder(uri: string): string[] {
  const within = (stored: string) => stored === uri || stored.startsWith(`${uri}/`);
  return [...state.files.keys(), ...state.directories].filter(within);
}

/** Creates the missing directories above `uri`, or throws when a file is in the way. */
function makeParents(uri: string) {
  const root = /^[a-z][a-z0-9+.-]*:\/\/[^/]*/i.exec(uri)![0];
  const missing: string[] = [];
  for (let parent = uri.slice(0, uri.lastIndexOf("/")); parent.length > root.length; parent = parent.slice(0, parent.lastIndexOf("/"))) {
    const kind = fileKind(parent);
    if (kind === "file") throw hostError("ResourceWrongKind");
    if (kind === null) missing.push(parent);
  }
  for (const directory of missing) state.directories.add(directory);
}

function checkedFileUri(uri: string): string {
  if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(uri)) throw hostError("InvalidUri");
  return uri.length > 1 && uri.endsWith("/") ? uri.slice(0, -1) : uri;
}

/** The URIs `files.reveal` showed in the file manager, oldest first. */
export function revealed(): readonly string[] {
  return state.revealed;
}

export function clipboard() {
  return state.clipboard;
}

/** The composite views opened, oldest first, closed ones included. */
export function composites(): readonly FakeComposite[] {
  return state.composites;
}

/** The documents of the extension buffers a layout's editors show, in layout order. */
function editorBuffers(layout: Knot.CompositeLayout): FakeDocument[] {
  if (layout.type === "editor") {
    const shown = layout.buffer === undefined ? undefined : bufferDocuments.get(layout.buffer);
    return shown === undefined ? [] : [shown];
  }
  return "children" in layout ? layout.children.flatMap(editorBuffers) : [];
}

/** The tab a composite whose layout holds an extension buffer's editor shows as. */
const compositeTabs = new WeakMap<FakeComposite, Knot.ViewTarget>();

/** The other composites, by target: no window lists them as tabs, but
 * `windows.findView` finds them until they close. */
const unlistedComposites = new WeakMap<object, FakeComposite>();

/** The target of each composite's tab, listed or not. */
const compositeTargets = new WeakMap<FakeComposite, Knot.ViewTarget>();

function closeCompositeTab(composite: FakeComposite) {
  composite.closed = true;
  const target = compositeTabs.get(composite);
  compositeTabs.delete(composite);
  if (target !== undefined && state.windows.some((window) => window.tabs.some((tab) => tab.target === target))) {
    closeTab(target);
  }
}

/** Closes a composite view's tab as the user would; its handle then rejects `update`. */
export async function closeComposite(composite: FakeComposite) {
  await closeCompositeTab(composite);
}

/** The `documents.open` calls so far. */
export function opens(): readonly { uri: string; options: Knot.OpenDocumentOptions }[] {
  return state.opens;
}

/** The `terminals.open` calls so far. */
export function terminalOpens(): readonly Knot.TerminalOptions[] {
  return state.terminalOpens;
}

/** Sets the fake `homeUri` seen by extension code; `reset()` restores null. */
export function setHomeUri(uri: string | null) {
  homeUri = uri;
}

export function setSelectedTreeItem(id: string | null, resource: Knot.CommandResource | null = null) {
  state.selectedTreeItem = id;
  state.selectedTreeResource = resource;
}

/** The instance of the tree view `id` in the layout member keyed `key`. */
const instanceOf = (id: string, key: string | null) => `${id}@${key ?? "window"}` as Knot.ViewId;

/** Selects row `id` of the tree view `viewId` in `window`, or no row, as the
 * user would, and runs the selection listeners. `key` is of the layout member
 * that shows the tree. */
export async function selectTreeItem(viewId: string, window: Knot.WindowTarget, id: string | null, key: string | null = null) {
  setSelectedTreeItem(id);
  const selection = { window, instance: instanceOf(viewId, key), key, id };
  for (const listener of [...view(viewId).selectionListeners]) await listener(selection);
}

const shownIn = (view: FakeView, window: Knot.WindowTarget) => view.shownIn.get(window) ?? view.visible;

/** Shows or hides the view in one window or in all, and tells its `onDidChangeShown` listeners. */
async function showView(view: FakeView, shown: boolean, window?: Knot.WindowTarget) {
  if (window === undefined) {
    view.visible = shown;
    view.shownIn.clear();
  } else {
    view.shownIn.set(window, shown);
    if (state.windows.every(({ target }) => shownIn(view, target) === shown)) view.visible = shown;
  }
  await reportShown(view);
}

/** Tells each listener of the windows that differ from what it was last told. */
async function reportShown(view: FakeView) {
  for (const [listener, known] of [...view.shownListeners]) {
    for (const { target } of [...state.windows]) {
      const shown = shownIn(view, target);
      if (shown === known.has(target)) continue;
      if (shown) known.add(target);
      else known.delete(target);
      await listener({ window: target, shown });
    }
  }
}

/** Shows or hides the tool window `viewId` in `window`, as the user would, and
 * runs its `onDidChangeShown` listeners. */
export async function setViewShown(viewId: string, window: Knot.WindowTarget, shown: boolean) {
  await showView(view(viewId), shown, window);
}

export function view(id: string): FakeView {
  const found = state.views.get(id);
  if (found === undefined) throw new Error(`no view ${id}`);
  return found;
}

/**
 * The page of the tree view's children of `parentId` presented to `window`:
 * the first, the one `after` a row, or a refresh of `count` loaded rows.
 * `key` is of the layout member that shows the tree.
 */
export async function treePage(
  id: string,
  window: Knot.WindowTarget,
  parentId: string | null = null,
  { after = null, count = 0, key = null }: { after?: string | null; count?: number; key?: string | null } = {},
): Promise<{ items: Knot.TreeItem[]; more: boolean }> {
  const content = view(id).contribution.content;
  if (content?.kind !== "tree") throw new Error(`${id} is not a tree`);
  const answer = await content.provider.getChildren(parentId, { window, instance: instanceOf(id, key), key, after, count });
  return Symbol.iterator in answer ? { items: [...answer], more: false } : { items: [...answer.items], more: answer.more };
}

/** The tree view's children of `parentId`, as first presented to `window`. */
export async function treeItems(
  id: string,
  window: Knot.WindowTarget,
  parentId: string | null = null,
  key: string | null = null,
): Promise<Knot.TreeItem[]> {
  return (await treePage(id, window, parentId, { key })).items;
}

// Commands and events ------------------------------------------------------

class InvalidArguments extends Error {}
class Unavailable extends Error {}

/** Every `bind` and `bindText` call so far, in order. */
export function bindings(): readonly FakeBinding[] {
  return state.bindings;
}

/** A signal that never aborts: the fake runs no cancellation. */
function neverAborts(): Knot.CancellationSignal {
  return {
    aborted: false,
    reason: undefined,
    addEventListener() {},
    removeEventListener() {},
    throwIfAborted() {},
  };
}

function context(
  window: Knot.WindowTarget,
  args: Knot.JsonValue,
  tool: string | null,
  composite?: FakeComposite,
): Knot.CommandContext {
  const signal = neverAborts();
  const selected = fakeWindow(window).tabs[fakeWindow(window).selected];
  const tab = tool === null ? selected : undefined;
  const target = {
    window: "window",
    windowTarget: window,
    focusedView: tab === undefined ? null : rootTarget(fakeWindow(window), tab),
    viewTarget: composite === undefined ? (tab?.target ?? null) : (compositeTargets.get(composite) ?? null),
    viewChain: [],
    activeEditor: selected === undefined ? null : rootTarget(fakeWindow(window), selected),
    view: null,
    tool,
  } as unknown as Knot.CommandTarget;
  const presented =
    tab === undefined ? undefined : (state.documents.get(tab.document) ?? state.bufferDocuments.get(tab.document));
  return {
    target,
    buffer: presented === undefined ? null : buffer(presented),
    editor: presented === undefined ? null : faked<Knot.Editor>("editor", {}),
    resource: tool !== null
      ? state.selectedTreeResource
      : presented?.resourceUri == null ? null : { uri: presented.resourceUri, kind: "file" },
    arguments: args,
    signal,
  };
}

/**
 * Runs a command as if invoked in `window`, through the view-claimed handler
 * when `view` names one, and otherwise in the window's selected document
 * editor, if any; `composite` runs it with that composite's tab as the
 * command's tab. Resolves with "unavailable" when the handler reports it;
 * other handler errors propagate to the test.
 */
export async function run(
  name: string,
  options: { window?: Knot.WindowTarget; arguments?: Knot.JsonValue; view?: string; composite?: FakeComposite } = {},
): Promise<"completed" | "unavailable"> {
  const window = options.window ?? state.windows[0]?.target;
  if (window === undefined) throw new Error("run needs a window");
  const viewHandler =
    options.view === undefined ? undefined : state.viewCommands.get(`${options.view}:${name}`);
  const handler = viewHandler ?? state.commands.get(name);
  if (handler === undefined) throw new Error(`no command ${name}`);
  try {
    await bounded(`command ${name}`, Promise.resolve(handler(context(window, options.arguments ?? null, options.view ?? null, options.composite))));
  } catch (error) {
    if (error instanceof Unavailable) return "unavailable";
    throw error;
  } finally {
    await drainDeliveries();
  }
  return "completed";
}

/** Delivers an application event to every observer, awaiting each in turn. */
export async function emit(change: Knot.ApplicationChange) {
  state.sequence += 1;
  for (const listener of state.listeners) {
    await bounded(`observer of ${change.type}`, Promise.resolve(listener({ ...change, sequence: state.sequence })));
  }
  await drainDeliveries();
}

/** Marks startup complete and delivers the launched event. */
export async function launch() {
  state.launched = true;
  await emit({ type: "launched" });
}

// Languages ----------------------------------------------------------------

/** The grammars compiled into Knot, as `languages.grammars()` lists them. */
const GRAMMARS = [
  "bash", "c", "cpp", "css", "dockerfile", "dtd", "go", "html", "ini", "java", "javascript", "json", "just", "kotlin", "lua", "make",
  "markdown", "markdown_inline", "python", "ruby", "rust", "sql", "swift", "toml", "tsx", "typescript", "xml", "yaml",
];

/** The names a highlight capture resolves to, as `crates/knot-model/src/theme.rs` lists
 * them; queries should use these exactly so no capture is silently ignored. */
export const CAPTURE_NAMES: readonly string[] = [
  "attribute", "attribute.builtin", "boolean", "character", "character.special", "comment",
  "comment.documentation", "comment.error", "comment.note", "comment.todo", "comment.warning",
  "constant", "constant.builtin", "constant.macro", "constructor", "diff.delta", "diff.minus",
  "diff.plus", "function", "function.builtin", "function.call", "function.macro",
  "function.method", "function.method.call", "keyword", "keyword.conditional",
  "keyword.conditional.ternary", "keyword.coroutine", "keyword.debug", "keyword.directive",
  "keyword.directive.define", "keyword.exception", "keyword.function", "keyword.import",
  "keyword.modifier", "keyword.operator", "keyword.repeat", "keyword.return", "keyword.type",
  "label", "markup.heading", "markup.heading.1", "markup.heading.2", "markup.heading.3",
  "markup.heading.4", "markup.heading.5", "markup.heading.6", "markup.italic", "markup.link",
  "markup.link.label", "markup.link.url", "markup.list", "markup.list.checked",
  "markup.list.unchecked", "markup.math", "markup.quote", "markup.raw", "markup.raw.block",
  "markup.strikethrough", "markup.strong", "markup.underline", "module", "module.builtin",
  "number", "number.float", "operator", "property", "punctuation.bracket",
  "punctuation.delimiter", "punctuation.special", "string", "string.documentation",
  "string.escape", "string.regexp", "string.special", "string.special.path",
  "string.special.symbol", "string.special.url", "tag", "tag.attribute", "tag.builtin",
  "tag.delimiter", "type", "type.builtin", "type.definition", "variable", "variable.builtin",
  "variable.member", "variable.parameter", "variable.parameter.builtin",
];

/** The color keys native code defines, as the native table lists them. */
export const NATIVE_COLOR_KEYS: readonly string[] = [
  "background", "border", "border.hover", "breadcrumbs.active.foreground", "breadcrumbs.background", "breadcrumbs.foreground", "breadcrumbs.hover.background", "button.background", "button.hover.background",
  "button.primary.background", "button.primary.foreground", "button.primary.hover.background",
  "card.background", "card.focusedBorder", "diff.added", "diff.added.background",
  "diff.added.inline", "diff.modified", "diff.modified.background", "diff.removed", "diff.removed.background",
  "diff.removed.inline", "dropTarget.background", "editor.background", "editor.bar.background", "editor.bar.border", "editor.bracketMatch", "editor.cursor", "editor.findMatch", "editor.findMatchCurrent", "editor.findScope", "editor.foldPlaceholder", "editor.foreground", "editor.generated.detail", "editor.generated.heading",
  "editor.gutter.background", "editor.lineHighlight", "editor.lineNumber", "editor.lineNumber.active",
  "editor.markedText", "editor.ruler", "editor.selection", "editor.selectionHighlight", "editor.virtualText", "editor.virtualText.background", "editor.whitespace", "editor.whitespace.trailing", "editor.wordHighlight", "error", "graph.color0", "graph.color1", "graph.color2", "graph.color3", "graph.color4", "graph.color5", "graph.color6", "graph.color7", "gutter.annotation", "icon", "info", "input.background", "input.border", "input.focused.border", "keycap.background", "keycap.border", "keycap.foreground", "list.count.background", "list.group.foreground",
  "list.header.background", "list.hover.background", "list.match.foreground", "list.selected.background", "list.selected.foreground", "list.selected.inactive.background",
  "notification.background", "notification.border", "notification.description.foreground", "notification.error", "notification.foreground", "notification.info", "notification.warning",
  "popover.background", "popover.border",
  "project.color0", "project.color1", "project.color2", "project.color3", "project.color4", "project.color5", "project.color6", "project.color7", "project.color8", "project.color9", "scrim", "scrollbar.thumb",
  "statusBar.background", "statusBar.badge.foreground", "statusBar.border", "statusBar.foreground", "statusBar.item.hover.background", "stripe.selected.background", "stripe.separator", "stripe.shown.background", "success",
  "tab.accent", "tab.active.background", "tab.active.border", "tab.active.foreground", "tab.active.unfocused.background", "tab.active.unfocused.border", "tab.bar.background",
  "tab.inactive.background", "tab.inactive.foreground", "terminal.ansi.black",
  "terminal.ansi.blue", "terminal.ansi.brightBlack", "terminal.ansi.brightBlue",
  "terminal.ansi.brightCyan", "terminal.ansi.brightGreen", "terminal.ansi.brightMagenta",
  "terminal.ansi.brightRed", "terminal.ansi.brightWhite", "terminal.ansi.brightYellow",
  "terminal.ansi.cyan", "terminal.ansi.green", "terminal.ansi.magenta", "terminal.ansi.red",
  "terminal.ansi.white", "terminal.ansi.yellow", "terminal.background", "terminal.cursor",
  "terminal.foreground", "terminal.selection", "text", "text.accent", "text.muted", "toolbar.background", "warning", "window.background", "window.close.hover.foreground",
];

/** The native icon names; defining one is a DuplicateIcon. */
const NATIVE_ICON_NAMES = ["file", "folder", "folder.open", "symbol", "tree.collapsed", "tree.expanded", "fold.reveal-above", "fold.reveal-below", "fallback"];

/** The definition `name` has: an override, else the pack `icons.pack`
 * selects, else a package default; null for a native or unknown name. */
export function resolveIcon(name: string): Knot.IconDefinition | null {
  const overridden = [...state.iconOverrides].reverse().find((entry) => entry.name === name);
  if (overridden !== undefined) return overridden.definition;
  const selected = resolveSetting("icons.pack", settingScope(undefined));
  const pack = [...state.iconPacks].reverse().find((candidate) => candidate.name === selected);
  return pack?.icons[name] ?? state.iconDefaults.get(name) ?? null;
}

function checkedIcon(definition: Knot.IconDefinition): Knot.IconDefinition {
  const { svg, lucide, color } = definition as { svg?: string; lucide?: string; color?: string };
  if ((svg === undefined) === (lucide === undefined)) {
    throw new TypeError("an icon needs exactly one of svg and lucide");
  }
  if (color === "original" && svg === undefined) {
    throw new TypeError("only an svg icon can keep its original colors");
  }
  return definition;
}

/** Every live extension color definition, in definition order. */
export function colorDefinitions(): readonly Knot.ColorDefinition[] {
  return [...state.colors.values()];
}

function languageInfo(definition: Knot.LanguageDefinition): Knot.LanguageInfo {
  return {
    id: definition.id,
    name: definition.name,
    grammar: definition.grammar,
    fileExtensions: definition.fileExtensions ?? [],
    fileNames: definition.fileNames ?? [],
    interpreters: definition.interpreters ?? [],
  };
}

// Fills pattern lists and optional queries, as `languages.get` returns them.
function registeredLanguage(definition: Knot.LanguageDefinition): Knot.LanguageDefinition {
  return {
    ...definition,
    ...languageInfo(definition),
    queries: {
      highlights: definition.queries.highlights,
      injections: definition.queries.injections ?? "",
      indents: definition.queries.indents ?? "",
    },
  };
}

// Settings -----------------------------------------------------------------

const settingTypes: Record<Knot.SettingType, (value: unknown) => boolean> = {
  boolean: (value) => typeof value === "boolean",
  integer: (value) => Number.isSafeInteger(value),
  number: (value) => Number.isFinite(value),
  string: (value) => typeof value === "string",
  integers: (value) => Array.isArray(value) && value.every((item) => Number.isSafeInteger(item)),
  strings: (value) => Array.isArray(value) && value.every((item) => typeof item === "string"),
  integerOrString: (value) => Number.isSafeInteger(value) || typeof value === "string",
};

function settingScope(scope: Knot.SettingsScope | undefined) {
  return { language: scope?.language ?? null, view: scope?.view ?? null, document: scope?.document ?? null, path: scope?.path ?? null };
}

function sameScope(entry: FakeSettingValue, scope: ReturnType<typeof settingScope>) {
  return entry.language === scope.language && entry.view === scope.view && entry.document === scope.document && entry.path === scope.path;
}

// `*` stays within a folder and `**` crosses folders, `**/` also matching no folder; a trailing `/**` also matches nothing below.
function pathGlobMatches(glob: string, path: string): boolean {
  const star = (part: string) => part.split("*").map((piece) => piece.replace(/[.+^${}()|[\]\\?]/g, "\\$&")).join("[^/]*");
  const pattern = glob
    .split("**/")
    .map((section) => section.split("**").map(star).join(".*"))
    .join("(?:.*/)?");
  return new RegExp(`^${pattern}$`).test(path);
}

// The matching entry with the most facts wins, and the latest write wins a tie.
function resolveSetting(key: string, context: ReturnType<typeof settingScope>): Knot.JsonValue | undefined {
  const definition = state.settingDefinitions.get(key);
  if (definition === undefined) return undefined;
  let best: FakeSettingValue | undefined;
  let bestFacts = -1;
  for (const entry of state.settingValues) {
    if (entry.key !== key) continue;
    if (entry.language !== null && entry.language !== context.language) continue;
    if (entry.view !== null && entry.view !== context.view) continue;
    if (entry.document !== null && entry.document !== context.document) continue;
    if (entry.path !== null && (context.path === null || !pathGlobMatches(entry.path, context.path))) continue;
    const count =
      Number(entry.language !== null) + Number(entry.view !== null) + Number(entry.document !== null) + Number(entry.path !== null);
    if (count >= bestFacts) {
      best = entry;
      bestFacts = count;
    }
  }
  return best === undefined ? definition.default : best.value;
}

async function notifySetting(key: string) {
  for (const entry of [...state.settingListeners]) {
    if (entry.key === key) await entry.listener(key as Knot.SettingKey);
  }
}

/** The value a package wrote for exactly `key` in `scope`, defined or not; undefined when none. */
export function writtenSetting(key: string, scope: Knot.SettingsScope = {}): Knot.JsonValue | undefined {
  const facts = settingScope(scope);
  return state.settingValues.find((entry) => entry.key === key && sameScope(entry, facts))?.value;
}

/** The definitions packages made, keyed by setting key. */
export function settingDefinitions(): ReadonlyMap<string, Knot.SettingDefinition> {
  return state.settingDefinitions;
}

// The "knot" module --------------------------------------------------------

const LAYOUT: Knot.WindowLayout = {
  version: 3,
  geometry: null,
  center: null,
  tools: [],
  focused: null,
};

// The fake serves Knot's contracts under `knot:completion` and
// `knot:paste.<languageId>`, which a test calls through `contractClient`; it
// validates nothing and never asks them itself.
function knotContract(name: string, methods: string[]): any {
  return Object.freeze({ name, methods: Object.freeze({}), serve: bindContract(`knot:${name}`, methods).serve });
}

export const api: KnotApi = {
  completionContract: knotContract("completion", ["provideCompletions"]),
  pasteContract: (languageId) => {
    if (typeof languageId !== "string" || languageId === "") throw new TypeError("pasteContract requires a language ID");
    return knotContract(`paste.${languageId}`, ["providePaste"]);
  },
  documents: {
    track: async (listener) => {
      type Entry = { info: Knot.DocumentInfo; changed: Set<(...args: any[]) => unknown>; closed: Set<() => unknown> };
      const entries = new Map<string, Entry>();
      const open = async (info: Knot.DocumentInfo) => {
        const entry: Entry = { info, changed: new Set(), closed: new Set() };
        entries.set(info.id, entry);
        const subscribe = <F>(set: Set<F>) => (callback: F) => {
          set.add(callback);
          return disposers(async () => void set.delete(callback));
        };
        await listener(info, { onDidChange: subscribe(entry.changed), onDidClose: subscribe(entry.closed) } as Knot.TrackedDocument);
      };
      const close = async (id: string) => {
        const entry = entries.get(id);
        entries.delete(id);
        for (const callback of entry?.closed ?? []) await callback();
      };
      const handle = async (event: Knot.ApplicationEvent) => {
        if (event.type === "documentOpened" && !entries.has(event.document.id)) await open(event.document);
        else if (event.type === "documentChanged") {
          const entry = entries.get(event.document.id);
          if (entry === undefined) return open(event.document);
          const before = entry.info;
          entry.info = event.document;
          const same = before.kind === event.document.kind && before.resourceUri === event.document.resourceUri &&
            before.dirty === event.document.dirty && before.language === event.document.language;
          if (!same) for (const callback of entry.changed) await callback(event.document, before);
        } else if (event.type === "documentClosed") await close(event.document);
      };
      state.listeners.push(handle);
      for (const document of [...state.documents.values()]) await open(documentInfo(document));
      return disposers(async () => {
        state.listeners = state.listeners.filter((candidate) => candidate !== handle);
        for (const id of [...entries.keys()]) await close(id);
      });
    },
    list: async () => [...state.documents.values()].map(documentInfo),
    get: async (id) => {
      const document = state.documents.get(id);
      return document === undefined ? null : documentInfo(document);
    },
    open: async (uri, options = {}) => {
      maybeFail("documents.open");
      state.opens.push({ uri, options });
      let document = [...state.documents.values()].find((candidate) => candidate.resourceUri === uri);
      document ??= state.documents.get(addDocument({ uri, text: state.files.get(uri) ?? "" }))!;
      return presentIn(destinationWindow(options.target), document);
    },
    load: async (uri) => {
      maybeFail("documents.load");
      let document = [...state.documents.values()].find((candidate) => candidate.resourceUri === uri);
      document ??= state.documents.get(addDocument({ uri, text: state.files.get(uri) ?? "" }))!;
      return documentInfo(document);
    },
    createUntitled: notFaked("documents.createUntitled"),
    reload: notFaked("documents.reload"),
    save: notFaked("documents.save"),
    present: async (id, options = {}) => {
      maybeFail("documents.present");
      const document = state.documents.get(id);
      if (document === undefined) throw hostError("DocumentNotFound");
      return presentIn(destinationWindow(options.target), document);
    },
    setLanguage: async (id, language) => {
      const document = state.documents.get(id);
      if (document === undefined) throw hostError("DocumentNotFound");
      // The fake neither detects nor checks registration.
      document.language = language ?? "plaintext";
    },
    symbols: notFaked("documents.symbols"),
    textObjects: notFaked("documents.textObjects"),
    textObjectNeighbors: notFaked("documents.textObjectNeighbors"),
    onDidChangeSymbols: notFaked("documents.onDidChangeSymbols"),
  },
  languages: {
    // Queries are not compiled; product tests cover InvalidQuery.
    register: async (definition) => {
      if (!GRAMMARS.includes(definition.grammar)) throw hostError("UnknownGrammar");
      state.languages.push(definition);
      return {
        ...disposers(async () => {
          state.languages = state.languages.filter((candidate) => candidate !== definition);
        }),
      };
    },
    associate: async (id, patterns) => {
      const association = { id, patterns };
      state.associations.push(association);
      return {
        ...disposers(async () => {
          state.associations = state.associations.filter((candidate) => candidate !== association);
        }),
      };
    },
    get: async (id) => {
      const definition = [...state.languages].reverse().find((candidate) => candidate.id === id);
      return definition === undefined ? null : registeredLanguage(definition);
    },
    // Matches registered names and extensions; associations are not followed.
    forFile: async (uri) => {
      const name = uri.slice(uri.lastIndexOf("/") + 1);
      const claims = (definition: Knot.LanguageDefinition) =>
        definition.fileNames?.includes(name) === true || definition.fileExtensions?.some((extension) => name.endsWith(`.${extension}`)) === true;
      return [...state.languages].reverse().find(claims)?.id ?? "plaintext";
    },
    // Later registrations win, as in the native registry.
    list: async () => {
      const byId = new Map(state.languages.map((definition) => [definition.id, definition]));
      // Code-unit order, as the native registry sorts IDs, not locale order.
      return [...byId.values()]
        .map(languageInfo)
        .sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
    },
    grammars: async () => GRAMMARS,
  },
  // Values are kept in write order, so the latest entry wins a tie. The fake
  // keeps mismatching pending values rather than reporting them.
  settings: {
    define: async (definition) => {
      if (state.settingDefinitions.has(definition.key)) throw hostError("DuplicateSetting");
      state.settingDefinitions.set(definition.key, definition);
      const accepts = settingTypes[definition.type];
      state.settingValues = state.settingValues.filter(
        (entry) => entry.key !== definition.key || accepts(entry.value),
      );
    },
    set: async (keyOrValues: string | Partial<Knot.Settings>, valueOrScope?: unknown, scope?: Knot.SettingsScope) => {
      const values = (typeof keyOrValues === "string"
        ? { [keyOrValues]: valueOrScope }
        : keyOrValues) as Record<string, Knot.JsonValue>;
      const facts = settingScope(typeof keyOrValues === "string" ? scope : (valueOrScope as Knot.SettingsScope));
      for (const [key, value] of Object.entries(values)) {
        const definition = state.settingDefinitions.get(key);
        if (definition !== undefined && !settingTypes[definition.type](value)) {
          throw hostError("SettingTypeMismatch");
        }
      }
      for (const [key, value] of Object.entries(values)) {
        state.settingValues = state.settingValues.filter((entry) => entry.key !== key || !sameScope(entry, facts));
        state.settingValues.push({ key, ...facts, value: json(value) });
        await notifySetting(key);
      }
    },
    get: async (key, facts) => resolveSetting(key, settingScope(facts)) as never,
    reset: async (key, scope) => {
      const facts = settingScope(scope);
      const before = state.settingValues.length;
      state.settingValues = state.settingValues.filter((entry) => entry.key !== key || !sameScope(entry, facts));
      if (state.settingValues.length !== before) await notifySetting(key);
    },
    observe: async (key, listener) => {
      const entry = { key, listener };
      state.settingListeners.push(entry);
      return {
        ...disposers(async () => {
          state.settingListeners = state.settingListeners.filter((candidate) => candidate !== entry);
        }),
      };
    },
  },
  // The fake neither validates colors nor selects a theme.
  themes: {
    register: async (definition) => {
      const unknown = Object.keys(definition.syntax ?? {}).find((name) =>
        !CAPTURE_NAMES.some((capture) => capture === name || capture.startsWith(`${name}.`)));
      if (unknown !== undefined) throw hostError("UnknownCapture");
      state.themes.push(definition);
      return {
        ...disposers(async () => {
          state.themes = state.themes.filter((candidate) => candidate !== definition);
        }),
      };
    },
    // Later registrations win, as in the native registry.
    get: async (name) => {
      const definition = [...state.themes].reverse().find((candidate) => candidate.name === name);
      return definition === undefined
        ? null
        : {
            ...definition,
            colors: definition.colors ?? {},
            syntax: definition.syntax ?? {},
            chrome: definition.chrome ?? {},
          };
    },
    list: async () => {
      const byName = new Map(state.themes.map((definition) => [definition.name, definition.appearance]));
      return [...byName]
        .map(([name, appearance]) => ({ name, appearance }))
        .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    },
    defineColor: async (definition) => {
      if (NATIVE_COLOR_KEYS.includes(definition.key) || state.colors.has(definition.key)) {
        throw hostError("DuplicateColor");
      }
      state.colors.set(definition.key, definition);
    },
  },
  icons: {
    define: async (name, definition) => {
      if (NATIVE_ICON_NAMES.includes(name) || state.iconDefaults.has(name)) throw hostError("DuplicateIcon");
      state.iconDefaults.set(name, checkedIcon(definition));
    },
    override: async (name, definition) => {
      const entry = { name, definition: checkedIcon(definition) };
      state.iconOverrides.push(entry);
      return {
        ...disposers(async () => {
          state.iconOverrides = state.iconOverrides.filter((candidate) => candidate !== entry);
        }),
      };
    },
    associate: async () => {
      return disposers(async () => {});
    },
    registerPack: async (pack) => {
      for (const definition of Object.values(pack.icons)) checkedIcon(definition);
      state.iconPacks.push(pack);
      return {
        ...disposers(async () => {
          state.iconPacks = state.iconPacks.filter((candidate) => candidate !== pack);
        }),
      };
    },
    listPacks: async () => [...new Set(state.iconPacks.map((pack) => pack.name))].sort(),
  },
  windows: {
    list: async () => state.windows.map(windowInfo),
    findView: (window, target) => {
      if ((target as { window: unknown }).window !== window.target) return null;
      for (const pane of window.panes) {
        for (const tab of pane.tabs) {
          const path = viewPath(tab.root, target as Knot.ViewNodeTarget);
          if (tab.target === target) return { view: tab.root, parents: [], tab, pane };
          if (path !== null) {
            return { view: path[path.length - 1]!, parents: path.slice(0, -1).reverse(), tab, pane };
          }
        }
      }
      const unlisted = unlistedComposites.get(target);
      if (unlisted === undefined || unlisted.closed) return null;
      const view = { target, kind: "composite", children: [], document: null, buffer: null, language: null } as unknown as Knot.ViewNodeInfo;
      const tab = { target, kind: "composite", root: view, document: null, buffer: null, tool: null, directory: null } as unknown as Knot.PresentationInfo;
      return { view, parents: [], tab, pane: window.panes[0]! };
    },
    get: async (target) => {
      const window = state.windows.find((candidate) => candidate.target === target);
      return window === undefined ? null : windowInfo(window);
    },
    open: async (options = {}) => {
      maybeFail("windows.open");
      const target = openWindow({ roots: options.roots ?? [] });
      state.focused = target;
      return windowInfo(fakeWindow(target));
    },
    focus: async (target) => {
      fakeWindow(target);
      state.focused = target;
    },
    setTitle: async (text, { window }) => {
      fakeWindow(window);
      if (text === null) state.windowTitles.delete(window);
      else state.windowTitles.set(window, text);
    },
    setAccent: async (color, { window }) => {
      fakeWindow(window);
      if (color === null) state.windowAccents.delete(window);
      else state.windowAccents.set(window, color);
    },
  },
  folderConfig: { root: async () => null },
  workspaces: {
    get: async (target) => {
      const window = state.windows.find((candidate) => candidate.target === target);
      return window === undefined ? null : workspaceInfo(window);
    },
    openFolder: async (uri, options = {}) => {
      maybeFail("workspaces.openFolder");
      const target = options.target ?? state.windows[0]?.target;
      if (target === undefined) throw hostError("ContextUnavailable");
      return setRoots(target, [uri]);
    },
    replaceRoots: async (roots, options = {}) => {
      maybeFail("workspaces.replaceRoots");
      const target = options.target ?? state.windows[0]?.target;
      if (target === undefined) throw hostError("ContextUnavailable");
      return setRoots(target, roots);
    },
    pickFolder: async (options) => prompt("pickFolder", options),
    isTrusted: async (uri) => isTrusted(uri),
    // The fake user answers a trust request with the decision setTrusted made.
    requestTrust: async (uri, options) => {
      state.trustRequests.push({ uri, target: options?.target });
      return isTrusted(uri);
    },
  },
  completion: {
    match: async (query, candidates) => matchCandidates(query, candidates),
  },
  files: {
    readText: async (uri) => {
      maybeFail("files.readText");
      const checked = checkedFileUri(uri);
      const kind = fileKind(checked);
      if (kind === null) throw hostError("ResourceNotFound");
      if (kind === "directory") throw hostError("ResourceWrongKind");
      return state.files.get(checked)!.replace(/^\uFEFF/, "");
    },
    list: async (uri) => {
      maybeFail("files.list");
      const checked = checkedFileUri(uri);
      const kind = fileKind(checked);
      if (kind === null) throw hostError("ResourceNotFound");
      if (kind === "file") throw hostError("ResourceWrongKind");
      const entries = new Map<string, Knot.FileEntry>();
      for (const file of state.files.keys()) {
        if (!file.startsWith(`${checked}/`)) continue;
        const name = file.slice(checked.length + 1).split("/")[0]!;
        const child = `${checked}/${name}`;
        entries.set(name, { uri: child, name, kind: fileKind(child)!, ignored: false });
      }
      return [...entries.values()];
    },
    search: async (uri, query, options) => {
      maybeFail("files.search");
      const paths: { uri: string; directory: string; path: string }[] = [];
      for (const searched of typeof uri === "string" ? [uri] : uri) {
        const checked = checkedFileUri(searched);
        const kind = fileKind(checked);
        if (kind === null) throw hostError("ResourceNotFound");
        if (kind === "file") throw hostError("ResourceWrongKind");
        paths.push(
          ...[...state.files.keys()]
            .filter((file) => file.startsWith(`${checked}/`))
            .map((file) => ({ uri: file, directory: checked, path: file.slice(checked.length + 1) }))
            .sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0)),
        );
      }
      const limit = options?.limit ?? 100;
      const matched = matchCandidates(query, paths.map((file) => file.path));
      return {
        results: matched.slice(0, limit).map(({ index, ranges }) => {
          const file = paths[index]!;
          return { ...file, name: file.path.slice(file.path.lastIndexOf("/") + 1), ranges };
        }),
        more: matched.length > limit,
      };
    },
    searchText: notFaked("files.searchText"),
    isIgnored: notFaked("files.isIgnored"),
    watch: async (uri, listener) => {
      maybeFail("files.watch");
      const checked = checkedFileUri(uri);
      if (fileKind(checked) === null) throw hostError("ResourceNotFound");
      const entry = { uri: checked, index: false, listener };
      state.fileWatches.push(entry);
      return {
        ...disposers(async () => {
          state.fileWatches = state.fileWatches.filter((candidate) => candidate !== entry);
        }),
      };
    },
    onIndexChanged: async (root, listener) => {
      maybeFail("files.onIndexChanged");
      const checked = checkedFileUri(root);
      if (fileKind(checked) !== "directory") throw hostError("ProviderFailure");
      const entry = { uri: checked, index: true, listener };
      state.fileWatches.push(entry);
      return {
        ...disposers(async () => {
          state.fileWatches = state.fileWatches.filter((candidate) => candidate !== entry);
        }),
      };
    },
    stat: async (uri) => {
      maybeFail("files.stat");
      const checked = checkedFileUri(uri);
      const kind = fileKind(checked);
      return kind === null ? null : { kind, version: state.fileVersions.get(checked) ?? null };
    },
    writeText: async (uri, text) => {
      maybeFail("files.writeText");
      const checked = checkedFileUri(uri);
      if (fileKind(checked) === "directory") throw hostError("ResourceWrongKind");
      makeParents(checked);
      seedFile(checked, text);
      return checked;
    },
    createFile: async (uri) => {
      maybeFail("files.createFile");
      const checked = checkedFileUri(uri);
      if (fileKind(checked) !== null) throw hostError("ResourceAlreadyExists");
      makeParents(checked);
      seedFile(checked, "");
      return checked;
    },
    createDirectory: async (uri) => {
      maybeFail("files.createDirectory");
      const checked = checkedFileUri(uri);
      if (fileKind(checked) !== null) throw hostError("ResourceAlreadyExists");
      makeParents(checked);
      state.directories.add(checked);
      return checked;
    },
    rename: async (from, to) => {
      maybeFail("files.rename");
      const source = checkedFileUri(from);
      const target = checkedFileUri(to);
      if (fileKind(source) === null) throw hostError("ResourceNotFound");
      if (fileKind(target) !== null) throw hostError("ResourceAlreadyExists");
      makeParents(target);
      for (const stored of storedUnder(source)) {
        const moved = target + stored.slice(source.length);
        if (state.files.has(stored)) {
          state.files.set(moved, state.files.get(stored)!);
          state.fileVersions.set(moved, state.fileVersions.get(stored)!);
          state.files.delete(stored);
          state.fileVersions.delete(stored);
        } else {
          state.directories.delete(stored);
          state.directories.add(moved);
        }
      }
      return target;
    },
    copy: async (from, to) => {
      maybeFail("files.copy");
      const source = checkedFileUri(from);
      const target = checkedFileUri(to);
      if (fileKind(source) === null) throw hostError("ResourceNotFound");
      if (fileKind(target) !== null) throw hostError("ResourceAlreadyExists");
      makeParents(target);
      for (const stored of storedUnder(source)) {
        const copied = target + stored.slice(source.length);
        if (state.files.has(stored)) storeFile(copied, state.files.get(stored)!);
        else state.directories.add(copied);
      }
      return target;
    },
    reveal: async (uri) => {
      maybeFail("files.reveal");
      state.revealed.push(checkedFileUri(uri));
    },
    delete: async (uri) => {
      maybeFail("files.delete");
      const checked = checkedFileUri(uri);
      if (fileKind(checked) === null) throw hostError("ResourceNotFound");
      for (const stored of storedUnder(checked)) {
        state.files.delete(stored);
        state.fileVersions.delete(stored);
        state.directories.delete(stored);
      }
    },
  },
  terminals: {
    open: async (options = {}) => {
      state.terminalOpens.push(options);
      return undefined as never;
    },
  },
  processes: {
    run: notFaked("processes.run"),
    spawn: notFaked("processes.spawn"),
  },
  decorations: {
    createSource: async () => {
      const entries = new Map<string, Knot.ResourceDecoration>();
      state.decorationSources.push(entries);
      let live = true;
      const assertLive = () => {
        if (!live) throw hostError("OwnershipDisposed");
      };
      return {
        set: async (decorations) => {
          assertLive();
          if (decorations === null || typeof decorations !== "object" || Array.isArray(decorations)) {
            throw new TypeError("decorations must be an object of URIs");
          }
          const checked = Object.entries(decorations).map(([uri, decoration]) => {
            const key = checkedFileUri(uri);
            if (decoration === null) return [key, null] as const;
            const badge = decoration.badge;
            if (badge !== undefined) {
              if ("icon" in badge ? badge.icon.length === 0 : [...new Intl.Segmenter().segment(badge.text)].length > 2 || badge.text.length === 0) {
                throw new TypeError("invalid decoration badge");
              }
            }
            return [key, { ...decoration }] as const;
          });
          for (const [key, decoration] of checked) {
            if (decoration === null) entries.delete(key);
            else entries.set(key, decoration);
          }
        },
        clear: async () => {
          assertLive();
          entries.clear();
        },
        ...disposers(async () => {
          live = false;
          state.decorationSources = state.decorationSources.filter((source) => source !== entries);
        }),
      };
    },
  },
  menus: {
    add: async (location, item) => {
      if (!["tab", "content", "resource", "menubar.file", "menubar.edit", "menubar.view", "menubar.go"].includes(location)) {
        throw new TypeError(`unknown menu location: ${String(location)}`);
      }
      if (location.startsWith("menubar.") && (item.view !== undefined || item.context !== undefined || item.when !== undefined)) {
        throw new TypeError("menu bar items take no view, context, or when");
      }
      if (item.context !== undefined && item.view === undefined) {
        throw new TypeError("a menu item context needs a view");
      }
      const entry: FakeMenuItem = { location, item: { ...item } };
      state.menuItems.push(entry);
      return {
        ...disposers(async () => {
          state.menuItems = state.menuItems.filter((candidate) => candidate !== entry);
        }),
      };
    },
  },
  web: {
    create: async (options) => {
      if (typeof options !== "object" || options === null || typeof options.html !== "string") {
        throw new TypeError("web view html must be text");
      }
      const live = () => { if (!webViews.get(view)) throw hostError("WebViewClosed"); };
      const fake: FakePage = { options, posts: [], listeners: new Set() };
      const view: Knot.ExtensionWebView = Object.freeze({
        setHtml: async (html: string) => {
          if (typeof html !== "string") throw new TypeError("web view html must be text");
          live();
        },
        post: async (message: Knot.JsonValue) => {
          live();
          fake.posts.push(JSON.parse(JSON.stringify(message)));
        },
        onMessage: (listener: (message: Knot.JsonValue) => void | Promise<void>) => {
          fake.listeners.add(listener);
          return disposers(async () => { fake.listeners.delete(listener); });
        },
        onLink: () => disposers(async () => {}),
        [Symbol.asyncDispose]: async () => {
          webViews.set(view, false);
          fake.listeners.clear();
        },
      });
      webViews.set(view, true);
      webPages.set(view, fake);
      return view;
    },
  },
  buffers: {
    // The fake persists no text, so a persisted buffer starts empty.
    create: async (options = {}) => {
      const document: FakeDocument = {
        id: nextId("buffer") as Knot.DocumentId,
        title: "",
        kind: "untitled",
        resourceUri: null,
        dirty: false,
        revision: 0,
        text: options.text ?? "",
        language: options.language ?? "plaintext",
      };
      state.bufferDocuments.set(document.id, document);
      const result = faked<Knot.ExtensionBuffer>("buffer", {
        ...bufferMembers(document),
        setText: async (text: string) => {
          document.text = text;
          document.revision += 1;
        },
        [Symbol.asyncDispose]: async () => {},
      });
      bufferDocuments.set(result, document);
      return result;
    },
  },
  storage: {
    read: async (key) => {
      maybeFail("storage.read");
      const value = state.records.get(key);
      return value === undefined ? { found: false } : { found: true, value: JSON.parse(value) };
    },
    write: async (key, value) => {
      maybeFail("storage.write");
      state.records.set(key, JSON.stringify(json(value)));
    },
    delete: async (key) => {
      maybeFail("storage.delete");
      state.records.delete(key);
    },
    list: async () => [...state.records.keys()].sort(),
  },
  history: {
    recent: async (name) => recentIds(name),
    record: async (name, id) => {
      state.records.set(`history/${name}`, JSON.stringify([id, ...recentIds(name).filter((other) => other !== id)].slice(0, 50)));
    },
    forget: async (name, id) => {
      if (id === undefined) state.records.delete(`history/${name}`);
      else state.records.set(`history/${name}`, JSON.stringify(recentIds(name).filter((other) => other !== id)));
    },
    order: async (name: string, items: readonly unknown[], key?: (item: never) => string) => {
      const places = new Map(recentIds(name).map((id, place) => [id, place]));
      const lookup = key ?? ((item: { id: string }) => item.id);
      const recent: [number, unknown][] = [];
      const rest: unknown[] = [];
      for (const item of items) {
        const place = places.get((lookup as (item: unknown) => string)(item));
        if (place === undefined) rest.push(item);
        else recent.push([place, item]);
      }
      recent.sort((left, right) => left[0] - right[0]);
      return [...recent.map(([, item]) => item), ...rest];
    },
  },
  recovery: {
    list: async () => [...state.captures.values()].reverse().map(({ text: _text, ...capture }) => capture),
    retain: async (id) => {
      maybeFail("recovery.retain");
      const document = state.documents.get(id);
      if (document === undefined) throw hostError("DocumentNotFound");
      const capture = {
        id: nextId("capture") as Knot.CaptureId,
        document: id,
        title: document.title,
        kind: document.kind,
        resourceUri: document.resourceUri,
        capturedAt: Date.now(),
        text: document.text,
      };
      state.captures.set(capture.id, capture);
      const { text: _text, ...retained } = capture;
      return retained;
    },
    release: async (id) => {
      maybeFail("recovery.release");
      return state.captures.delete(id);
    },
    restore: notFaked("recovery.restore"),
  },
  workbench: {
    observe: async (listener) => {
      state.listeners.push(listener);
      return {
        snapshot: {
          documents: [...state.documents.values()].map(documentInfo),
          windows: state.windows.map(windowInfo),
          activeWindow: state.focused,
          activeTarget:
            state.windows.find((window) => window.target === state.focused)?.tabs[
              state.windows.find((window) => window.target === state.focused)!.selected
            ]?.target ?? null,
          notifications: [...state.notices],
          launched: state.launched,
        },
        watermark: state.sequence,
        ...disposers(async () => {
          state.listeners = state.listeners.filter((candidate) => candidate !== listener);
        }),
      };
    },
    close: notFaked("workbench.close"),
    openModal: notFaked("workbench.openModal"),
    registerComposite: async (contribution) => {
      const id = contribution.id;
      if (id.length === 0 || id.startsWith("knot.") || /\s/.test(id)) throw hostError("InvalidViewId");
      if (state.compositeKinds.has(id)) throw hostError("ViewIdInUse");
      state.compositeKinds.add(id);
      let disposed = false;
      const instances: FakeComposite[] = [];
      return {
        id,
        open: async (options) => {
          if (disposed) throw hostError("OwnershipDisposed");
          if (!hasView(options.layout)) throw new TypeError("composite layout needs a view");
          checkEmbedded(options.layout, state.views);
          checkConnectors(options.layout);
          const window = destinationWindow(options.target);
          const composite: FakeComposite = {
            kind: id,
            options,
            tab: {
              title: options.title,
              icon: options.icon ?? null,
              resource: options.resource ?? null,
              toolbar: options.toolbar ?? [],
            },
            scrollLink: options.scrollLink ?? null,
            layout: options.layout,
            kept: options.preview !== true,
            closed: false,
          };
          state.composites.push(composite);
          instances.push(composite);
          const target = { window: window.target, pane: window.pane } as unknown as Knot.ViewTarget;
          compositeTargets.set(composite, target);
          // A layout with an editor on an extension buffer shows as a tab of
          // the window, its editor the first such member.
          const shown = editorBuffers(options.layout)[0];
          if (shown !== undefined) {
            present(window.target, shown.id);
            const tab = window.tabs.at(-1)!;
            tab.target = target;
            tab.composite = { window: window.target } as unknown as Knot.ViewNodeTarget;
            compositeTabs.set(composite, target);
          } else {
            unlistedComposites.set(target, composite);
          }
          const close = async () => {
            closeCompositeTab(composite);
            return { kind: "closed" } as const;
          };
          return {
            target,
            update: async (changes) => {
              if (composite.closed) throw hostError("InvalidTarget");
              if (changes.layout !== undefined) {
                if (!hasView(changes.layout)) throw new TypeError("composite layout needs a view");
                checkEmbedded(changes.layout, state.views);
                checkConnectors(changes.layout);
                composite.layout = changes.layout;
              }
              composite.tab = {
                title: changes.title ?? composite.tab.title,
                icon: changes.icon === undefined ? composite.tab.icon : changes.icon,
                resource: changes.resource === undefined ? composite.tab.resource : changes.resource,
                toolbar: changes.toolbar ?? composite.tab.toolbar,
              };
              if (changes.scrollLink !== undefined) composite.scrollLink = changes.scrollLink;
            },
            currentTarget: async () => (composite.closed ? null : target),
            keep: async () => {
              if (composite.closed) throw hostError("InvalidTarget");
              composite.kept = true;
            },
            activate: async () => {
              if (composite.closed) throw hostError("InvalidTarget");
            },
            close,
            [Symbol.asyncDispose]: async () => void (await close()),
          };
        },
        [Symbol.asyncDispose]: async () => {
          disposed = true;
          state.compositeKinds.delete(id);
          for (const instance of instances) instance.closed = true;
        },
      };
    },
    editor: notFaked("workbench.editor"),
    replaceWindows: notFaked("workbench.replaceWindows"),
    // A fixed layout, which the fake never restores.
    captureLayout: async (target) => {
      fakeWindow(target);
      return LAYOUT;
    },
    lastFocusedDocument: async () => null,
    registerView: async (contribution) => {
      if (state.views.has(contribution.id)) throw hostError("ViewIdInUse");
      if (contribution.placement?.location === "emptyCenter") {
        if (contribution.content?.kind !== "layout") {
          throw new TypeError("the emptyCenter placement applies only to layout content");
        }
        if ([...state.views.values()].some((view) => view.contribution.placement?.location === "emptyCenter")) {
          throw hostError("EmptyCenterInUse");
        }
      }
      const registered: FakeView = {
        contribution,
        visible: contribution.placement?.visible ?? true,
        badge: null,
        actions: (contribution as { actions?: readonly Knot.TreeAction[] }).actions ?? [],
        invalidations: 0,
        invalidated: [],
        reveals: [],
        selectionListeners: new Set(),
        shownListeners: new Map(),
        shownIn: new Map(),
        focuses: [],
        layout: null,
        toolbar: [],
        updates: [],
      };
      state.views.set(contribution.id, registered);
      return {
        id: contribution.id,
        show: (window) => showView(registered, true, window),
        hide: (window) => showView(registered, false, window),
        focus: async (window, options) => {
          registered.focuses.push(options?.member ?? null);
          await showView(registered, true, window);
        },
        toggle: (window) => showView(registered, !(window === undefined ? registered.visible : shownIn(registered, window)), window),
        setBadge: async (badge) => {
          registered.badge = badge;
        },
        setActions: async (actions) => {
          registered.actions = [...actions];
        },
        invalidate: async (parent, window, key) => {
          registered.invalidations += 1;
          registered.invalidated.push({ parent: parent ?? null, window, ...(key === undefined ? {} : { key }) });
        },
        reveal: async (idPath) => {
          registered.reveals.push([...idPath]);
        },
        onDidChangeSelection: async (listener) => {
          if (contribution.content?.kind !== "tree") throw hostError("ContentKindMismatch");
          registered.selectionListeners.add(listener);
          return disposers(async () => {
            registered.selectionListeners.delete(listener);
          });
        },
        onDidChangeShown: async (given) => {
          if (contribution.embedded === true || contribution.placement?.location === "emptyCenter") {
            throw hostError("ContentKindMismatch");
          }
          const listener = (change: Knot.ViewShown) => given(change);
          registered.shownListeners.set(listener, new Set());
          await reportShown(registered);
          return disposers(async () => {
            registered.shownListeners.delete(listener);
          });
        },
        editLabel: (id, options) => editTree("editLabel", id, options),
        editNewItem: (parentId, options) => editTree("editNewItem", parentId, options),
        update: async (changes, options) => {
          if (contribution.content?.kind !== "layout") throw hostError("ContentKindMismatch");
          if (changes.layout !== undefined) {
            if (!hasView(changes.layout)) throw new TypeError("composite layout needs a view");
            checkEmbedded(changes.layout, state.views);
            checkConnectors(changes.layout);
            if (options?.window === undefined && hasWebView(changes.layout)) {
              throw new TypeError("a layout with a web view must name a window");
            }
          }
          registered.updates.push({ ...changes, window: options?.window });
          if (options?.window === undefined) {
            registered.layout = changes.layout ?? registered.layout;
            registered.toolbar = changes.toolbar ?? registered.toolbar;
          }
        },
        ...disposers(async () => {
          state.views.delete(contribution.id);
          registered.selectionListeners.clear();
          registered.shownListeners.clear();
        }),
      };
    },
    showPicker: async (options) => {
      const answered = prompt("showPicker", options);
      const result = (answered.kind === "dismissed" ? answered : { ...answered, path: answered.path ?? [] }) as Knot.PickerResult;
      const highlights = state.pickerHighlights;
      state.pickerHighlights = [];
      const accepted = state.pickerCommandRows;
      state.pickerCommandRows = [];
      const asks = state.pickerQueries;
      state.pickerQueries = [];
      if (options.onQuery !== undefined) {
        const onQuery = options.onQuery;
        let text = "";
        let tab = options.initialTab ?? options.tabs?.[0]?.id ?? null;
        const toggled = Object.freeze((options.toggles ?? []).filter((toggle) => toggle.toggled === true).map((toggle) => toggle.id));
        // Reads the answers to one query.
        const ask = async () => {
          const answered = await onQuery(text, tab, toggled);
          if (!(Symbol.asyncIterator in answered)) {
            take(answered);
            return;
          }
          let any = false;
          for await (const answer of answered) {
            any = true;
            if (take(answer)) return;
          }
          if (!any) take([]);
        };
        // Records an answer and tells whether it switched the tab.
        const take = (answer: readonly Knot.PickerRow[] | Knot.PickerAnswer) => {
          const rows = "rows" in answer ? answer.rows : answer;
          state.pickerRows.push(rows);
          const named = "rows" in answer ? answer.tab : null;
          const switched = named != null && named !== tab && options.tabs?.some((candidate) => candidate.id === named) === true;
          if (switched) tab = named;
          state.pickerTabs.push(tab);
          return switched;
        };
        await ask();
        for (const next of asks) {
          if ("query" in next) text = next.query;
          else tab = next.tab;
          await ask();
        }
      }
      if (options.onHighlight !== undefined) {
        for (const id of highlights) await options.onHighlight(id, []);
      }
      const shown = options.onQuery === undefined ? options.items : state.pickerRows.at(-1);
      for (const id of accepted) {
        const command = shown?.find((row) => row.id === id)?.command;
        if (command == null) throw new Error(`no picker row ${id} with a command`);
        await options.onCommand?.(id, []);
        await run(command, options.target === undefined ? {} : { window: options.target });
      }
      return result;
    },
    showInput: async (options) => {
      const result = prompt("showInput", options);
      const values = [options.value ?? "", ...state.inputValues];
      state.inputValues = [];
      if (options.onChange !== undefined) {
        for (const value of values) {
          const result = await options.onChange(value);
          const feedback = typeof result === "string" ? { message: result } : (result ?? {});
          state.inputMessages.push(feedback.message ?? null);
          state.inputFeedback.push(feedback.items ?? []);
        }
      }
      return result;
    },
    showConfirmation: async (options) => prompt("showConfirmation", options),
    showNotice: async (options) => {
      const severity = options.severity ?? "info";
      const notice: Knot.Notice = {
        id: state.nextNotice++,
        message: options.message,
        title: options.title ?? null,
        severity,
        autoDismiss: options.autoDismiss ?? severity === "info",
        actions: (options.actions ?? []).map((action) => ({
          title: action.title,
          command: action.command.name,
          arguments: action.command.arguments ?? null,
        })),
        target: options.target ?? null,
        source: "test",
        time: Date.now(),
        read: false,
      };
      state.notices.push(notice);
      await noticesChanged();
      return notice.id;
    },
    showMessage: async (text, options) => {
      state.messages.push({ text, target: options?.target ?? null });
    },
    markNotificationsRead: async (ids) => {
      state.notices = state.notices.map((notice) => (ids.includes(notice.id) ? { ...notice, read: true } : notice));
      await noticesChanged();
    },
    dismissNotification: async (id) => {
      state.notices = state.notices.filter((notice) => notice.id !== id);
      await noticesChanged();
    },
    clearNotifications: async () => {
      state.notices = [];
      await noticesChanged();
    },
    registerStatusItem: async (id, options) => {
      const entry: FakeStatusItem = { id, value: { ...options }, windows: new Map() };
      state.statusItems.push(entry);
      let live = true;
      return {
        id,
        update: async (next: Knot.StatusItemOptions | null, scope?: { readonly window: Knot.WindowTarget }) => {
          if (!live || !state.statusItems.includes(entry)) throw hostError("StatusItemRegistrationNotFound");
          if (scope === undefined) {
            entry.value = { ...next! };
          } else if (next === null) {
            entry.windows.delete(scope.window);
          } else {
            entry.windows.set(scope.window, { ...next });
          }
        },
        ...disposers(async () => {
          live = false;
          state.statusItems = state.statusItems.filter((candidate) => candidate !== entry);
        }),
      };
    },
    selectedTreeItem: async () => state.selectedTreeItem,
    readClipboardText: async () => state.clipboard,
    writeClipboardText: async (text) => {
      state.clipboard = text;
    },
    setKeyContext: async () => {},
    openExternal: async (url) => {
      if (typeof url !== "string" || !/^(https?|mailto):/i.test(url)) {
        throw new TypeError("url must be an http, https, or mailto URL");
      }
    },
  },
  commands: {
    register: async (name, handler, options) => {
      if (state.commands.has(name)) throw hostError("CommandNameInUse");
      state.commandOptions.set(name, options ?? {});
      state.commands.set(name, handler);
      return {
        ...disposers(async () => {
          state.commands.delete(name);
          state.commandOptions.delete(name);
        }),
      };
    },
    registerForView: async (viewKind, name, handler) => {
      state.viewCommands.set(`${viewKind}:${name}`, handler);
      return {
        ...disposers(async () => {
          state.viewCommands.delete(`${viewKind}:${name}`);
        }),
      };
    },
    list: async (view) =>
      [...state.commands.keys()]
        .filter((name) => state.commandOptions.get(name)?.palette !== false)
        .map((name) => {
          const options = state.commandOptions.get(name);
          return {
            name,
            title: options?.title ?? name,
            description: options?.description ?? null,
            keywords: options?.keywords ?? [],
            icon: options?.icon ?? null,
            key: state.commandKeys.get(`${view === undefined ? "" : "view"}:${name}`) ?? null,
            opens: options?.opens ?? false,
          };
        })
        .sort((left, right) => left.title.localeCompare(right.title)),
    invoke: async (name, args = null) => {
      const handler = state.commands.get(name);
      const window = state.windows[0]?.target;
      if (handler === undefined || window === undefined) return { kind: "unavailable" };
      try {
        await handler(context(window, args, null));
        return { kind: "completed" };
      } catch (error) {
        const message = error instanceof Error ? error.message : String(error);
        if (error instanceof Unavailable) return { kind: "unavailable" };
        return error instanceof InvalidArguments
          ? { kind: "invalidArgument", message }
          : { kind: "handlerFailure", message };
      }
    },
    invalidArguments: (message) => {
      throw new InvalidArguments(message);
    },
    unavailable: () => {
      throw new Unavailable("command unavailable");
    },
  },
  editor: {
    activeBuffer: notFaked("editor.activeBuffer"),
  },
  // The fake records bindings without resolving or validating them, selects
  // no preset, and does not know the native Knot preset's bindings.
  keymaps: {
    bind: (key, command, options) => {
      state.bindings.push({ key, command, view: options?.view ?? null, context: options?.context ?? null });
    },
    unbind: notFaked("keymaps.unbind"),
    bindText: (command, options) => {
      state.bindings.push({ key: null, command, view: options?.view ?? null, context: options?.context ?? null });
    },
    unbindText: notFaked("keymaps.unbindText"),
    registerPreset: async (definition) => {
      if (definition.name === "knot") throw new TypeError("the knot keymap preset cannot be replaced");
      state.keymapPresets.push(definition);
      return {
        ...disposers(async () => {
          state.keymapPresets = state.keymapPresets.filter((candidate) => candidate !== definition);
        }),
      };
    },
    // Later registrations win, as in the native registry.
    getPreset: async (name) => {
      if (name === "knot") return notFaked("keymaps.getPreset(\"knot\")")();
      const definition = [...state.keymapPresets].reverse().find((candidate) => candidate.name === name);
      return definition === undefined
        ? null
        : {
          name: definition.name,
          title: definition.title ?? definition.name,
          bindings: definition.bindings.map((binding) => ({
            key: binding.key,
            command: binding.command === null
              ? null
              : typeof binding.command === "string"
              ? { name: binding.command, arguments: null }
              : { name: binding.command.name, arguments: binding.command.arguments ?? null },
            view: binding.view ?? null,
            context: binding.context ?? null,
          })),
        };
    },
    listPresets: async () => {
      const byName = new Map([["knot", "Knot"]]);
      for (const definition of state.keymapPresets) byName.set(definition.name, definition.title ?? definition.name);
      return [...byName]
        .map(([name, title]) => ({ name, title }))
        .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    },
  },
  diff: notFaked("diff"),
  platform: "macos",
  /** The fake home directory URI; tests set it with `setHomeUri`. */
  get homeUri(): string | null {
    return homeUri;
  },
};
