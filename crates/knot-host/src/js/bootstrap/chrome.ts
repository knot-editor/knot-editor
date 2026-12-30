import { disposableHandle, ownership } from "./ownership.js";
import { request } from "./requests.js";
import { windowAuthority } from "./targets.js";
import { transientTarget } from "./transient.js";
import {
  arrayItems, iconRef, isNonNegativeInteger, optionalText, type Opts, type Rec, record, string, textList,
  validateJsonValue,
} from "./values.js";

export async function openExternal(url: unknown) {
  if (typeof url !== "string" || !/^(https?|mailto):/i.test(url)) {
    throw new TypeError("url must be an http, https, or mailto URL");
  }
  await request("openExternal", url);
}

export async function writeClipboardText(text: unknown) {
  if (typeof text !== "string") {
    throw new TypeError("workbench.writeClipboardText requires text");
  }
  await request("writeClipboardText", text);
}

export function readClipboardText() {
  return request("readClipboardText");
}

const NOTICE_SEVERITIES: readonly unknown[] = ["info", "warning", "error"];
function noticeAction(value: unknown) {
  const action = record(value, "notice action must be an object");
  const command = record(action.command, "notice action command must be an object");
  return {
    title: string(action.title, "notice action title must be text"),
    command: {
      name: string(command.name, "notice action command name must be text"),
      arguments: command.arguments === undefined ? null : validateJsonValue(command.arguments),
    },
  };
}
export async function showNotice(options: Opts) {
  const target = transientTarget(options);
  const severity = options.severity ?? "info";
  if (!NOTICE_SEVERITIES.includes(severity)) {
    throw new TypeError('notice severity must be "info", "warning", or "error"');
  }
  if (options.autoDismiss != null && typeof options.autoDismiss !== "boolean") {
    throw new TypeError("notice autoDismiss must be a boolean");
  }
  return request("showNotice", {
    message: string(options.message, "notice message must be text"),
    title: optionalText(options.title),
    severity,
    autoDismiss: options.autoDismiss ?? null,
    actions: options.actions == null ? [] : arrayItems(options.actions, noticeAction),
  }, target);
}
export async function showMessage(text: unknown, options?: unknown) {
  const target = options == null ? null : transientTarget(options);
  await request("showMessage", string(text, "message must be text"), target);
}
function noticeId(value: unknown) {
  if (!isNonNegativeInteger(value)) throw new TypeError("notice ID must be an integer");
  return value;
}
export async function markNotificationsRead(ids: unknown) {
  await request("markNotificationsRead", arrayItems(ids, noticeId));
}
export async function dismissNotification(id: unknown) {
  await request("dismissNotification", noticeId(id));
}
export async function clearNotifications() {
  await request("clearNotifications");
}

function statusItemValue(options: unknown) {
  const value = record(options, "status item options must be an object");
  const command = value.command == null ? null : record(value.command, "status item command must be an object");
  const side = value.side ?? "left";
  if (side !== "left" && side !== "right") throw new TypeError('status item side must be "left" or "right"');
  const placement = value.placement ?? "statusBar";
  if (placement !== "statusBar" && placement !== "toolbar") {
    throw new TypeError('status item placement must be "statusBar" or "toolbar"');
  }
  const priority = value.priority ?? 0;
  if (!Number.isSafeInteger(priority)) throw new TypeError("status item priority must be an integer");
  const badge = value.badge == null ? null : record(value.badge, "status item badge must be an object");
  return {
    text: string(value.text, "status item text must be text"),
    badge: badge && {
      text: string(badge.text, "status item badge text must be text"),
      color: string(badge.color, "status item badge color must be text"),
    },
    icon: iconRef(value.icon),
    tooltip: optionalText(value.tooltip),
    command: command && {
      name: string(command.name, "status item command name must be text"),
      arguments: command.arguments === undefined ? null : validateJsonValue(command.arguments),
    },
    color: optionalText(value.color),
    side,
    placement,
    priority,
  };
}
export async function registerStatusItem(id: unknown, options: unknown) {
  const name = string(id, "status item id must be text");
  if (name.length === 0) throw new TypeError("status item id must be nonempty");
  const registration = await request("registerStatusItem", name, statusItemValue(options));
  const owned = ownership(() => {}, () => request("unregisterStatusItem", registration));
  return Object.freeze({
    id: name,
    async update(next: unknown, scope?: unknown) {
      owned.assertActive();
      const window = scope == null ? null : windowAuthority(record(scope, "status item scope must be an object").window);
      if (next === null && window === null) throw new TypeError("a status item needs a value");
      await owned.track(request("updateStatusItem", registration, next === null ? null : statusItemValue(next), window));
    },
    [Symbol.asyncDispose]: () => owned.dispose(),
  });
}

export const TREE_DECORATION_FIELDS = ["color", "badge", "tooltip"];
const DECORATION_FIELDS = [...TREE_DECORATION_FIELDS, "propagate"];
/** The color, badge, and tooltip of `value`, an object with only `fields`. */
export function decorationFields(value: unknown, name: string, fields: readonly string[]) {
  const entry = record(value, `${name} must be an object`);
  for (const field of Object.keys(entry)) {
    if (!fields.includes(field)) throw new TypeError(`unknown decoration field: ${field}`);
  }
  let badge: Rec | null = null;
  if (entry.badge != null) {
    const given = record(entry.badge, "decoration badge must be { icon } or { text }");
    const keys = Object.keys(given);
    if (keys.length !== 1 || (keys[0] !== "icon" && keys[0] !== "text")) {
      throw new TypeError("decoration badge must be { icon } or { text }");
    }
    const name = string(given[keys[0]], `decoration badge ${keys[0]} must be text`);
    if (keys[0] === "icon") {
      if (name.length === 0) throw new TypeError("decoration badge icon must be nonempty");
    } else {
      const length = [...new Intl.Segmenter().segment(name)].length;
      if (length < 1 || length > 2) throw new TypeError("decoration badge text must be one or two characters");
    }
    badge = { [keys[0]]: name };
  }
  return { color: optionalText(entry.color), badge, tooltip: optionalText(entry.tooltip) };
}
function decorationValue(uri: string, value: unknown) {
  if (value === null) return null;
  const painted = decorationFields(value, `decoration of ${uri}`, DECORATION_FIELDS);
  const propagate = (value as Rec).propagate ?? false;
  if (typeof propagate !== "boolean") throw new TypeError("decoration propagate must be a boolean");
  return { ...painted, propagate };
}
function decorationChanges(decorations: unknown) {
  const entries = record(decorations, "decorations must be an object of URIs");
  return Object.fromEntries(Object.entries(entries).map(([uri, value]) => [uri, decorationValue(uri, value)]));
}
export async function createDecorationSource() {
  const source = await request("createDecorationSource");
  const owned = ownership(() => {}, () => request("removeDecorationSource", source));
  return Object.freeze({
    async set(decorations: unknown) {
      owned.assertActive();
      await owned.track(request("setDecorations", source, decorationChanges(decorations)));
    },
    async clear() {
      owned.assertActive();
      await owned.track(request("clearDecorations", source));
    },
    [Symbol.asyncDispose]: () => owned.dispose(),
  });
}

const MENU_LOCATIONS = ["tab", "content", "resource", "menubar.file", "menubar.edit", "menubar.view", "menubar.go"];
export async function addMenuItem(location: unknown, item: unknown) {
  if (typeof location !== "string" || !MENU_LOCATIONS.includes(location)) throw new TypeError(`unknown menu location: ${String(location)}`);
  const value = record(item, "menu item must be an object");
  const command = string(value.command, "menu item command must be text");
  if (command.length === 0) throw new TypeError("menu item command must be nonempty");
  const order = value.order ?? 0;
  if (!Number.isSafeInteger(order)) throw new TypeError("menu item order must be an integer");
  const view = optionalText(value.view);
  const context = optionalText(value.context);
  const when = textList(value.when, "menu item when terms must be text");
  if (location.startsWith("menubar.") && (view != null || context != null || when.length > 0)) {
    throw new TypeError("menu bar items take no view, context, or when");
  }
  if (context != null && view == null) throw new TypeError("a menu item context needs a view");
  const registration = await request("addMenuItem", location, {
    command,
    arguments: value.arguments === undefined ? null : validateJsonValue(value.arguments),
    group: optionalText(value.group),
    order,
    view,
    context,
    when,
  });
  const owned = ownership(() => {}, () => request("removeMenuItem", registration));
  return disposableHandle(owned);
}
