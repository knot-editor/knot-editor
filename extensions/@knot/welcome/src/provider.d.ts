// The part of `@knot/welcome`'s contracts that section providers use. A bundled
// package compiles alone, so it cannot import this package's TypeScript
// source for its types; this declaration restates the shapes the schemas check
// on every call (see contract.ts). Each provider's tsconfig includes it.
declare module "@knot/welcome" {
  import type { JsonValue } from "knot";
  import type { Contract, FnSchema } from "knot/contract";

  export const welcome: Contract<{
    register: FnSchema<{ id: string; title: string }, void>;
    changed: FnSchema<string, void>;
  }>;

  /** The contract of the section `id`, served by its provider. */
  export function sectionContract(id: string): Contract<{
    rows: FnSchema<
      { roots: readonly string[]; limit: number },
      readonly { label: string; detail?: string | null; command: string; arguments?: JsonValue }[]
    >;
  }>;
}
