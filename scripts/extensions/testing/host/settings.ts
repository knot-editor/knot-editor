// Setting definitions and values.
import type * as Knot from "knot";
import { disposers, hostError, json, state, type FakeSettingValue, type KnotApi } from "./state.js";

const settingTypes: Record<Knot.SettingType, (value: unknown) => boolean> = {
  boolean: (value) => typeof value === "boolean",
  integer: (value) => Number.isSafeInteger(value),
  number: (value) => Number.isFinite(value),
  string: (value) => typeof value === "string",
  integers: (value) => Array.isArray(value) && value.every((item) => Number.isSafeInteger(item)),
  strings: (value) => Array.isArray(value) && value.every((item) => typeof item === "string"),
  integerOrString: (value) => Number.isSafeInteger(value) || typeof value === "string",
};

export function settingScope(scope: Knot.SettingsScope | undefined) {
  return { language: scope?.language ?? null, view: scope?.view ?? null, document: scope?.document ?? null, path: scope?.path ?? null };
}

function sameScope(entry: FakeSettingValue, scope: ReturnType<typeof settingScope>) {
  return entry.language === scope.language && entry.view === scope.view && entry.document === scope.document && entry.path === scope.path;
}

// `*` stays within a folder and `**` crosses folders, `**/` also matching no folder; a trailing `/**` also matches nothing below.
function pathGlobMatches(glob: string, path: string): boolean {
  const star = (part: string) => part.split("*").map((piece) => piece.replace(/[.+^${}()|[\]\\?]/g, "\\$&")).join("[^/]*");
  const pattern = glob
    .split("**/")
    .map((section) => section.split("**").map(star).join(".*"))
    .join("(?:.*/)?");
  return new RegExp(`^${pattern}$`).test(path);
}

// The matching entry with the most facts wins, and the latest write wins a tie.
export function resolveSetting(key: string, context: ReturnType<typeof settingScope>): Knot.JsonValue | undefined {
  const definition = state.settingDefinitions.get(key);
  if (definition === undefined) return undefined;
  let best: FakeSettingValue | undefined;
  let bestFacts = -1;
  for (const entry of state.settingValues) {
    if (entry.key !== key) continue;
    if (entry.language !== null && entry.language !== context.language) continue;
    if (entry.view !== null && entry.view !== context.view) continue;
    if (entry.document !== null && entry.document !== context.document) continue;
    if (entry.path !== null && (context.path === null || !pathGlobMatches(entry.path, context.path))) continue;
    const count =
      Number(entry.language !== null) + Number(entry.view !== null) + Number(entry.document !== null) + Number(entry.path !== null);
    if (count >= bestFacts) {
      best = entry;
      bestFacts = count;
    }
  }
  return best === undefined ? definition.default : best.value;
}

async function notifySetting(key: string) {
  for (const entry of [...state.settingListeners]) {
    if (entry.key === key) await entry.listener(key as Knot.SettingKey);
  }
}

/** The value a package wrote for exactly `key` in `scope`, defined or not; undefined when none. */
export function writtenSetting(key: string, scope: Knot.SettingsScope = {}): Knot.JsonValue | undefined {
  const facts = settingScope(scope);
  return state.settingValues.find((entry) => entry.key === key && sameScope(entry, facts))?.value;
}

/** The definitions packages made, keyed by setting key. */
export function settingDefinitions(): ReadonlyMap<string, Knot.SettingDefinition> {
  return state.settingDefinitions;
}

// Values are kept in write order, so the latest entry wins a tie. The fake
// keeps mismatching pending values rather than reporting them.
export const settingsApi: KnotApi["settings"] = {
  define: async (definition) => {
    if (state.settingDefinitions.has(definition.key)) throw hostError("DuplicateSetting");
    state.settingDefinitions.set(definition.key, definition);
    const accepts = settingTypes[definition.type];
    state.settingValues = state.settingValues.filter(
      (entry) => entry.key !== definition.key || accepts(entry.value),
    );
  },
  set: async (keyOrValues: string | Partial<Knot.Settings>, valueOrScope?: unknown, scope?: Knot.SettingsScope) => {
    const values = (typeof keyOrValues === "string"
      ? { [keyOrValues]: valueOrScope }
      : keyOrValues) as Record<string, Knot.JsonValue>;
    const facts = settingScope(typeof keyOrValues === "string" ? scope : (valueOrScope as Knot.SettingsScope));
    for (const [key, value] of Object.entries(values)) {
      const definition = state.settingDefinitions.get(key);
      if (definition !== undefined && !settingTypes[definition.type](value)) {
        throw hostError("SettingTypeMismatch");
      }
    }
    for (const [key, value] of Object.entries(values)) {
      state.settingValues = state.settingValues.filter((entry) => entry.key !== key || !sameScope(entry, facts));
      state.settingValues.push({ key, ...facts, value: json(value) });
      await notifySetting(key);
    }
  },
  get: async (key, facts) => resolveSetting(key, settingScope(facts)) as never,
  reset: async (key, scope) => {
    const facts = settingScope(scope);
    const before = state.settingValues.length;
    state.settingValues = state.settingValues.filter((entry) => entry.key !== key || !sameScope(entry, facts));
    if (state.settingValues.length !== before) await notifySetting(key);
  },
  observe: async (key, listener) => {
    const entry = { key, listener };
    state.settingListeners.push(entry);
    return {
      ...disposers(async () => {
        state.settingListeners = state.settingListeners.filter((candidate) => candidate !== entry);
      }),
    };
  },
};
