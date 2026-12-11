// The part of `@knot/projects`' `projects` contract that other packages call. A
// bundled package compiles alone, so it cannot import this package's
// TypeScript source for its types; this declaration restates the shape the
// schema checks on every call (see contract.ts). Each consumer's tsconfig
// includes it.
declare module "@knot/projects" {
  import type { Contract, FnSchema } from "knot/contract";

  export const projects: Contract<{
    owners: FnSchema<
      readonly string[],
      ({ id: string; name: string; badge: { text: string; color: string } } | null)[]
    >;
  }>;
}
