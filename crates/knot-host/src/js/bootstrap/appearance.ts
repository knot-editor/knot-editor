import { disposableHandle, ownership } from "./ownership.js";
import { request } from "./requests.js";
import { expectRecord, record, string } from "./values.js";

const hexColor = /^#(?:[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;
function themeColor(value: unknown, name: unknown) {
  if (typeof value !== "string" || !hexColor.test(value)) {
    throw new TypeError(`theme color ${name} must be #rrggbb or #rrggbbaa`);
  }
  return value;
}
function syntaxStyle(value: unknown, capture: string) {
  expectRecord(value, `syntax style ${capture} must be an object`);
  const style: {
    color?: string; fontStyle?: "normal" | "italic"; fontWeight?: number;
    underline?: boolean; strikethrough?: boolean;
  } = {};
  for (const [field, entry] of Object.entries(value)) {
    if (entry === undefined) continue;
    if (field === "color") style.color = themeColor(entry, capture);
    else if (field === "fontStyle") {
      if (entry !== "normal" && entry !== "italic") {
        throw new TypeError(`syntax style ${capture} fontStyle must be "normal" or "italic"`);
      }
      style.fontStyle = entry;
    } else if (field === "fontWeight") {
      if (typeof entry !== "number" || !Number.isInteger(entry) || entry < 100 || entry > 900) {
        throw new TypeError(`syntax style ${capture} fontWeight must be an integer from 100 to 900`);
      }
      style.fontWeight = entry;
    } else if (field === "underline" || field === "strikethrough") {
      if (typeof entry !== "boolean") throw new TypeError(`syntax style ${capture} ${field} must be boolean`);
      style[field] = entry;
    } else {
      throw new TypeError(`syntax style ${capture} has unknown field ${field}`);
    }
  }
  return style;
}
export async function registerTheme(definition: unknown) {
  const value = record(definition, "themes.register requires a theme object");
  const name = string(value.name, "theme name must be text");
  if (name.length === 0) throw new TypeError("theme name must be nonempty");
  if (value.appearance !== "dark" && value.appearance !== "light") {
    throw new TypeError('theme appearance must be "dark" or "light"');
  }
  const colors: Record<string, string> = {};
  for (const [key, color] of Object.entries(record(value.colors ?? {}, "theme colors must be an object"))) {
    if (color !== undefined) colors[key] = themeColor(color, key);
  }
  const syntax: Record<string, ReturnType<typeof syntaxStyle>> = {};
  for (const [capture, style] of Object.entries(record(value.syntax ?? {}, "theme syntax must be an object"))) {
    if (style !== undefined) syntax[capture] = syntaxStyle(style, capture);
  }
  const chrome: Record<string, number> = {};
  for (const [key, entry] of Object.entries(record(value.chrome ?? {}, "theme chrome must be an object"))) {
    if (entry === undefined) continue;
    if (typeof entry !== "number" || !Number.isFinite(entry)) {
      throw new TypeError(`theme chrome ${key} must be a number`);
    }
    chrome[key] = entry;
  }
  const registration = await request("registerTheme",
    { name, appearance: value.appearance, colors, syntax, chrome });
  const owned = ownership(() => {}, () => request("unregisterTheme", registration));
  return disposableHandle(owned);
}
export async function getTheme(name: unknown) {
  const theme = await request("getTheme", string(name, "theme name must be text"));
  if (theme === null) return null;
  const syntax = Object.fromEntries(Object.entries(theme.syntax)
    .map(([capture, style]) => [capture, Object.freeze(style)]));
  return Object.freeze({ ...theme, colors: Object.freeze(theme.colors), syntax: Object.freeze(syntax) });
}
export async function listThemes() {
  return Object.freeze((await request("listThemes")).map((theme: Native) => Object.freeze(theme)));
}
export async function defineColor(definition: unknown) {
  const value = record(definition, "themes.defineColor requires a definition object");
  const key = string(value.key, "color key must be text");
  if (key.length === 0) throw new TypeError("color key must be nonempty");
  const description = string(value.description, "color description must be text");
  const defaults = record(value.defaults, "color defaults must be an object");
  const fallback = (appearance: "dark" | "light") => {
    const entry = string(defaults[appearance], `color default ${appearance} must be text`);
    if (entry.length === 0 || (entry.startsWith("#") && !hexColor.test(entry))) {
      throw new TypeError(`color default ${appearance} must be #rrggbb, #rrggbbaa, or a color key`);
    }
    return entry;
  };
  await request("defineColor", key, description, fallback("dark"), fallback("light"));
}
function iconSpec(value: unknown, name: unknown) {
  const spec = record(value, `icon ${name} must be a definition object`);
  return Object.fromEntries(Object.entries(spec).filter(([, entry]) => entry !== undefined));
}
export async function defineIcon(name: unknown, definition: unknown) {
  const key = string(name, "icon name must be text");
  await request("defineIcon", key, iconSpec(definition, key));
}
export async function overrideIcon(name: unknown, definition: unknown) {
  const key = string(name, "icon name must be text");
  const registration = await request("registerIconOverride", key, iconSpec(definition, key));
  const owned = ownership(() => {}, () => request("unregisterIconOverride", registration));
  return disposableHandle(owned);
}
export async function associateIcons(patterns: unknown) {
  const value = record(patterns, "icons.associate requires patterns");
  const claims = ["files", "extensions", "folders"].map((field) => {
    const entries = record(value[field] ?? {}, `icon associations of ${field} must be an object`);
    for (const name of Object.values(entries)) string(name, "associated icon names must be text");
    return entries;
  });
  const registration = await request("registerIconAssociation", ...claims);
  const owned = ownership(() => {}, () => request("unregisterIconAssociation", registration));
  return disposableHandle(owned);
}
export async function registerIconPack(definition: unknown) {
  const value = record(definition, "icons.registerPack requires a pack object");
  const name = string(value.name, "icon pack name must be text");
  const icons: Record<string, ReturnType<typeof iconSpec>> = {};
  for (const [key, spec] of Object.entries(record(value.icons, "icon pack icons must be an object"))) {
    if (spec !== undefined) icons[key] = iconSpec(spec, key);
  }
  const registration = await request("registerIconPack", name, icons);
  const owned = ownership(() => {}, () => request("unregisterIconPack", registration));
  return disposableHandle(owned);
}
export async function listIconPacks() {
  return Object.freeze(await request("listIconPacks"));
}
