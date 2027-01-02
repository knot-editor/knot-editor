// Notices, messages, status and toolbar items, menus, and resource decorations.
import type * as Knot from "knot";
import { emit } from "./commands.js";
import { checkedFileUri } from "./files.js";
import { resolveSetting, settingScope } from "./settings.js";
import { disposers, hostError, state, type FakeMenuItem, type FakeStatusItem, type KnotApi } from "./state.js";

/** The messages of the notices in the history, oldest first. */
export function messages(): string[] {
  return state.notices.map((notice) => notice.message);
}

/** The transient messages shown, oldest first, with the window each targeted. */
export function shownMessages(): readonly { text: string; target: Knot.WindowTarget | null }[] {
  return state.messages;
}

/** The notice history, oldest first. */
export function notices(): readonly Knot.Notice[] {
  return state.notices;
}

/** The messages of the notices raised with `system`, oldest first. */
export function systemNotices(): readonly string[] {
  return state.systemNotices;
}

// Like the application, a request does not wait for observers to handle the
// event it raises; the test's next step does.
const deliveries: Promise<unknown>[] = [];

function noticesChanged() {
  deliveries.push(emit({ type: "notificationsChanged", notifications: [...state.notices] }));
  return Promise.resolve();
}

export async function drainDeliveries() {
  while (deliveries.length > 0) await deliveries.shift();
}

/**
 * The items a window's status bar shows, in display order: each ID's latest
 * registration with the window's own value in place of the shared one, minus
 * the IDs in `statusBar.hiddenItems`.
 */
export function statusItems(target: Knot.WindowTarget): (Knot.StatusItemOptions & { id: string })[] {
  return barItems(target, "statusBar");
}

/** The decorations the packages under test hold on `uri`, oldest source first. */
export function decorationsOf(uri: string): Knot.ResourceDecoration[] {
  const key = checkedFileUri(uri);
  return state.decorationSources.flatMap((source) => source.get(key) ?? []);
}

/** The items added to a menu location, in registration order. */
export function menuItems(location: Knot.MenuLocation): Knot.MenuItemOptions[] {
  return state.menuItems.filter((entry) => entry.location === location).map((entry) => entry.item);
}

/** The items a window's toolbar shows, chosen like `statusItems`. */
export function toolbarItems(target: Knot.WindowTarget): (Knot.StatusItemOptions & { id: string })[] {
  return barItems(target, "toolbar");
}

function barItems(
  target: Knot.WindowTarget,
  placement: "statusBar" | "toolbar",
): (Knot.StatusItemOptions & { id: string })[] {
  const hidden = (resolveSetting("statusBar.hiddenItems", settingScope(undefined)) ?? []) as string[];
  const latest = new Map<string, FakeStatusItem>();
  for (const item of state.statusItems) latest.set(item.id, item);
  return [...latest.values()]
    .filter((item) => !hidden.includes(item.id))
    .sort((a, b) => state.statusItems.indexOf(a) - state.statusItems.indexOf(b))
    .map((item) => ({ id: item.id, ...(item.windows.get(target) ?? item.value) }))
    .filter((item) => (item.placement ?? "statusBar") === placement)
    .filter((item) => item.text !== "" || item.icon !== undefined)
    .sort((a, b) => (b.priority ?? 0) - (a.priority ?? 0));
}

export const decorationsApi: KnotApi["decorations"] = {
  createSource: async () => {
    const entries = new Map<string, Knot.ResourceDecoration>();
    state.decorationSources.push(entries);
    let live = true;
    const assertLive = () => {
      if (!live) throw hostError("OwnershipDisposed");
    };
    return {
      set: async (decorations) => {
        assertLive();
        if (decorations === null || typeof decorations !== "object" || Array.isArray(decorations)) {
          throw new TypeError("decorations must be an object of URIs");
        }
        const checked = Object.entries(decorations).map(([uri, decoration]) => {
          const key = checkedFileUri(uri);
          if (decoration === null) return [key, null] as const;
          const badge = decoration.badge;
          if (badge !== undefined) {
            if ("icon" in badge ? badge.icon.length === 0 : [...new Intl.Segmenter().segment(badge.text)].length > 2 || badge.text.length === 0) {
              throw new TypeError("invalid decoration badge");
            }
          }
          return [key, { ...decoration }] as const;
        });
        for (const [key, decoration] of checked) {
          if (decoration === null) entries.delete(key);
          else entries.set(key, decoration);
        }
      },
      clear: async () => {
        assertLive();
        entries.clear();
      },
      ...disposers(async () => {
        live = false;
        state.decorationSources = state.decorationSources.filter((source) => source !== entries);
      }),
    };
  },
};

export const menusApi: KnotApi["menus"] = {
  add: async (location, item) => {
    if (!["tab", "content", "resource", "menubar.file", "menubar.edit", "menubar.view", "menubar.go"].includes(location)) {
      throw new TypeError(`unknown menu location: ${String(location)}`);
    }
    if (location.startsWith("menubar.") && (item.view !== undefined || item.context !== undefined || item.when !== undefined)) {
      throw new TypeError("menu bar items take no view, context, or when");
    }
    if (item.context !== undefined && item.view === undefined) {
      throw new TypeError("a menu item context needs a view");
    }
    if (item.multiple === true && location !== "resource") {
      throw new TypeError("only resource menu items take multiple");
    }
    const entry: FakeMenuItem = { location, item: { ...item } };
    state.menuItems.push(entry);
    return {
      ...disposers(async () => {
        state.menuItems = state.menuItems.filter((candidate) => candidate !== entry);
      }),
    };
  },
};

/** What this file fakes of `workbench`. */
export const chromeWorkbench = {
  showNotice: async (options) => {
    const severity = options.severity ?? "info";
    const notice: Knot.Notice = {
      id: state.nextNotice++,
      message: options.message,
      title: options.title ?? null,
      severity,
      autoDismiss: options.autoDismiss ?? severity === "info",
      actions: (options.actions ?? []).map((action) => ({
        title: action.title,
        command: action.command.name,
        arguments: action.command.arguments ?? null,
      })),
      target: options.target ?? null,
      source: "test",
      time: Date.now(),
      read: false,
    };
    state.notices.push(notice);
    if (options.system === true) state.systemNotices.push(notice.message);
    await noticesChanged();
    return notice.id;
  },
  showMessage: async (text, options) => {
    state.messages.push({ text, target: options?.target ?? null });
  },
  markNotificationsRead: async (ids) => {
    state.notices = state.notices.map((notice) => (ids.includes(notice.id) ? { ...notice, read: true } : notice));
    await noticesChanged();
  },
  dismissNotification: async (id) => {
    state.notices = state.notices.filter((notice) => notice.id !== id);
    await noticesChanged();
  },
  clearNotifications: async () => {
    state.notices = [];
    await noticesChanged();
  },
  registerStatusItem: async (id, options) => {
    const entry: FakeStatusItem = { id, value: { ...options }, windows: new Map() };
    state.statusItems.push(entry);
    let live = true;
    return {
      id,
      update: async (next: Knot.StatusItemOptions | null, scope?: { readonly window: Knot.WindowTarget }) => {
        if (!live || !state.statusItems.includes(entry)) throw hostError("StatusItemRegistrationNotFound");
        if (scope === undefined) {
          entry.value = { ...next! };
        } else if (next === null) {
          entry.windows.delete(scope.window);
        } else {
          entry.windows.set(scope.window, { ...next });
        }
      },
      ...disposers(async () => {
        live = false;
        state.statusItems = state.statusItems.filter((candidate) => candidate !== entry);
      }),
    };
  },
} satisfies Partial<KnotApi["workbench"]>;
