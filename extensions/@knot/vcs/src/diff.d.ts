// The `diff` contract of `@knot/diff` that this package calls. A bundled
// package compiles alone, so it cannot import the provider's TypeScript
// source for its types; this declaration restates the shape the provider's
// schema checks on every call (see diff/src/contract.ts).
declare module "@knot/diff" {
  import type { Contract, FnSchema } from "knot/contract";
  import type { JsonValue } from "knot";

  type Snapshot = { readonly label: string; readonly text: string; readonly language?: string };
  type Action = { readonly label: string; readonly icon: string; readonly command: string; readonly arguments?: JsonValue; readonly toggled?: boolean; readonly placement?: "start" | "end" };
  type Open = { readonly label: string; readonly document: string };

  export const diffs: Contract<{
    open: FnSchema<
      { readonly original: Snapshot | Open; readonly modified: Snapshot | Open; readonly title?: string; readonly path?: string; readonly line?: number; readonly preview?: boolean; readonly focus?: boolean; readonly staged?: string; readonly actions?: readonly Action[] },
      string
    >;
    setActions: FnSchema<{ readonly id: string; readonly actions: readonly Action[] }, void>;
    setText: FnSchema<{ readonly id: string; readonly side: "original" | "modified" | "staged"; readonly text: string; readonly label?: string }, void>;
    keep: FnSchema<string, void>;
    activate: FnSchema<{ readonly id: string; readonly focus?: boolean }, void>;
    close: FnSchema<string, void>;
  }>;
}
