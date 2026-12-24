import type { KeymapPreset, KeymapPresetBinding } from "knot";

export type Platform = "macos" | "windows" | "linux";
export type Bindings = KeymapPreset["bindings"];
/** A key, its command (null unbinds it), and the view kind and key context it applies in. */
export type Entry = readonly [key: string, command: string | null, view?: string, context?: string];

/** The base bindings with each entry's key, view, and context replaced, then
 * the entries that bind a command. */
export function derive(base: Bindings, entries: readonly Entry[]): KeymapPresetBinding[] {
  const replaced = new Set(entries.map(([key, , view, context]) => `${key}\0${view ?? ""}\0${context ?? ""}`));
  const kept = base.filter((binding) =>
    !replaced.has(`${binding.key}\0${binding.view ?? ""}\0${binding.context ?? ""}`)
  );
  const added = entries.flatMap(([key, command, view, context]): KeymapPresetBinding[] =>
    command === null ? [] : [{ key, command, view: view ?? null, context: context ?? null }]
  );
  return [...kept, ...added];
}
