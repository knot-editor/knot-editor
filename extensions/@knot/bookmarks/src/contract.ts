// What `@knot/bookmarks` offers other packages: Vim's letter marks as named
// bookmarks. A package lists `@knot/bookmarks` in its manifest's `optional` and
// reaches `bookmarks` with `await import("@knot/bookmarks")`. This module is
// pure schema code, so it imports only "knot/contract".
import { defineContract, s } from "knot/contract";

const name = s.string();
const position = s.object({ uri: s.string(), offset: s.int() });
const listed = s.object({
  name,
  uri: s.string(),
  offset: s.int(),
  /** Zero-based line and the byte column in it. */
  line: s.int(),
  column: s.int(),
});

/** Named bookmarks: a lowercase name belongs to one file, an uppercase name
 * to the single global bookmark of that name. */
export const bookmarks = defineContract("bookmarks", {
  /** Sets the bookmark `name` at the byte `offset` of the open file `uri`, or
   * moves it there. */
  set: s.fn(s.object({ name, uri: s.string(), offset: s.int() }), s.void()),
  /** Where the bookmark `name` is, or null when none is set. `uri` names the
   * file of a lowercase name and is ignored for an uppercase one. */
  get: s.fn(s.object({ name, uri: s.string() }), s.nullable(position)),
  /** Removes the bookmarks `names` of the file `uri`; an uppercase name is
   * removed wherever it is. */
  remove: s.fn(s.object({ names: s.array(name), uri: s.string() }), s.void()),
  /** Every named bookmark, with its line and column. */
  list: s.fn(s.void(), s.array(listed)),
});
