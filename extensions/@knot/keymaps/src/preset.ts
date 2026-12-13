import type { KeymapPreset, KeymapPresetBinding } from "knot";

export type Platform = "macos" | "windows" | "linux";
export type Bindings = KeymapPreset["bindings"];
/** A key, its command (null unbinds it), and the view kind it applies in. */
export type Entry = readonly [key: string, command: string | null, view?: string];

/** The base bindings with each entry's key and view replaced, then the
 * entries that bind a command. Keys scoped by a context are never replaced. */
export function derive(base: Bindings, entries: readonly Entry[]): KeymapPresetBinding[] {
  const replaced = new Set(entries.map(([key, , view]) => `${key}\0${view ?? ""}`));
  const kept = base.filter((binding) =>
    binding.context !== null || !replaced.has(`${binding.key}\0${binding.view ?? ""}`)
  );
  const added = entries.flatMap(([key, command, view]): KeymapPresetBinding[] =>
    command === null ? [] : [{ key, command, view: view ?? null }]
  );
  return [...kept, ...added];
}
