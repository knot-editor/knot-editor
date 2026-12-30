// Generated from the Rust argument structs by `just operation-types`. After
// changing a struct, run it before using the change in the facade, whose type
// check would otherwise fail the build that generates this file.

type DestinationWindow = {
  roots: ReadonlyArray<string>;
  entries: ReadonlyArray<SessionEntry>;
  selected?: number | null | undefined;
  layout?: unknown | null | undefined;
};

type DocumentDestination = { kind: "window"; window: string } | { kind: "pane" } & PaneTarget | { kind: "view" } & PresentationTarget;

type DocumentSelection = {
  anchor: number;
  caret: number;
};

type IconRef = string | { file: string } | { folder: string };

type PaneTarget = { window: string; workbench: string; pane: string };

type PickerAction = {
  id: string;
  label: string;
  icon?: IconRef | null | undefined;
};

type PickerBadge = {
  text: string;
  color: string;
};

type PickerItem = {
  id: string;
  label: string;
  description?: string | null | undefined;
  detail?: string | null | undefined;
  hint?: string | null | undefined;
  icon?: IconRef | null | undefined;
  selected?: boolean | null | undefined;
  tabs?: ReadonlyArray<string> | null | undefined;
  section?: string | null | undefined;
  badge?: PickerBadge | null | undefined;
  disabled?: boolean | null | undefined;
  actions?: ReadonlyArray<string> | null | undefined;
  opens?: boolean | null | undefined;
  command?: string | null | undefined;
};

type PickerLevel = {
  title: string;
  items?: ReadonlyArray<PickerItem> | null | undefined;
  queried?: boolean | null | undefined;
  tabs?: ReadonlyArray<PickerTab> | null | undefined;
  initialTab?: string | null | undefined;
  sections?: ReadonlyArray<PickerSection> | null | undefined;
  actions?: ReadonlyArray<PickerAction> | null | undefined;
};

type PickerSection = {
  id: string;
  label?: string | null | undefined;
};

type PickerTab = {
  id: string;
  label: string;
  placeholder?: string | null | undefined;
};

type PickerToggle = {
  id: string;
  icon: IconRef;
  tooltip?: string | null | undefined;
  toggled?: boolean | null | undefined;
};

type PresentationTarget = PaneTarget & { tab: string; presentation: string };

type SessionEntry = {
  uri?: string | null | undefined;
  document?: string | null | undefined;
  capture?: string | null | undefined;
};

type SuspendedDocument = {
  document: string;
  capture?: string | null | undefined;
};

/** The named arguments of each host operation that takes them. */
interface HostOperations {
  captureLayout: {
    target: string;
  };
  closePresentation: {
    target: PresentationTarget;
    discard?: boolean | null | undefined;
  };
  closeTextSearch: {
    search: number;
  };
  copyFile: {
    from: string;
    to: string;
  };
  createDirectory: {
    uri: string;
  };
  createFile: {
    uri: string;
  };
  createUntitled: {
    target?: DocumentDestination | null | undefined;
  };
  deleteFile: {
    uri: string;
    permanent?: boolean | null | undefined;
  };
  documentSymbols: {
    id: string;
  };
  focusWindow: {
    target: string;
  };
  getDocument: {
    id: string;
  };
  getWindow: {
    target: string;
  };
  getWorkspace: {
    target: string;
  };
  isFileIgnored: {
    uri: string;
  };
  isFolderTrusted: {
    uri: string;
  };
  languageForFile: {
    uri: string;
  };
  listFiles: {
    uri: string;
  };
  loadDocument: {
    uri: string;
    target?: DocumentDestination | null | undefined;
  };
  matchCandidates: {
    query: string;
    candidates: ReadonlyArray<string>;
    styles?: ReadonlyArray<string> | null | undefined;
  };
  nextTextSearch: {
    search: number;
  };
  openDocument: {
    uri: string;
    target?: DocumentDestination | null | undefined;
    preview?: boolean | null | undefined;
    focus?: boolean | null | undefined;
    selection?: DocumentSelection | null | undefined;
    reveal?: "nearest" | "center" | "always-center" | "top" | "bottom" | null | undefined;
  };
  openFolder: {
    uri: string;
    target?: string | null | undefined;
  };
  openTerminal: {
    cwd?: string | null | undefined;
    target?: DocumentDestination | null | undefined;
    location?: string | null | undefined;
    command?: string | null | undefined;
    args?: ReadonlyArray<string> | null | undefined;
    env?: Readonly<Record<string, string | null>> | null | undefined;
    name?: string | null | undefined;
    key?: string | null | undefined;
    append?: boolean | null | undefined;
    windowsVerbatimArguments?: boolean | null | undefined;
  };
  openWindow: {
    roots?: ReadonlyArray<string> | null | undefined;
  };
  pickFolder: {
    target?: string | null | undefined;
  };
  presentDocument: {
    id: string;
    target?: DocumentDestination | null | undefined;
  };
  readFileText: {
    uri: string;
  };
  recoveryRetain: {
    id: string;
  };
  reloadDocument: {
    id: string;
  };
  renameFile: {
    from: string;
    to: string;
  };
  replaceWindows: {
    suspend: ReadonlyArray<SuspendedDocument>;
    windows: ReadonlyArray<DestinationWindow>;
    release?: ReadonlyArray<string> | null | undefined;
    focus?: number | null | undefined;
  };
  replaceWorkspaceRoots: {
    roots: ReadonlyArray<string>;
    target?: string | null | undefined;
  };
  requestFolderTrust: {
    uri: string;
    target?: string | null | undefined;
  };
  revealFile: {
    uri: string;
  };
  saveDocument: {
    id: string;
    uri?: string | null | undefined;
  };
  searchFiles: {
    directories: ReadonlyArray<string>;
    query: string;
    limit?: number | null | undefined;
  };
  setWindowAccent: {
    target: string;
    color?: string | null | undefined;
  };
  setWindowTitle: {
    target: string;
    text?: string | null | undefined;
  };
  showConfirmation: {
    title: string;
    message?: string | null | undefined;
    confirmLabel?: string | null | undefined;
    cancelLabel?: string | null | undefined;
    target?: string | null | undefined;
  };
  showInput: {
    title: string;
    value?: string | null | undefined;
    prompt?: string | null | undefined;
    target?: string | null | undefined;
    history?: ReadonlyArray<string> | null | undefined;
    placeholder?: string | null | undefined;
    session?: number | null | undefined;
  };
  showPicker: {
    session: number;
    target?: string | null | undefined;
    title: string;
    items?: ReadonlyArray<PickerItem> | null | undefined;
    queried: boolean;
    highlights: boolean;
    opens: boolean;
    tabs?: ReadonlyArray<PickerTab> | null | undefined;
    initialTab?: string | null | undefined;
    sections?: ReadonlyArray<PickerSection> | null | undefined;
    actions?: ReadonlyArray<PickerAction> | null | undefined;
    toggles?: ReadonlyArray<PickerToggle> | null | undefined;
    query?: string | null | undefined;
    path: ReadonlyArray<string>;
    levels: ReadonlyArray<PickerLevel>;
    acceptsQuery?: boolean | null | undefined;
    restoreQuery?: boolean | null | undefined;
    badgeSide?: "start" | "end" | null | undefined;
  };
  startTextSearch: {
    directories: ReadonlyArray<string>;
    query: string;
    caseSensitive?: boolean | null | undefined;
    wholeWord?: boolean | null | undefined;
    regex?: boolean | null | undefined;
    include?: ReadonlyArray<string> | null | undefined;
    exclude?: ReadonlyArray<string> | null | undefined;
    limit?: number | null | undefined;
    group?: string | null | undefined;
  };
  statFile: {
    uri: string;
  };
  unobserveWorkbench: {
    subscription: number;
  };
  unwatchFiles: {
    subscription: number;
  };
  watchDocumentSymbols: {
    id: string;
  };
  watchFileIndex: {
    uri: string;
  };
  watchFiles: {
    uri: string;
    recursive?: boolean | null | undefined;
    includeHidden?: boolean | null | undefined;
  };
  writeFileText: {
    uri: string;
    text: string;
  };
}
