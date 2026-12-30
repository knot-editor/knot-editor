import { disposableHandle, ownership } from "./ownership.js";
import { callable, registerCallable, request } from "./requests.js";
import { expectFunction, expectRecord, type Fn, optionalText, record, string, validateJsonValue } from "./values.js";

const settingTypes = {
  boolean: (value: unknown) => typeof value === "boolean",
  integer: Number.isSafeInteger,
  number: Number.isFinite,
  string: (value: unknown) => typeof value === "string",
  strings: (value: unknown) => Array.isArray(value) && value.every((item) => typeof item === "string"),
};
const settingListeners = new Map<number, Fn>();

function settingKey(value: unknown) {
  if (typeof value !== "string" || value.length === 0) throw new TypeError("setting key must be nonempty text");
  return value;
}
function settingsScope(value: unknown) {
  if (value == null) return [null, null, null, null];
  expectRecord(value, "settings scope must be an object");
  return [optionalText(value.language), optionalText(value.view), optionalText(value.document), optionalText(value.path)];
}
export async function defineSetting(definition: unknown) {
  const value = record(definition, "settings.define requires a definition object");
  const key = settingKey(value.key);
  const type = string(value.type, "setting type must be text");
  if (!Object.hasOwn(settingTypes, type)) {
    throw new TypeError("setting type must be boolean, integer, number, string, or strings");
  }
  if (!settingTypes[type as keyof typeof settingTypes](value.default)) throw new TypeError(`setting default must be of type ${type}`);
  const description = string(value.description, "setting description must be text");
  await request("defineSetting", key, type, value.default, description);
}
export async function setSettings(keyOrValues: unknown, valueOrScope?: unknown, scope?: unknown) {
  let values;
  if (typeof keyOrValues === "string") {
    values = { [settingKey(keyOrValues)]: valueOrScope };
  } else {
    values = record(keyOrValues, "settings.set requires a key or an object of values");
    scope = valueOrScope;
    Object.keys(values).forEach(settingKey);
  }
  const converted = Object.create(null);
  for (const key of Object.keys(values)) {
    if (values[key] === undefined) throw new TypeError("setting values must be JSON values");
    converted[key] = validateJsonValue(values[key]);
  }
  await request("setSettings", converted, ...settingsScope(scope));
}
export async function getSetting(key: unknown, facts: unknown) {
  const value = await request("getSetting", settingKey(key), ...settingsScope(facts));
  return value === null ? undefined : (validateJsonValue(value) as Native);
}
export async function resetSetting(key: unknown, scope: unknown) {
  await request("resetSetting", settingKey(key), ...settingsScope(scope));
}
export async function observeSetting(key: unknown, listener: unknown) {
  settingKey(key);
  expectFunction(listener, "settings.observe requires a listener");
  const subscription = await registerCallable(
    (subscription: number) => settingListeners.set(subscription, listener),
    () => request("observeSetting", key));
  const owned = ownership(() => settingListeners.delete(subscription),
    () => request("unobserveSetting", subscription));
  return disposableHandle(owned);
}
globalThis.__knotDispatchSettingChange = async (subscription, key) => {
  const listener = await callable(settingListeners, subscription);
  if (listener) await listener(key);
};
