// The part of `@knot/bookmarks`' `bookmarks` contract Vim calls. A bundled
// package compiles alone, so it cannot import the provider's TypeScript
// source for its types; this declaration restates the shape the provider's
// schema checks on every call (see bookmarks/src/contract.ts).
declare module "@knot/bookmarks" {
  import type { Contract, FnSchema } from "knot/contract";

  /** Where a named bookmark is: a file and a byte offset in it. */
  export interface BookmarkPosition {
    readonly uri: string;
    readonly offset: number;
  }

  export const bookmarks: Contract<{
    set: FnSchema<{ name: string; uri: string; offset: number }, void>;
    get: FnSchema<{ name: string; uri: string }, BookmarkPosition | null>;
  }>;
}
