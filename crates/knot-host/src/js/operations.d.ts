// Generated from the Rust argument structs by `just operation-types`. After
// changing a struct, run it before using the change in the facade, whose type
// check would otherwise fail the build that generates this file.

/** The named arguments of each host operation that takes them. */
interface HostOperations {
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
}
