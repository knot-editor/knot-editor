// Generated from the Rust argument structs by `just operation-types`. After
// changing a struct, run it before using the change in the facade, whose type
// check would otherwise fail the build that generates this file.

type DocumentDestination = { kind: "window"; window: string } | { kind: "pane"; window: string; workbench: string; pane: string } | { kind: "view"; window: string; workbench: string; pane: string; tab: string; presentation: string };

type IconRef = string | { file: string } | { folder: string };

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

/** The named arguments of each host operation that takes them. */
interface HostOperations {
  matchCandidates: {
    query: string;
    candidates: ReadonlyArray<string>;
    styles?: ReadonlyArray<string> | null | undefined;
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
  pickFolder: {
    target?: string | null | undefined;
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
}
