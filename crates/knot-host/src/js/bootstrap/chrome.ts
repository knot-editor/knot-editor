import { disposableHandle, ownership } from "./ownership.js";
import { request } from "./requests.js";
import { windowAuthority } from "./targets.js";
import { transientTarget } from "./transient.js";
import { type Opts, record } from "./values.js";

export async function openExternal(url: Native) {
  await request("openExternal", { url });
}

export async function writeClipboardText(text: Native) {
  await request("writeClipboardText", { text });
}

export function readClipboardText() {
  return request("readClipboardText");
}

export async function showNotice(options: Opts) {
  const target = transientTarget(options);
  const { message, title, severity, autoDismiss, actions, system } = options;
  return request("showNotice", { message, title, severity, autoDismiss, actions, target, system });
}
export async function showMessage(text: Native, options?: unknown) {
  const target = options == null ? null : transientTarget(options);
  await request("showMessage", { text, target });
}
export async function markNotificationsRead(ids: Native) {
  await request("markNotificationsRead", { ids });
}
export async function dismissNotification(id: Native) {
  await request("dismissNotification", { id });
}
export async function clearNotifications() {
  await request("clearNotifications");
}

export async function registerStatusItem(id: Native, options: Native) {
  const registration = await request("registerStatusItem", { id, options });
  const owned = ownership(() => {}, () => request("unregisterStatusItem", { registration }));
  return Object.freeze({
    id,
    async update(options: Native, scope?: unknown) {
      owned.assertActive();
      const window = scope == null ? null : windowAuthority(record(scope, "status item scope must be an object").window);
      await owned.track(request("updateStatusItem", { registration, options, window }));
    },
    [Symbol.asyncDispose]: () => owned.dispose(),
  });
}

export async function createDecorationSource() {
  const source = await request("createDecorationSource");
  const owned = ownership(() => {}, () => request("removeDecorationSource", { source }));
  return Object.freeze({
    async set(decorations: Native) {
      owned.assertActive();
      await owned.track(request("setDecorations", { source, decorations }));
    },
    async clear() {
      owned.assertActive();
      await owned.track(request("clearDecorations", { source }));
    },
    [Symbol.asyncDispose]: () => owned.dispose(),
  });
}

export async function addMenuItem(location: Native, item: Native) {
  const registration = await request("addMenuItem", { location, item });
  const owned = ownership(() => {}, () => request("removeMenuItem", { registration }));
  return disposableHandle(owned);
}
