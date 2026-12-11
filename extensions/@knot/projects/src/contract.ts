// What `@knot/projects` offers other packages: which project owns a file. A
// package imports `projects` from "@knot/projects" and lists `@knot/projects`
// in its manifest's `optional`. This module is pure schema code, so it
// imports only "knot/contract".
import { defineContract, s } from "knot/contract";

const owner = s.object({
  id: s.string(),
  name: s.string(),
  badge: s.object({ text: s.string(), color: s.string() }),
});

/** Project ownership of files. */
export const projects = defineContract("projects", {
  /** The owner of each file URI, in order, or null for a file under no project.
   * The owner is the project with the deepest root containing the file, the
   * most recently opened among equal roots. */
  owners: s.fn(s.array(s.string()), s.array(s.nullable(owner))),
});
