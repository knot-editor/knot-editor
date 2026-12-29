// Themes and icons.
import type * as Knot from "knot";
import { CAPTURE_NAMES, NATIVE_COLOR_KEYS, NATIVE_ICON_NAMES } from "./native.js";
import { resolveSetting, settingScope } from "./settings.js";
import { disposers, hostError, state, type KnotApi } from "./state.js";

/** The definition `name` has: an override, else the pack `icons.pack`
 * selects, else a package default; null for a native or unknown name. */
export function resolveIcon(name: string): Knot.IconDefinition | null {
  const overridden = [...state.iconOverrides].reverse().find((entry) => entry.name === name);
  if (overridden !== undefined) return overridden.definition;
  const selected = resolveSetting("icons.pack", settingScope(undefined));
  const pack = [...state.iconPacks].reverse().find((candidate) => candidate.name === selected);
  return pack?.icons[name] ?? state.iconDefaults.get(name) ?? null;
}

function checkedIcon(definition: Knot.IconDefinition): Knot.IconDefinition {
  const { svg, lucide, color } = definition as { svg?: string; lucide?: string; color?: string };
  if ((svg === undefined) === (lucide === undefined)) {
    throw new TypeError("an icon needs exactly one of svg and lucide");
  }
  if (color === "original" && svg === undefined) {
    throw new TypeError("only an svg icon can keep its original colors");
  }
  return definition;
}

/** Every live extension color definition, in definition order. */
export function colorDefinitions(): readonly Knot.ColorDefinition[] {
  return [...state.colors.values()];
}

// The fake neither validates colors nor selects a theme.
export const themesApi: KnotApi["themes"] = {
  register: async (definition) => {
    const unknown = Object.keys(definition.syntax ?? {}).find((name) =>
      !CAPTURE_NAMES.some((capture) => capture === name || capture.startsWith(`${name}.`)));
    if (unknown !== undefined) throw hostError("UnknownCapture");
    state.themes.push(definition);
    return {
      ...disposers(async () => {
        state.themes = state.themes.filter((candidate) => candidate !== definition);
      }),
    };
  },
  // Later registrations win, as in the native registry.
  get: async (name) => {
    const definition = [...state.themes].reverse().find((candidate) => candidate.name === name);
    return definition === undefined
      ? null
      : {
          ...definition,
          colors: definition.colors ?? {},
          syntax: definition.syntax ?? {},
          chrome: definition.chrome ?? {},
        };
  },
  list: async () => {
    const byName = new Map(state.themes.map((definition) => [definition.name, definition.appearance]));
    return [...byName]
      .map(([name, appearance]) => ({ name, appearance }))
      .sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
  },
  defineColor: async (definition) => {
    if (NATIVE_COLOR_KEYS.includes(definition.key) || state.colors.has(definition.key)) {
      throw hostError("DuplicateColor");
    }
    state.colors.set(definition.key, definition);
  },
};

export const iconsApi: KnotApi["icons"] = {
  define: async (name, definition) => {
    if (NATIVE_ICON_NAMES.includes(name) || state.iconDefaults.has(name)) throw hostError("DuplicateIcon");
    state.iconDefaults.set(name, checkedIcon(definition));
  },
  override: async (name, definition) => {
    const entry = { name, definition: checkedIcon(definition) };
    state.iconOverrides.push(entry);
    return {
      ...disposers(async () => {
        state.iconOverrides = state.iconOverrides.filter((candidate) => candidate !== entry);
      }),
    };
  },
  associate: async () => {
    return disposers(async () => {});
  },
  registerPack: async (pack) => {
    for (const definition of Object.values(pack.icons)) checkedIcon(definition);
    state.iconPacks.push(pack);
    return {
      ...disposers(async () => {
        state.iconPacks = state.iconPacks.filter((candidate) => candidate !== pack);
      }),
    };
  },
  listPacks: async () => [...new Set(state.iconPacks.map((pack) => pack.name))].sort(),
};
