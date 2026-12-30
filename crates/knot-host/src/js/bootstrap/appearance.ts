import { disposableHandle, ownership } from "./ownership.js";
import { request } from "./requests.js";
import { type Opts, record } from "./values.js";

export async function registerTheme(definition: unknown) {
  const { name, appearance, colors, syntax, chrome }: Opts =
    record(definition, "themes.register requires a theme object");
  const registration = await request("registerTheme", { name, appearance, colors, syntax, chrome });
  const owned = ownership(() => {}, () => request("unregisterTheme", { registration }));
  return disposableHandle(owned);
}
export async function getTheme(name: Native) {
  const theme = await request("getTheme", { name });
  if (theme === null) return null;
  const syntax = Object.fromEntries(Object.entries(theme.syntax)
    .map(([capture, style]) => [capture, Object.freeze(style)]));
  return Object.freeze({ ...theme, colors: Object.freeze(theme.colors), syntax: Object.freeze(syntax) });
}
export async function listThemes() {
  return Object.freeze((await request("listThemes")).map((theme: Native) => Object.freeze(theme)));
}
export async function defineColor(definition: unknown) {
  const { key, description, defaults }: Opts =
    record(definition, "themes.defineColor requires a definition object");
  await request("defineColor", { key, description, defaults });
}
export async function defineIcon(name: Native, definition: Native) {
  await request("defineIcon", { name, definition });
}
export async function overrideIcon(name: Native, definition: Native) {
  const registration = await request("registerIconOverride", { name, definition });
  const owned = ownership(() => {}, () => request("unregisterIconOverride", { registration }));
  return disposableHandle(owned);
}
export async function associateIcons(patterns: unknown) {
  const { files, extensions, folders }: Opts = record(patterns, "icons.associate requires patterns");
  const registration = await request("registerIconAssociation", { files, extensions, folders });
  const owned = ownership(() => {}, () => request("unregisterIconAssociation", { registration }));
  return disposableHandle(owned);
}
export async function registerIconPack(definition: unknown) {
  const { name, icons }: Opts = record(definition, "icons.registerPack requires a pack object");
  const registration = await request("registerIconPack", { name, icons });
  const owned = ownership(() => {}, () => request("unregisterIconPack", { registration }));
  return disposableHandle(owned);
}
export async function listIconPacks() {
  return Object.freeze(await request("listIconPacks"));
}
