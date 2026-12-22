// What `@knot/welcome` defines for packages that add a section to the welcome
// surface, in both directions because no callbacks cross a contract and
// `client()` binds only the latest registration. A provider lists
// `@knot/welcome` in its manifest's `optional` and reaches this module with
// `await import("@knot/welcome")`. This module is pure schema code, so it
// imports only "knot/contract".
import { defineContract, s } from "knot/contract";

/** Served by `@knot/welcome`, called by providers. */
export const welcome = defineContract("welcome", {
  /** Announces the section `id`, titled `title`, whose `sectionContract(id)` the caller serves. */
  register: s.fn(s.object({ id: s.string(), title: s.string() }), s.void()),
  /** The section's rows changed, so the surfaces pull them again. */
  changed: s.fn(s.string(), s.void()),
});

/** One entry of a section: running it runs `command` with `arguments`. */
const row = s.object({
  label: s.string(),
  detail: s.optional(s.nullable(s.string())),
  /** An icon name, or `{ file }` or `{ folder }` with a name the icon associations resolve. */
  icon: s.optional(s.union([s.string(), s.object({ file: s.string() }), s.object({ folder: s.string() })])),
  /** Colored labels shown beside the icon, like a project's initials badge. */
  pills: s.optional(s.array(s.object({ text: s.string(), color: s.string() }))),
  command: s.string(),
  arguments: s.optional(s.json()),
});

const sections = new Map<string, ReturnType<typeof defineSection>>();

function defineSection(id: string) {
  return defineContract(`section.${id}`, {
    /** At most `limit` rows of the section for a window with these root URIs, most relevant first. */
    rows: s.fn(s.object({ roots: s.array(s.string()), limit: s.int() }), s.array(row)),
  });
}

/**
 * The contract of the section `id`, served by its provider and called by
 * `@knot/welcome`. The same `id` yields the same contract.
 */
export function sectionContract(id: string) {
  if (typeof id !== "string" || id === "") throw new TypeError("sectionContract requires a section ID");
  let contract = sections.get(id);
  if (contract === undefined) {
    contract = defineSection(id);
    sections.set(id, contract);
  }
  return contract;
}
