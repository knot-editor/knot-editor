// Generated from the Rust argument structs by `just operation-types`. After
// changing a struct, run it before using the change in the facade, whose type
// check would otherwise fail the build that generates this file.

type Annotation = {
  lines: LineRange;
  text: string;
  color?: string | null | undefined;
  background?: string | null | undefined;
  hover?: string | null | undefined;
  command?: ContributionCommand | null | undefined;
};

type Badge = { icon: string } | { text: string };

type BarButton = {
  id: string;
  icon: IconRef;
  tooltip?: string | null | undefined;
  command: BarCommand;
};

type BarCommand = {
  name: string;
  arguments?: unknown | null | undefined;
};

type BarField = {
  id: string;
  placeholder?: string | null | undefined;
  history?: ReadonlyArray<string> | null | undefined;
  text?: string | null | undefined;
};

type BarSpec = {
  fields?: ReadonlyArray<BarField> | null | undefined;
  toggles?: ReadonlyArray<BarToggle> | null | undefined;
  buttons?: ReadonlyArray<BarButton> | null | undefined;
  message?: string | null | undefined;
};

type BarToggle = {
  id: string;
  icon: IconRef;
  tooltip?: string | null | undefined;
  active?: boolean | null | undefined;
  command: BarCommand;
};

type BlockHighlight = {
  range: ByteRange;
  color: string;
};

type BlockRows = {
  line: number;
  source: number;
  lines: LineRange;
  color?: string | null | undefined;
  highlights?: ReadonlyArray<BlockHighlight> | null | undefined;
};

type BracketPair = {
  open: string;
  close: string;
  autoClose?: boolean | null | undefined;
  newline?: boolean | null | undefined;
  notIn?: ReadonlyArray<"string" | "comment"> | null | undefined;
};

type ByteRange = {
  startByteOffset: number;
  endByteOffset: number;
};

type ColorDefaults = {
  dark: string;
  light: string;
};

type Command = {
  name: string;
  arguments?: unknown | null | undefined;
};

type CommandOutcome = {
  kind: "completed";
} | {
  kind: "unavailable";
} | {
  kind: "invalidTarget";
} | {
  kind: "invalidArgument";
  message: string;
} | {
  kind: "cancelled";
} | {
  kind: "handlerFailure";
  message: string;
};

type CommentTokens = {
  line?: ReadonlyArray<string> | null | undefined;
  block?: readonly [string, string] | null | undefined;
};

type ConnectorAction = {
  edge: "first" | "second";
  icon: IconRef;
  label: string;
  command: string;
  arguments?: unknown | null | undefined;
};

type ConnectorLink = {
  first: LineRange;
  second: LineRange;
  color: string;
  actions?: ReadonlyArray<ConnectorAction> | null | undefined;
};

type ConnectorSpec = {
  first: string;
  second: string;
  links: ReadonlyArray<ConnectorLink>;
};

type ContentWire = {
  type: "editor";
  buffer?: number | null | undefined;
  document?: string | null | undefined;
  maxLines?: number | null | undefined;
  placeholder?: string | null | undefined;
  frame?: boolean | null | undefined;
  follow?: boolean | null | undefined;
} | {
  type: "tree";
  view: string;
  maxRows?: number | null | undefined;
} | {
  type: "web";
  view: number;
} | { type: "connector"; } & ConnectorSpec | {
  type: "controls";
  items: ReadonlyArray<ControlItem>;
  align?: "start" | "center" | null | undefined;
  wrap?: boolean | null | undefined;
} | {
  type: "spacer";
} | {
  type: "row";
  children: ReadonlyArray<LayoutWire>;
} | {
  type: "column";
  children: ReadonlyArray<LayoutWire>;
} | {
  type: "tabs";
  children: ReadonlyArray<LayoutWire>;
  selected?: string | null | undefined;
  change?: LayoutCommand | null | undefined;
};

type ContributionCommand = string | { name: string; arguments?: Readonly<Record<string, unknown>> | null | undefined };

type ControlItem = {
  type: "label";
  text: string | ReadonlyArray<LabelPiece>;
  size?: number | null | undefined;
  color?: string | null | undefined;
  fontWeight?: number | null | undefined;
  fontStyle?: "normal" | "italic" | null | undefined;
  underline?: boolean | null | undefined;
  selectable?: boolean | null | undefined;
} | {
  type: "icon";
  icon: IconRef;
  size: number;
} | {
  type: "checkbox";
  label: string;
  checked?: boolean | null | undefined;
  command: string;
  arguments?: unknown | null | undefined;
  tooltip?: string | null | undefined;
  focused?: boolean | null | undefined;
} | {
  type: "button";
  label: string;
  icon?: IconRef | null | undefined;
  primary?: boolean | null | undefined;
  disabled?: boolean | null | undefined;
  command: string;
  arguments?: unknown | null | undefined;
  focused?: boolean | null | undefined;
} | {
  type: "dropdown";
  label: string;
  icon: IconRef;
  command: string;
  arguments?: unknown | null | undefined;
  options: ReadonlyArray<DropdownOption>;
  focused?: boolean | null | undefined;
};

type Decoration = { color: string; style: "background" | "line" | "underline" | "wavy" | "text" } & FontFace;

type DestinationWindow = {
  roots: ReadonlyArray<string>;
  entries: ReadonlyArray<SessionEntry>;
  selected?: number | null | undefined;
  layout?: unknown | null | undefined;
};

type DocumentDestination = { kind: "window"; window: string } | { kind: "pane" } & PaneTarget | { kind: "view" } & PresentationTarget;

type DropdownOption = {
  id: string;
  label: string;
  description?: string | null | undefined;
  detail?: string | null | undefined;
  selected?: boolean | null | undefined;
};

type EditorContribution = {
  range: ByteRange;
  decoration?: Decoration | null | undefined;
  gutter?: GutterMark | null | undefined;
  command?: ContributionCommand | null | undefined;
  change?: "added" | "modified" | "removed" | null | undefined;
  virtualText?: VirtualText | null | undefined;
};

type FoldLines = {
  start: number;
  end: number;
};

type FontFace = { fontWeight?: number | null | undefined; fontStyle?: "normal" | "italic" | null | undefined };

type GutterMark = {
  color: string;
  style: "dot" | "bar" | "deletion";
  hover?: string | null | undefined;
};

type IconRef = string | { file: string } | { folder: string };

type IconSpec = {
  svg?: string | null | undefined;
  lucide?: string | null | undefined;
  color?: string | null | undefined;
};

type LabelPiece = {
  text: string;
  color?: string | null | undefined;
  fontWeight?: number | null | undefined;
  fontStyle?: "normal" | "italic" | null | undefined;
  underline?: boolean | null | undefined;
  strikethrough?: boolean | null | undefined;
  command?: string | null | undefined;
  arguments?: unknown | null | undefined;
  options?: ReadonlyArray<DropdownOption> | null | undefined;
};

type LanguageQueries = {
  highlights: string;
  injections?: string | null | undefined;
  indents?: string | null | undefined;
  folds?: string | null | undefined;
  symbols?: string | null | undefined;
  textobjects?: string | null | undefined;
};

type LayoutCommand = {
  command: string;
  arguments?: unknown | null | undefined;
};

type LayoutWire = { key?: string | null | undefined; size?: "fit" | { weight: number } | { pixels: number } | null | undefined; focused?: boolean | null | undefined; title?: string | null | undefined; close?: LayoutCommand | null | undefined; resize?: string | null | undefined; maxWidth?: number | null | undefined; navigation?: "continuous" | null | undefined; dividers?: boolean | null | undefined } & (ContentWire);

type LineRange = { start: number; end: number };

type LinkedLines = {
  first: LineRange;
  second: LineRange;
};

type MenuItem = {
  command: string;
  arguments?: unknown | null | undefined;
  group?: string | null | undefined;
  order?: number | null | undefined;
  view?: string | null | undefined;
  context?: string | null | undefined;
  when?: ReadonlyArray<string> | null | undefined;
  multiple?: boolean | null | undefined;
};

type ModalSize = {
  pixels: number;
};

type NoticeAction = {
  title: string;
  command: StatusCommand;
};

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

type PopoverOptions = {
  anchor: LineRange;
  view?: string | null | undefined;
  width?: "editor" | { pixels: number } | null | undefined;
  focus?: boolean | null | undefined;
  toolbar?: ReadonlyArray<ToolbarButton> | null | undefined;
  layout: LayoutWire;
};

type PresentationTarget = { window: string; workbench: string; tab: string; presentation: string };

type PresetBinding = {
  key: string;
  command: string | Command | null;
  view?: string | null | undefined;
  context?: string | null | undefined;
};

type ResourceDecoration = {
  color?: string | null | undefined;
  badge?: Badge | null | undefined;
  tooltip?: string | null | undefined;
  propagate?: boolean | null | undefined;
};

type ScrollLink = {
  first: string;
  second: string;
  map: ReadonlyArray<LinkedLines>;
};

type SelectionOffsets = {
  anchor: number;
  caret: number;
};

type ServeOptions = {
  triggerCharacters?: ReadonlyArray<string> | null | undefined;
};

type SessionEntry = {
  uri?: string | null | undefined;
  document?: string | null | undefined;
  capture?: string | null | undefined;
};

type SettingsScope = {
  language?: string | null | undefined;
  view?: string | null | undefined;
  document?: string | null | undefined;
  path?: string | null | undefined;
};

type StatusBadge = {
  text: string;
  color: string;
};

type StatusCommand = {
  name: string;
  arguments?: unknown | null | undefined;
};

type StatusItem = {
  text: string;
  badge?: StatusBadge | null | undefined;
  icon?: IconRef | null | undefined;
  tooltip?: string | null | undefined;
  command?: StatusCommand | null | undefined;
  color?: string | null | undefined;
  side?: "left" | "right" | null | undefined;
  placement?: "statusBar" | "toolbar" | null | undefined;
  priority?: number | null | undefined;
};

type SuspendedDocument = {
  document: string;
  capture?: string | null | undefined;
};

type SyntaxStyle = {
  color?: string | null | undefined;
  fontStyle?: "normal" | "italic" | null | undefined;
  fontWeight?: number | null | undefined;
  underline?: boolean | null | undefined;
  strikethrough?: boolean | null | undefined;
};

type TextEdit = {
  range: ByteRange;
  text: string;
};

type TextPiece = { text: string } & TextStyle;

type TextStyle = { color?: string | null | undefined; underline?: boolean | null | undefined; strikethrough?: boolean | null | undefined } & FontFace;

type ToggledView = {
  view: string;
};

type ToolbarBadge = {
  text: string;
  color: string;
};

type ToolbarButton = { spacer: true } | { badge: ToolbarBadge } | { label: string; icon: IconRef; command: string; arguments?: unknown; toggled?: boolean | ToggledView | null | undefined; disabled?: boolean | null | undefined };

type TreeAction = {
  label: string;
  command: string;
  arguments?: unknown | null | undefined;
  icon?: IconRef | null | undefined;
  menuOnly?: boolean | null | undefined;
  group?: string | null | undefined;
  order?: number | null | undefined;
  showOnHover?: boolean | null | undefined;
  toggled?: boolean | null | undefined;
  multiple?: boolean | null | undefined;
};

type TreeColumn = {
  width: number;
};

type TreeLook = {
  density?: "standard" | "comfortable" | null | undefined;
  columns?: ReadonlyArray<TreeColumn> | null | undefined;
  resourceMenu?: boolean | null | undefined;
  selection?: "multiple" | "single" | null | undefined;
};

type ViewContent = { kind: "tree"; } & TreeLook | {
  kind: "layout";
};

type ViewDecoration = {
  range: ByteRange;
  decoration?: Decoration | null | undefined;
  gutter?: GutterMark | null | undefined;
  virtualText?: VirtualText | null | undefined;
};

type ViewNodeTarget = {
  window: string;
  view: string;
};

type ViewPlacement = {
  location?: "leftTop" | "leftBottom" | "rightTop" | "rightBottom" | "bottomLeft" | "bottomRight" | "emptyCenter" | null | undefined;
  order?: number | null | undefined;
  visible?: boolean | null | undefined;
};

type ViewStateOffsets = {
  anchor: number;
  caret: number;
  top: number;
  scrollX: number;
};

type VirtualText = { text: string | ReadonlyArray<TextPiece>; placement: "before" | "after" | "endOfLine" | "rightAligned"; hover?: string | null | undefined };

type ZoneOptions = {
  line: number;
  view?: string | null | undefined;
  focus?: boolean | null | undefined;
  gutter?: string | null | undefined;
  toolbar?: ReadonlyArray<ToolbarButton> | null | undefined;
  layout: LayoutWire;
};

/** The arguments of each host operation that takes any. */
interface HostOperations {
  acknowledgeDocumentSymbols: {
    subscription: number;
  };
  acknowledgeEditorBars: {
    authority: number;
  };
  acknowledgeEditorFolds: {
    authority: number;
  };
  acknowledgeEditorPopovers: {
    authority: number;
  };
  acknowledgeEditorSelection: {
    authority: number;
    lines?: number | null | undefined;
  };
  acknowledgeEditorViewport: {
    authority: number;
  };
  acknowledgeEditorZones: {
    authority: number;
  };
  acknowledgeModal: {
    modal: number;
  };
  acknowledgeTreeSelection: {
    registration: number;
  };
  acknowledgeViewShown: {
    registration: number;
  };
  activateComposite: {
    target: PresentationTarget;
    focus?: boolean | null | undefined;
  };
  activeBuffer: {
    target?: number | null | undefined;
  };
  addMenuItem: {
    location: string;
    item: MenuItem;
  };
  applyEdits: {
    buffer: number;
    edits: ReadonlyArray<TextEdit>;
    ifRevision: number;
  };
  associateLanguage: {
    id: string;
    fileExtensions?: ReadonlyArray<string> | null | undefined;
    fileNames?: ReadonlyArray<string> | null | undefined;
    interpreters?: ReadonlyArray<string> | null | undefined;
  };
  callCallback: {
    handle: number;
    argument: string;
    window?: string | null | undefined;
  };
  callContract: {
    client: number;
    method: string;
    argument: string;
    window?: string | null | undefined;
  };
  captureLayout: {
    target: string;
  };
  clearDecorations: {
    source: number;
  };
  clearPersistedBuffer: {
    buffer: number;
  };
  closeModal: {
    modal: number;
  };
  closePresentation: {
    target: PresentationTarget;
    discard?: boolean | null | undefined;
  };
  closeProcessInput: {
    process: number;
  };
  closeTextSearch: {
    search: number;
  };
  completeInlineCommand: {
    invocation: number;
    outcome: CommandOutcome;
  };
  contractClient: {
    owner: string;
    name: string;
    schema: string;
  };
  copyFile: {
    from: string;
    to: string;
  };
  createBuffer: {
    text?: string | null | undefined;
    language?: string | null | undefined;
    readOnly?: boolean | null | undefined;
    persist?: string | null | undefined;
  };
  createDirectory: {
    uri: string;
  };
  createFile: {
    uri: string;
  };
  createMark: {
    buffer: number;
    offset: number;
  };
  createUntitled: {
    target?: DocumentDestination | null | undefined;
  };
  createWebView: {
    html: string;
    roots?: ReadonlyArray<string> | null | undefined;
    remote?: boolean | null | undefined;
  };
  defineColor: {
    key: string;
    description: string;
    defaults: ColorDefaults;
  };
  defineIcon: {
    name: string;
    definition: IconSpec;
  };
  defineSetting: {
    key: string;
    type: "boolean" | "integer" | "number" | "string" | "strings" | "integers" | "integerOrString";
    default: unknown;
    description: string;
  };
  deleteFile: {
    uri: string;
    permanent?: boolean | null | undefined;
  };
  diff: {
    old: string | number;
    new: string | number;
    ignoreWhitespace?: boolean | null | undefined;
    inline?: boolean | null | undefined;
  };
  dismissNotification: {
    id: number;
  };
  disposeBuffer: {
    buffer: number;
  };
  disposeEditorContributions: {
    buffer: number;
  };
  disposeMark: {
    buffer: number;
    mark: number;
  };
  disposeProcess: {
    process: number;
  };
  disposeWebView: {
    view: number;
  };
  documentSymbols: {
    id: string;
  };
  editTreeItem: {
    registration: number;
    newRow: boolean;
    id: string;
    value?: string | null | undefined;
    selection?: readonly [number, number] | null | undefined;
    icon?: IconRef | null | undefined;
    session?: number | null | undefined;
  };
  editorBarFields: {
    authority: number;
    id: string;
  };
  editorBeginRecording: {
    authority: number;
  };
  editorBeginUndoGroup: {
    authority: number;
  };
  editorCellsBefore: {
    authority: number;
    line: number;
    column: number;
  };
  editorCloseBar: {
    authority: number;
    id: string;
  };
  editorClosePopover: {
    authority: number;
    id: string;
  };
  editorCloseZone: {
    authority: number;
    id: string;
  };
  editorColumnAtCells: {
    authority: number;
    line: number;
    cells: number;
  };
  editorEndRecording: {
    recording: number;
  };
  editorEndUndoGroup: {
    group: number;
  };
  editorFocus: {
    authority: number;
  };
  editorFocusBarField: {
    authority: number;
    id: string;
    field: string;
    text?: string | null | undefined;
  };
  editorFold: {
    authority: number;
    range: FoldLines;
    hidden?: boolean | null | undefined;
  };
  editorFoldRegions: {
    authority: number;
  };
  editorFolds: {
    authority: number;
  };
  editorOpenBar: {
    authority: number;
    id: string;
    bar: BarSpec;
  };
  editorOpenPopover: {
    authority: number;
    id: string;
    popover: PopoverOptions;
  };
  editorOpenZone: {
    authority: number;
    id: string;
    zone: ZoneOptions;
  };
  editorPreparePaste: {
    authority: number;
    text: string;
    range?: readonly [number, number] | null | undefined;
  };
  editorRestoreViewState: {
    authority: number;
    state: ViewStateOffsets;
  };
  editorRowAt: {
    authority: number;
    row: number;
  };
  editorRowOf: {
    authority: number;
    line: number;
    column: number;
  };
  editorScrollBy: {
    authority: number;
    rows: number;
  };
  editorScrollTo: {
    authority: number;
    row: number;
  };
  editorScrollToLine: {
    authority: number;
    line: number;
  };
  editorSelection: {
    authority: number;
    lines?: number | null | undefined;
  };
  editorSetAnnotations: {
    authority: number;
    items: ReadonlyArray<Annotation>;
  };
  editorSetBlocks: {
    authority: number;
    blocks: ReadonlyArray<BlockRows>;
  };
  editorSetCursorStyle: {
    authority: number;
    style?: "bar" | "block" | "underline" | null | undefined;
  };
  editorSetDecorations: {
    authority: number;
    items: ReadonlyArray<ViewDecoration>;
    ifRevision: number;
  };
  editorSetKeyContext: {
    authority: number;
    name: string;
    active: boolean;
  };
  editorSetSelection: {
    authority: number;
    selection: SelectionOffsets;
    reveal?: "nearest" | "center" | "always-center" | "top" | "bottom" | null | undefined;
    jump?: boolean | null | undefined;
    ifRevision?: number | null | undefined;
  };
  editorUnfold: {
    authority: number;
    range: FoldLines;
  };
  editorViewState: {
    authority: number;
  };
  editorViewport: {
    authority: number;
  };
  find: {
    buffer: number;
    query: string;
    caseSensitive?: boolean | null | undefined;
    wholeWord?: boolean | null | undefined;
    regex?: boolean | null | undefined;
    perLine?: boolean | null | undefined;
    range?: ByteRange | null | undefined;
    limit?: number | null | undefined;
  };
  focusView: {
    registration: number;
    window?: string | null | undefined;
    member?: string | null | undefined;
  };
  focusWindow: {
    target: string;
  };
  getDocument: {
    id: string;
  };
  getKeymapPreset: {
    name: string;
  };
  getLanguage: {
    id: string;
  };
  getSetting: {
    key: string;
    scope?: SettingsScope | null | undefined;
  };
  getTheme: {
    name: string;
  };
  getWindow: {
    target: string;
  };
  getWorkspace: {
    target: string;
  };
  hideView: {
    registration: number;
    window?: string | null | undefined;
  };
  invalidateView: {
    registration: number;
    parentId?: string | null | undefined;
    window?: string | null | undefined;
    key?: string | null | undefined;
  };
  invokeCommand: {
    name: string;
    arguments?: unknown | null | undefined;
  };
  isCompositeOpen: {
    target: PresentationTarget;
  };
  isFileIgnored: {
    uri: string;
  };
  isFolderTrusted: {
    uri: string;
  };
  keepComposite: {
    target: PresentationTarget;
  };
  killProcess: {
    process: number;
    signal?: string | null | undefined;
  };
  languageForFile: {
    uri: string;
  };
  lineAt: {
    buffer: number;
    offset: number;
  };
  lineCount: {
    buffer: number;
  };
  lineRange: {
    buffer: number;
    line: number;
  };
  lines: {
    buffer: number;
    first: number;
    last: number;
  };
  listCommands: {
    view?: PresentationTarget | null | undefined;
  };
  listFiles: {
    uri: string;
  };
  loadDocument: {
    uri: string;
    target?: DocumentDestination | null | undefined;
  };
  markNotificationsRead: {
    ids: ReadonlyArray<number>;
  };
  markPosition: {
    buffer: number;
    mark: number;
  };
  matchCandidates: {
    query: string;
    candidates: ReadonlyArray<string>;
    styles?: ReadonlyArray<string> | null | undefined;
  };
  nextTextSearch: {
    search: number;
  };
  nextWebViewEvent: {
    view: number;
  };
  observeSetting: {
    key: string;
  };
  openComposite: {
    target?: DocumentDestination | null | undefined;
    kind: string;
    title: string;
    icon?: IconRef | null | undefined;
    resource?: string | null | undefined;
    tooltip?: string | null | undefined;
    toolbar?: ReadonlyArray<ToolbarButton> | null | undefined;
    scrollLink?: ScrollLink | null | undefined;
    layout: LayoutWire;
    preview?: boolean | null | undefined;
    focus?: boolean | null | undefined;
    beside?: boolean | null | undefined;
  };
  openDocument: {
    uri: string;
    target?: DocumentDestination | null | undefined;
    preview?: boolean | null | undefined;
    focus?: boolean | null | undefined;
    selection?: SelectionOffsets | null | undefined;
    reveal?: "nearest" | "center" | "always-center" | "top" | "bottom" | null | undefined;
  };
  openEditor: {
    target: ViewNodeTarget;
  };
  openExternal: {
    url: string;
  };
  openFolder: {
    uri: string;
    target?: string | null | undefined;
  };
  openModal: {
    window: string;
    id?: string | null | undefined;
    title: string;
    toolbar?: ReadonlyArray<ToolbarButton> | null | undefined;
    width?: ModalSize | null | undefined;
    height?: ModalSize | null | undefined;
    dismissable?: boolean | null | undefined;
    layout: LayoutWire;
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
  postWebView: {
    view: number;
    message: string;
  };
  presentDocument: {
    id: string;
    target?: DocumentDestination | null | undefined;
  };
  readFileText: {
    uri: string;
  };
  readProcessOutput: {
    process: number;
    stream: "stdout" | "stderr";
  };
  recoveryRelease: {
    id: string;
  };
  recoveryRestore: {
    id: string;
    target?: DocumentDestination | null | undefined;
  };
  recoveryRetain: {
    id: string;
  };
  registerCommand: {
    name: string;
    title?: string | null | undefined;
    description?: string | null | undefined;
    palette?: boolean | null | undefined;
    keywords?: ReadonlyArray<string> | null | undefined;
    icon?: string | null | undefined;
    when?: ReadonlyArray<string> | null | undefined;
    opens?: boolean | null | undefined;
  };
  registerComposite: {
    kind: string;
  };
  registerIconAssociation: {
    files?: Readonly<Record<string, string>> | null | undefined;
    extensions?: Readonly<Record<string, string>> | null | undefined;
    folders?: Readonly<Record<string, string>> | null | undefined;
  };
  registerIconOverride: {
    name: string;
    definition: IconSpec;
  };
  registerIconPack: {
    name: string;
    icons: Readonly<Record<string, IconSpec | undefined>>;
  };
  registerKeymapPreset: {
    name: string;
    title: string;
    bindings: ReadonlyArray<PresetBinding>;
  };
  registerLanguage: {
    id: string;
    name: string;
    grammar: string;
    fileExtensions?: ReadonlyArray<string> | null | undefined;
    fileNames?: ReadonlyArray<string> | null | undefined;
    interpreters?: ReadonlyArray<string> | null | undefined;
    queries: LanguageQueries;
    comments?: CommentTokens | null | undefined;
    brackets?: ReadonlyArray<BracketPair> | null | undefined;
    autoCloseBefore?: string | null | undefined;
    settings?: Readonly<Record<string, unknown>> | null | undefined;
  };
  registerStatusItem: {
    id: string;
    options: StatusItem;
  };
  registerTheme: {
    name: string;
    appearance: "dark" | "light";
    colors?: Readonly<Record<string, string | undefined>> | null | undefined;
    syntax?: Readonly<Record<string, SyntaxStyle | undefined>> | null | undefined;
    chrome?: Readonly<Record<string, number | undefined>> | null | undefined;
  };
  registerView: {
    id: string;
    title: string;
    content?: ViewContent | null | undefined;
    placement?: ViewPlacement | null | undefined;
    actions?: ReadonlyArray<TreeAction> | null | undefined;
    newTab?: string | null | undefined;
    drop?: string | null | undefined;
    dropFiles?: string | null | undefined;
    openSelection?: string | null | undefined;
    embedded?: boolean | null | undefined;
  };
  registerViewCommand: {
    viewKind: string;
    name: string;
  };
  releaseEditor: {
    authority: number;
  };
  reloadDocument: {
    id: string;
  };
  removeDecorationSource: {
    source: number;
  };
  removeMenuItem: {
    registration: number;
  };
  renameFile: {
    from: string;
    to: string;
  };
  replace: {
    buffer: number;
    query: string;
    replacement: string;
    caseSensitive?: boolean | null | undefined;
    wholeWord?: boolean | null | undefined;
    regex?: boolean | null | undefined;
    perLine?: boolean | null | undefined;
    range?: ByteRange | null | undefined;
    limit?: number | null | undefined;
    ifRevision?: number | null | undefined;
  };
  replaceEditorContributions: {
    buffer: number;
    items: ReadonlyArray<EditorContribution>;
    ifRevision: number;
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
  resetSetting: {
    key: string;
    scope?: SettingsScope | null | undefined;
  };
  revealFile: {
    uri: string;
  };
  revealViewItem: {
    registration: number;
    idPath: ReadonlyArray<string>;
    window?: string | null | undefined;
    key?: string | null | undefined;
  };
  runProcess: {
    command: string;
    args?: ReadonlyArray<string> | null | undefined;
    cwd?: string | null | undefined;
    env?: Readonly<Record<string, string | null>> | null | undefined;
    stdin?: string | null | undefined;
    windowsVerbatimArguments?: boolean | null | undefined;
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
  serveContract: {
    owner: string;
    name: string;
    schema: string;
    options?: ServeOptions | null | undefined;
  };
  setBufferText: {
    buffer: number;
    text: string;
    lineActions?: ReadonlyArray<ContributionCommand | null> | null | undefined;
  };
  setDecorations: {
    source: number;
    decorations: Readonly<Record<string, ResourceDecoration | null>>;
  };
  setDocumentLanguage: {
    id: string;
    language?: string | null | undefined;
  };
  setSettings: {
    values: Readonly<Record<string, unknown>>;
    scope?: SettingsScope | null | undefined;
  };
  setViewActions: {
    registration: number;
    actions?: ReadonlyArray<TreeAction> | null | undefined;
  };
  setViewBadge: {
    registration: number;
    badge?: "info" | "warning" | "error" | null | undefined;
  };
  setWebViewHtml: {
    view: number;
    html: string;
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
  showMessage: {
    text: string;
    target?: string | null | undefined;
  };
  showNotice: {
    message: string;
    title?: string | null | undefined;
    severity?: "info" | "warning" | "error" | null | undefined;
    autoDismiss?: boolean | null | undefined;
    actions?: ReadonlyArray<NoticeAction> | null | undefined;
    target?: string | null | undefined;
    system?: boolean | null | undefined;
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
  showView: {
    registration: number;
    window?: string | null | undefined;
  };
  snapshot: {
    buffer: number;
    range?: ByteRange | null | undefined;
  };
  spawnProcess: {
    command: string;
    args?: ReadonlyArray<string> | null | undefined;
    cwd?: string | null | undefined;
    env?: Readonly<Record<string, string | null>> | null | undefined;
    stdin?: string | null | undefined;
    windowsVerbatimArguments?: boolean | null | undefined;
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
  storageDelete: {
    key: string;
  };
  storageRead: {
    key: string;
  };
  storageWrite: {
    key: string;
    value: unknown;
  };
  subscribeBufferChanges: {
    buffer: number;
  };
  textObjectNeighbors: {
    id: string;
    offset: number;
    object: "function" | "class" | "parameter" | "comment" | "tag";
  };
  textObjects: {
    id: string;
    range: ByteRange;
    object: "function" | "class" | "parameter" | "comment" | "tag";
  };
  toggleView: {
    registration: number;
    window?: string | null | undefined;
  };
  treeSelection: {
    target?: number | null | undefined;
  };
  unobserveSetting: {
    subscription: number;
  };
  unobserveWorkbench: {
    subscription: number;
  };
  unregisterCommand: {
    registration: number;
  };
  unregisterComposite: {
    kind: string;
  };
  unregisterIconAssociation: {
    registration: number;
  };
  unregisterIconOverride: {
    registration: number;
  };
  unregisterIconPack: {
    registration: number;
  };
  unregisterKeymapPreset: {
    registration: number;
  };
  unregisterLanguage: {
    registration: number;
  };
  unregisterProvider: {
    registration: number;
  };
  unregisterStatusItem: {
    registration: number;
  };
  unregisterTheme: {
    registration: number;
  };
  unregisterView: {
    registration: number;
  };
  unsubscribeBufferChanges: {
    subscription: number;
  };
  unwatchDocumentSymbols: {
    subscription: number;
  };
  unwatchFiles: {
    subscription: number;
  };
  updateComposite: {
    target: PresentationTarget;
    title?: string | null | undefined;
    icon?: IconRef | null | undefined;
    resource?: string | null | undefined;
    tooltip?: string | null | undefined;
    toolbar?: ReadonlyArray<ToolbarButton> | null | undefined;
    scrollLink?: ScrollLink | null | undefined;
    layout?: LayoutWire | null | undefined;
  };
  updateModal: {
    modal: number;
    title?: string | null | undefined;
    toolbar?: ReadonlyArray<ToolbarButton> | null | undefined;
    layout?: LayoutWire | null | undefined;
  };
  updateStatusItem: {
    registration: number;
    options?: StatusItem | null | undefined;
    window?: string | null | undefined;
  };
  updateView: {
    registration: number;
    layout?: LayoutWire | null | undefined;
    toolbar?: ReadonlyArray<ToolbarButton> | null | undefined;
    window?: string | null | undefined;
  };
  waitProcess: {
    process: number;
  };
  watchDocumentSymbols: {
    id: string;
  };
  watchEditorBars: {
    authority: number;
  };
  watchEditorFolds: {
    authority: number;
  };
  watchEditorPopovers: {
    authority: number;
  };
  watchEditorSelection: {
    authority: number;
  };
  watchEditorViewport: {
    authority: number;
  };
  watchEditorZones: {
    authority: number;
  };
  watchFileIndex: {
    uri: string;
  };
  watchFiles: {
    uri: string;
    recursive?: boolean | null | undefined;
    includeHidden?: boolean | null | undefined;
  };
  watchTreeSelection: {
    registration: number;
  };
  watchViewShown: {
    registration: number;
  };
  wordAt: {
    buffer: number;
    offset: number;
  };
  workbenchSetKeyContext: {
    name: string;
    active: boolean;
    window?: string | null | undefined;
  };
  writeClipboardText: {
    text: string;
  };
  writeFileText: {
    uri: string;
    text: string;
  };
  writeProcessInput: {
    process: number;
    text: string;
  };
}
