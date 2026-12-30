import { disposableHandle, ownership } from "./ownership.js";
import { callable, registerCallable, request } from "./requests.js";
import { expectFunction, type Fn, type Opts, record, validateJsonValue } from "./values.js";

const settingListeners = new Map<number, Fn>();

export async function defineSetting(definition: unknown) {
  const { key, type, default: value, description }: Opts =
    record(definition, "settings.define requires a definition object");
  await request("defineSetting", { key, type, default: value, description });
}
export async function setSettings(keyOrValues: Native, valueOrScope?: Native, scope?: Native) {
  await request("setSettings", typeof keyOrValues === "string"
    ? { values: { [keyOrValues]: valueOrScope }, scope }
    : { values: keyOrValues, scope: valueOrScope });
}
export async function getSetting(key: Native, scope: Native) {
  const value = await request("getSetting", { key, scope });
  return value === null ? undefined : (validateJsonValue(value) as Native);
}
export async function resetSetting(key: Native, scope: Native) {
  await request("resetSetting", { key, scope });
}
export async function observeSetting(key: Native, listener: unknown) {
  expectFunction(listener, "settings.observe requires a listener");
  const subscription = await registerCallable(
    (subscription: number) => settingListeners.set(subscription, listener),
    () => request("observeSetting", { key }));
  const owned = ownership(() => settingListeners.delete(subscription),
    () => request("unobserveSetting", { subscription }));
  return disposableHandle(owned);
}
globalThis.__knotDispatchSettingChange = async (subscription, key) => {
  const listener = await callable(settingListeners, subscription);
  if (listener) await listener(key);
};
