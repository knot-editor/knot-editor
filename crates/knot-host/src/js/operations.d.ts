// Generated from the Rust argument structs by `just operation-types`. After
// changing a struct, run it before using the change in the facade, whose type
// check would otherwise fail the build that generates this file.

/** The named arguments of each host operation that takes them. */
interface HostOperations {
  matchCandidates: {
    query: string;
    candidates: ReadonlyArray<string>;
    styles?: ReadonlyArray<string> | null | undefined;
  };
  openTerminal: {
    cwd?: string | null | undefined;
    target?: { kind: "window"; window: string } | { kind: "pane"; window: string; workbench: string; pane: string } | { kind: "view"; window: string; workbench: string; pane: string; tab: string; presentation: string } | null | undefined;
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
    items?: ReadonlyArray<{
      id: string;
      label: string;
      description?: string | null | undefined;
      detail?: string | null | undefined;
      hint?: string | null | undefined;
      icon?: string | { file: string } | { folder: string } | null | undefined;
      selected?: boolean | null | undefined;
      tabs?: ReadonlyArray<string> | null | undefined;
      section?: string | null | undefined;
      badge?: {
        text: string;
        color: string;
      } | null | undefined;
      disabled?: boolean | null | undefined;
      actions?: ReadonlyArray<string> | null | undefined;
      opens?: boolean | null | undefined;
      command?: string | null | undefined;
    }> | null | undefined;
    queried: boolean;
    highlights: boolean;
    opens: boolean;
    tabs?: ReadonlyArray<{
      id: string;
      label: string;
      placeholder?: string | null | undefined;
    }> | null | undefined;
    initialTab?: string | null | undefined;
    sections?: ReadonlyArray<{
      id: string;
      label?: string | null | undefined;
    }> | null | undefined;
    actions?: ReadonlyArray<{
      id: string;
      label: string;
      icon?: string | { file: string } | { folder: string } | null | undefined;
    }> | null | undefined;
    toggles?: ReadonlyArray<{
      id: string;
      icon: string | { file: string } | { folder: string };
      tooltip?: string | null | undefined;
      toggled?: boolean | null | undefined;
    }> | null | undefined;
    query?: string | null | undefined;
    path: ReadonlyArray<string>;
    levels: ReadonlyArray<{
      title: string;
      items?: ReadonlyArray<{
        id: string;
        label: string;
        description?: string | null | undefined;
        detail?: string | null | undefined;
        hint?: string | null | undefined;
        icon?: string | { file: string } | { folder: string } | null | undefined;
        selected?: boolean | null | undefined;
        tabs?: ReadonlyArray<string> | null | undefined;
        section?: string | null | undefined;
        badge?: {
          text: string;
          color: string;
        } | null | undefined;
        disabled?: boolean | null | undefined;
        actions?: ReadonlyArray<string> | null | undefined;
        opens?: boolean | null | undefined;
        command?: string | null | undefined;
      }> | null | undefined;
      queried?: boolean | null | undefined;
      tabs?: ReadonlyArray<{
        id: string;
        label: string;
        placeholder?: string | null | undefined;
      }> | null | undefined;
      initialTab?: string | null | undefined;
      sections?: ReadonlyArray<{
        id: string;
        label?: string | null | undefined;
      }> | null | undefined;
      actions?: ReadonlyArray<{
        id: string;
        label: string;
        icon?: string | { file: string } | { folder: string } | null | undefined;
      }> | null | undefined;
    }>;
    acceptsQuery?: boolean | null | undefined;
    restoreQuery?: boolean | null | undefined;
    badgeSide?: "start" | "end" | null | undefined;
  };
}

/** What the callbacks of pickers and text fields answer, by kind. */
interface HostAnswers {
  fieldFeedback: {
    message?: string | null | undefined;
    items?: ReadonlyArray<{
      label: string;
      value: string;
      description?: string | null | undefined;
      hint?: string | null | undefined;
      icon?: string | { file: string } | { folder: string } | null | undefined;
      matches?: ReadonlyArray<readonly [number, number]> | null | undefined;
      descriptionMatches?: ReadonlyArray<readonly [number, number]> | null | undefined;
    }> | null | undefined;
  };
  pickerAnswer: {
    rows: ReadonlyArray<{
      id: string;
      label: string;
      description?: string | null | undefined;
      detail?: string | null | undefined;
      hint?: string | null | undefined;
      icon?: string | { file: string } | { folder: string } | null | undefined;
      selected?: boolean | null | undefined;
      tabs?: ReadonlyArray<string> | null | undefined;
      section?: string | null | undefined;
      badge?: {
        text: string;
        color: string;
      } | null | undefined;
      disabled?: boolean | null | undefined;
      actions?: ReadonlyArray<string> | null | undefined;
      opens?: boolean | null | undefined;
      command?: string | null | undefined;
    } & { labelMatches?: ReadonlyArray<readonly [number, number]> | null | undefined; descriptionMatches?: ReadonlyArray<readonly [number, number]> | null | undefined }>;
    sections?: ReadonlyArray<{
      id: string;
      label?: string | null | undefined;
    }> | null | undefined;
    footer?: string | null | undefined;
    tab?: string | null | undefined;
    more?: boolean | null | undefined;
    opens?: boolean | null | undefined;
  };
  pickerLevel: {
    title: string;
    items?: ReadonlyArray<{
      id: string;
      label: string;
      description?: string | null | undefined;
      detail?: string | null | undefined;
      hint?: string | null | undefined;
      icon?: string | { file: string } | { folder: string } | null | undefined;
      selected?: boolean | null | undefined;
      tabs?: ReadonlyArray<string> | null | undefined;
      section?: string | null | undefined;
      badge?: {
        text: string;
        color: string;
      } | null | undefined;
      disabled?: boolean | null | undefined;
      actions?: ReadonlyArray<string> | null | undefined;
      opens?: boolean | null | undefined;
      command?: string | null | undefined;
    }> | null | undefined;
    queried?: boolean | null | undefined;
    tabs?: ReadonlyArray<{
      id: string;
      label: string;
      placeholder?: string | null | undefined;
    }> | null | undefined;
    initialTab?: string | null | undefined;
    sections?: ReadonlyArray<{
      id: string;
      label?: string | null | undefined;
    }> | null | undefined;
    actions?: ReadonlyArray<{
      id: string;
      label: string;
      icon?: string | { file: string } | { folder: string } | null | undefined;
    }> | null | undefined;
  };
}
