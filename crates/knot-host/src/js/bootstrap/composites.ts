import { bufferHandles } from "./buffers.js";
import { closePresentation } from "./documents.js";
import { ownership } from "./ownership.js";
import { request } from "./requests.js";
import { destinationAuthority, presentationTarget } from "./targets.js";
import {
  flag, iconRef, isObject, lineRange, type Opts, type Rec, record, string, styledText, textStyle, validateJsonValue,
} from "./values.js";
import { embeddedViews } from "./views.js";
import { webViewHandles } from "./web.js";

export function compositeToolbar(value: unknown): string {
  if (!Array.isArray(value)) throw new TypeError("composite toolbar must be an array");
  return JSON.stringify(value.map((item) => {
    const button = record(item, "composite toolbar button must be an object");
    if (button.spacer === true) {
      return { label: "", command: "", arguments: null, toggled: false, disabled: false, spacer: true };
    }
    if (button.badge !== undefined) {
      const badge = record(button.badge, "composite toolbar badge must be an object");
      const text = string(badge.text, "composite toolbar badge text must be text");
      const color = string(badge.color, "composite toolbar badge color must be a color key");
      return { label: text, command: "", arguments: null, toggled: false, disabled: false, badge: { text, color } };
    }
    const icon = iconRef(button.icon);
    if (icon === null) throw new TypeError("composite toolbar button needs an icon");
    if (button.disabled !== undefined && typeof button.disabled !== "boolean") {
      throw new TypeError("composite toolbar button disabled must be a boolean");
    }
    let toggled = button.toggled ?? false;
    if (typeof toggled !== "boolean") {
      const followed = record(toggled, "composite toolbar button toggled must be a boolean or a view");
      toggled = { view: string(followed.view, "composite toolbar button toggled view must be text") };
    }
    return {
      label: string(button.label, "composite toolbar button label must be text"),
      icon,
      command: string(button.command, "composite toolbar button command must be text"),
      arguments: button.arguments === undefined ? null : validateJsonValue(button.arguments),
      toggled,
      disabled: button.disabled ?? false,
    };
  }));
}

/** The scroll link JSON of a composite, or null for none. */
function compositeScrollLink(value: unknown): string | null {
  if (value === null) return null;
  const link = record(value, "composite scroll link must be an object");
  const first = string(link.first, "composite scroll link first must be a member key");
  const second = string(link.second, "composite scroll link second must be a member key");
  if (first === second) throw new TypeError("a composite scroll link joins two editors");
  if (!Array.isArray(link.map)) throw new TypeError("composite scroll link map must be an array");
  const floor = { first: 0, second: 0 };
  const map = link.map.map((item) => {
    const region = record(item, "composite scroll link region must be an object");
    const one = lineRange(region.first, "first", floor.first);
    const two = lineRange(region.second, "second", floor.second);
    floor.first = one.end;
    floor.second = two.end;
    return { first: one, second: two };
  });
  return JSON.stringify({ first, second, map });
}
function compositeTab(given: Rec, titleRequired: boolean) {
  const { title, icon, resource, toolbar, tooltip } = given;
  if (title === undefined ? titleRequired : typeof title !== "string") {
    throw new TypeError("composite title must be a string");
  }
  if (icon != null && typeof icon !== "string" && !isObject(icon)) {
    throw new TypeError("composite icon must be an icon reference");
  }
  if (resource != null && typeof resource !== "string") throw new TypeError("composite resource must be a string");
  if (tooltip != null && typeof tooltip !== "string") throw new TypeError("composite tooltip must be a string");
  return {
    title: title as string | undefined,
    icon: icon ?? null,
    resource: (resource ?? null) as string | null,
    tooltip: (tooltip ?? null) as string | null,
    toolbar: toolbar === undefined ? undefined : compositeToolbar(toolbar),
    scrollLink: given.scrollLink === undefined ? undefined : compositeScrollLink(given.scrollLink),
  };
}
/** A layout with the identities of its buffers and views in place of their handles. */
export function nativeLayout(node: Native): Native {
  switch (node?.type) {
    case "editor": {
      if (node.buffer === undefined) return node;
      const buffer = bufferHandles.get(node.buffer);
      if (buffer === undefined) throw new TypeError("composite buffer must be a buffer of buffers.create");
      return { ...node, buffer };
    }
    case "tree": {
      const embedded = embeddedViews.get(node.view);
      if (embedded?.content !== "tree") throw new TypeError("composite tree must be a tree view registered with embedded");
      embedded.owned.assertActive();
      return { ...node, view: embedded.id };
    }
    case "web": {
      const view = webViewHandles.get(node.view);
      if (view === undefined) throw new TypeError("composite web view must be a view of web.create");
      return { ...node, view };
    }
    default:
      return Array.isArray(node?.children) ? { ...node, children: node.children.map(nativeLayout) } : node;
  }
}
/** The layout JSON of a composite's row or column, or of one member of it. */
export function compositeLayoutJson(node: unknown, surface: "tab" | "modal" = "tab"): string {
  const seen: CompositeSeen = { keys: new Set(), editors: new Set(), connectors: [], popover: surface !== "tab" };
  const wire = compositeLayout(node, true, false, seen);
  if (surface === "tab" && !/"type":"(editor|text|tree|web)"/.test(JSON.stringify(wire))) throw new TypeError("composite layout needs a view");
  for (const [first, second] of seen.connectors) {
    if (first === second || !seen.editors.has(first) || !seen.editors.has(second)) {
      throw new TypeError("a composite connector joins two editors of the layout by key");
    }
  }
  return JSON.stringify(wire);
}
type CompositeSeen = { keys: Set<string>; editors: Set<string>; connectors: [string, string][]; popover: boolean };
/** A controls label's text; a piece may carry the command a click runs. */
function compositeLabelText(value: unknown) {
  const text = styledText(value, "composite label text");
  if (typeof text === "string") return text;
  const given = value as Rec[];
  return text.map((piece, index) => {
    const { command, arguments: args, options } = given[index]!;
    if (command == null) return piece;
    return {
      ...piece,
      ...(options == null ? {} : { options: compositeDropdownOptions(options) }),
      command: string(command, "composite label piece command must be text"),
      arguments: args === undefined ? null : validateJsonValue(args),
    };
  });
}
/** The items of a controls member: labels and icons, and checkboxes, buttons, and dropdowns that run a command. */
function compositeControls(value: unknown): Rec[] {
  if (!Array.isArray(value)) throw new TypeError("composite controls items must be an array");
  return value.map((item) => {
    const given = record(item, "composite control must be an object");
    const { type } = given;
    if (type === "label") {
      const known = ["type", "text", "size", "color", "fontWeight", "fontStyle", "underline", "selectable"];
      for (const name of Object.keys(given)) {
        if (!known.includes(name)) throw new TypeError(`composite label has no ${name}`);
      }
      const label: Rec = { type, text: compositeLabelText(given.text) };
      if (given.selectable != null) {
        if (typeof given.selectable !== "boolean") throw new TypeError("composite label selectable must be a boolean");
        const linked = Array.isArray(label.text) && label.text.some((piece: Rec) => piece.command !== undefined);
        if (given.selectable && linked) throw new TypeError("a selectable composite label has no links");
        label.selectable = given.selectable;
      }
      if (given.size != null) {
        const size = given.size;
        if (typeof size !== "number" || !(size >= 0.5 && size <= 4)) {
          throw new TypeError("composite label size must be a number from 0.5 to 4");
        }
        label.size = size;
      }
      return { ...label, ...textStyle(given, "composite label") };
    }
    if (type === "icon") {
      for (const name of Object.keys(given)) {
        if (!["type", "icon", "size"].includes(name)) throw new TypeError(`composite icon has no ${name}`);
      }
      const size = given.size;
      if (typeof size !== "number" || !(size >= 8 && size <= 512)) {
        throw new TypeError("composite icon size must be a number of pixels from 8 to 512");
      }
      if (given.icon == null) throw new TypeError("composite icon needs an icon");
      return { type, icon: iconRef(given.icon), size };
    }
    if (type === "dropdown") return compositeDropdown(given);
    if (type !== "checkbox" && type !== "button") {
      throw new TypeError("composite control type must be label, icon, checkbox, button or dropdown");
    }
    const flags = type === "checkbox" ? ["checked", "focused"] : ["primary", "disabled", "focused"];
    for (const flag of flags) {
      if (given[flag] !== undefined && typeof given[flag] !== "boolean") {
        throw new TypeError(`composite control ${flag} must be a boolean`);
      }
    }
    if (type === "checkbox" && given.tooltip !== undefined && typeof given.tooltip !== "string") {
      throw new TypeError("composite control tooltip must be text");
    }
    const known = ["type", "label", "command", "arguments", ...flags, ...(type === "checkbox" ? ["tooltip"] : ["icon"])];
    for (const name of Object.keys(given)) {
      if (!known.includes(name)) throw new TypeError(`composite ${type} has no ${name}`);
    }
    return {
      type,
      label: string(given.label, "composite control label must be text"),
      command: string(given.command, "composite control command must be text"),
      arguments: given.arguments === undefined ? null : validateJsonValue(given.arguments),
      ...Object.fromEntries(Object.entries(given).filter(([name]) => name === "tooltip" || flags.includes(name))),
      ...(given.icon == null ? {} : { icon: iconRef(given.icon) }),
    };
  });
}
/** The options of a dropdown, or of a label piece that lists them. */
function compositeDropdownOptions(value: unknown) {
  if (!Array.isArray(value)) throw new TypeError("composite dropdown options must be an array");
  return value.map((option) => {
    const one = record(option, "composite dropdown option must be an object");
    for (const name of Object.keys(one)) {
      if (!["id", "label", "description", "detail", "selected"].includes(name)) {
        throw new TypeError(`composite dropdown option has no ${name}`);
      }
    }
    if (one.selected !== undefined && typeof one.selected !== "boolean") {
      throw new TypeError("composite dropdown option selected must be a boolean");
    }
    return {
      id: string(one.id, "composite dropdown option id must be text"),
      label: string(one.label, "composite dropdown option label must be text"),
      ...(one.description == null ? {} : { description: string(one.description, "composite dropdown option description must be text") }),
      ...(one.detail == null ? {} : { detail: string(one.detail, "composite dropdown option detail must be text") }),
      ...(one.selected === true ? { selected: true } : {}),
    };
  });
}
function compositeDropdown(given: Rec): Rec {
  const known = ["type", "label", "icon", "command", "arguments", "options", "focused"];
  for (const name of Object.keys(given)) {
    if (!known.includes(name)) throw new TypeError(`composite dropdown has no ${name}`);
  }
  if (given.focused !== undefined && typeof given.focused !== "boolean") {
    throw new TypeError("composite control focused must be a boolean");
  }
  if (given.arguments != null && !isObject(given.arguments)) {
    throw new TypeError("composite dropdown arguments must be an object");
  }
  const options = compositeDropdownOptions(given.options);
  return {
    type: "dropdown",
    label: string(given.label, "composite dropdown label must be text"),
    icon: iconRef(given.icon),
    command: string(given.command, "composite dropdown command must be text"),
    arguments: given.arguments == null ? null : validateJsonValue(given.arguments),
    options,
    ...(given.focused === undefined ? {} : { focused: given.focused }),
  };
}
function compositeConnector(given: Rec, seen: CompositeSeen): Rec {
  const first = string(given.first, "composite connector first must be a member key");
  const second = string(given.second, "composite connector second must be a member key");
  if (!Array.isArray(given.links)) throw new TypeError("composite connector links must be an array");
  const links = given.links.map((item) => {
    const link = record(item, "composite connector link must be an object");
    return {
      first: lineRange(link.first, "first", 0),
      second: lineRange(link.second, "second", 0),
      color: string(link.color, "composite connector color must be a color key"),
      actions: connectorActions(link.actions),
    };
  });
  seen.connectors.push([first, second]);
  return { first, second, links };
}
/** A connector link's buttons: an icon, a command, and a tooltip each, at most one at each edge. */
function connectorActions(value: unknown): Rec[] {
  if (value === undefined) return [];
  if (!Array.isArray(value)) throw new TypeError("composite connector actions must be an array");
  const edges = new Set<string>();
  return value.map((item) => {
    const action = record(item, "composite connector action must be an object");
    if (action.edge !== "first" && action.edge !== "second") {
      throw new TypeError("composite connector action edge must be first or second");
    }
    if (edges.has(action.edge)) throw new TypeError("a connector link has at most one action at each edge");
    edges.add(action.edge);
    const icon = iconRef(action.icon);
    if (icon === null) throw new TypeError("composite connector action needs an icon");
    return {
      edge: action.edge,
      icon,
      label: string(action.label, "composite connector action label must be text"),
      command: string(action.command, "composite connector action command must be text"),
      arguments: action.arguments === undefined ? null : validateJsonValue(action.arguments),
    };
  });
}
function compositeLayout(node: unknown, root: boolean, inTabs: boolean, seen: CompositeSeen): Rec {
  const given = record(node, "composite layout must be an object");
  const { type, size, focused, title, key } = given;
  if (type !== "row" && type !== "column" && type !== "tabs" && type !== "editor" && type !== "tree" && type !== "web" && type !== "connector" && type !== "controls" && type !== "spacer") {
    throw new TypeError("composite layout type must be row, column, tabs, editor, text, tree, web, connector, controls, or spacer");
  }
  if (type === "web" && seen.popover) throw new TypeError("a web view is not in a popover or zone");
  if (root && type !== "row" && type !== "column") throw new TypeError("composite layout must be a row or column");
  if (type === "connector" && (key !== undefined || focused !== undefined || inTabs)) {
    throw new TypeError("a composite connector has no key or focus and is not in tabs");
  }
  if (type === "controls" && (key !== undefined || size !== undefined || focused !== undefined || inTabs)) {
    throw new TypeError("composite controls have no key, size, or focus and are not in tabs or popovers");
  }
  if (type === "spacer" && (key !== undefined || focused !== undefined || size === "fit" || inTabs)) {
    throw new TypeError("a composite spacer has no key or focus, is not fit, and is not in tabs or popovers");
  }
  if (focused !== undefined && typeof focused !== "boolean") throw new TypeError("composite focused must be a boolean");
  if (key !== undefined) {
    if (typeof key !== "string" || key === "" || seen.keys.has(key)) {
      throw new TypeError("a composite key is a non-empty string that names one member");
    }
    seen.keys.add(key);
  }
  if (inTabs ? typeof title !== "string" : title !== undefined) {
    throw new TypeError("a member of tabs needs a title, and no other member has one");
  }
  if (given.close !== undefined && !inTabs) throw new TypeError("only a member of tabs has a close command");
  if (type !== "tabs" && (given.selected !== undefined || given.change !== undefined)) {
    throw new TypeError("only tabs have a selected member and a change command");
  }
  if (size !== undefined && size !== "fit") {
    const given = record(size, "composite size must be an object");
    const names = Object.keys(given);
    const value = given[names[0] ?? ""];
    if (names.length !== 1 || (names[0] !== "weight" && names[0] !== "pixels")
      || typeof value !== "number" || !Number.isFinite(value) || value <= 0) {
      throw new TypeError("composite size must be fit or a positive weight or pixels");
    }
  }
  if (given.maxWidth !== undefined) {
    const width = given.maxWidth;
    if ((type !== "row" && type !== "column") || typeof width !== "number" || !Number.isFinite(width) || width <= 0) {
      throw new TypeError("only a row or column has a maxWidth, a positive number");
    }
  }
  if (given.navigation !== undefined && (type !== "column" || given.navigation !== "continuous")) {
    throw new TypeError("only a column has a navigation, which is continuous");
  }
  if (given.dividers !== undefined && ((type !== "row" && type !== "column") || typeof given.dividers !== "boolean")) {
    throw new TypeError("only a row or column has dividers, a boolean");
  }
  const limit = type === "tree" ? "maxRows" : "maxLines";
  for (const name of ["maxLines", "maxRows"]) {
    if (given[name] === undefined) continue;
    if (!seen.popover || name !== limit || (type !== "editor" && type !== "tree")) {
      throw new TypeError(`${name} limits ${name === "maxRows" ? "a tree" : "an editor"} of a popover`);
    }
    const value = given[name];
    if (typeof value !== "number" || !Number.isSafeInteger(value) || value <= 0) {
      throw new TypeError(`${name} must be a positive integer`);
    }
  }
  const wire: Rec = {
    type,
    ...(given[limit] === undefined ? {} : { [limit]: given[limit] }),
    ...(key === undefined ? {} : { key }),
    ...(size === undefined ? {} : { size }),
    ...(focused === undefined ? {} : { focused }),
    ...(title === undefined ? {} : { title }),
    ...(given.close === undefined ? {} : { close: layoutCommand(given.close) }),
    ...(given.maxWidth === undefined ? {} : { maxWidth: given.maxWidth }),
    ...(given.navigation === undefined ? {} : { navigation: given.navigation }),
    ...(given.dividers === undefined ? {} : { dividers: given.dividers }),
  };
  if (type === "editor" && key !== undefined) seen.editors.add(key as string);
  if (given.resize !== undefined) {
    if (typeof given.resize !== "string" || given.resize === "") {
      throw new TypeError("composite resize is a non-empty name");
    }
    if (!isObject(size) || (size as Rec).pixels === undefined) {
      throw new TypeError("only a member sized in pixels can be resized");
    }
    wire.resize = given.resize;
  }
  if (given.placeholder !== undefined) {
    if (type !== "editor") throw new TypeError("only a composite editor has a placeholder");
    wire.placeholder = string(given.placeholder, "composite placeholder must be text");
  }
  if (given.frame !== undefined) {
    if (type !== "editor") throw new TypeError("only a composite editor has a frame");
    if (typeof given.frame !== "boolean") throw new TypeError("composite frame must be a boolean");
    wire.frame = given.frame;
  }
  if (given.follow !== undefined) {
    if (type !== "editor") throw new TypeError("only a composite editor follows");
    if (typeof given.follow !== "boolean") throw new TypeError("composite follow must be a boolean");
    wire.follow = given.follow;
  }
  if (type === "connector") {
    Object.assign(wire, compositeConnector(given, seen));
  } else if (type === "controls") {
    wire.items = compositeControls(given.items);
    if (given.align !== undefined && given.align !== "start" && given.align !== "center") {
      throw new TypeError("composite controls align must be start or center");
    }
    if (given.align !== undefined) wire.align = given.align;
    if (given.wrap !== undefined) wire.wrap = flag(given.wrap, "composite controls wrap must be a boolean");
  } else if (type === "spacer") {
    // Nothing more: a spacer has only a size.
  } else if (type === "editor" && given.document !== undefined) {
    if (given.buffer !== undefined) throw new TypeError("a composite editor shows a buffer or a document");
    if (typeof given.document !== "string") throw new TypeError("composite document must be a document ID");
    wire.document = given.document;
  } else if (type === "editor") {
    const buffer = isObject(given.buffer) ? bufferHandles.get(given.buffer) : undefined;
    if (buffer === undefined) throw new TypeError("composite buffer must be a buffer of buffers.create");
    wire.buffer = buffer;
  } else if (type === "web") {
    const view = isObject(given.view) ? webViewHandles.get(given.view) : undefined;
    if (view === undefined) throw new TypeError("composite web view must be a view of web.create");
    wire.view = view;
  } else if (type === "tree") {
    const embedded = isObject(given.view) ? embeddedViews.get(given.view) : undefined;
    if (embedded === undefined || embedded.content !== "tree") {
      throw new TypeError("composite tree must be a tree view registered with embedded");
    }
    embedded.owned.assertActive();
    wire.view = embedded.id;
  } else {
    if (!Array.isArray(given.children)) throw new TypeError("composite children must be an array");
    const children = given.children.map((child) => compositeLayout(child, false, type === "tabs", seen));
    if (children.filter((child) => child.focused === true).length > 1) {
      throw new TypeError("a composite group has one focused member");
    }
    if (type !== "column" && children.some((child) => child.size === "fit")) {
      throw new TypeError("only a member of a column fits its content");
    }
    wire.children = children;
    if (given.selected !== undefined) {
      if (!children.some((child) => child.key !== undefined && child.key === given.selected)) {
        throw new TypeError("selected tabs name the key of a member");
      }
      wire.selected = given.selected;
    }
    if (given.change !== undefined) {
      if (children.some((child) => child.key === undefined)) {
        throw new TypeError("tabs with a change command have members with keys");
      }
      const change = layoutCommand(given.change);
      if (change.arguments !== undefined && (!isObject(change.arguments) || Array.isArray(change.arguments))) {
        throw new TypeError("the arguments of a change command must be an object");
      }
      wire.change = change;
    }
  }
  return wire;
}
/** The command a part of a layout runs. */
function layoutCommand(value: unknown): Rec {
  const given = record(value, "a layout command must be an object");
  return {
    command: string(given.command, "a layout command must name a command"),
    ...(given.arguments === undefined ? {} : { arguments: validateJsonValue(given.arguments) }),
  };
}
/** Register a composite view kind and return the registration that opens instances of it. */
export async function registerComposite(contribution: unknown) {
  const given = record(contribution, "composite contribution must be an object");
  const id = string(given.id, "composite id must be a string");
  await request("registerComposite", id);
  const registration = ownership(() => {}, () => request("unregisterComposite", id));
  return Object.freeze({
    id,
    async open(options: unknown) {
      registration.assertActive();
      const given = record(options, "composite options must be an object");
      const tab = compositeTab(given, true);
      const layout = compositeLayoutJson(given.layout);
      if (given.preview !== undefined && typeof given.preview !== "boolean") throw new TypeError("preview must be a boolean");
      if (given.focus !== undefined && typeof given.focus !== "boolean") throw new TypeError("focus must be a boolean");
      if (given.beside !== undefined && typeof given.beside !== "boolean") throw new TypeError("beside must be a boolean");
      const value = await registration.track(request("openComposite", destinationAuthority(given), id,
        tab.title, tab.icon === null ? null : JSON.stringify(tab.icon), tab.resource, tab.toolbar ?? "[]",
        tab.scrollLink ?? null, tab.tooltip, layout, given.preview ?? null, given.focus ?? null, given.beside ?? null));
      const target = presentationTarget(value.target);
      let current = { title: tab.title as string, icon: tab.icon, resource: tab.resource, tooltip: tab.tooltip, toolbar: tab.toolbar ?? "[]",
        scrollLink: tab.scrollLink ?? null };
      const owned = ownership(() => {}, async () => {
        try { await closePresentation(target); } catch (error) {
          if ((error as { code?: unknown }).code !== "InvalidTarget") throw error;
        }
      });
      return Object.freeze({
        target,
        async update(changes: unknown) {
          const given = record(changes, "composite update must be an object");
          const next = compositeTab(given, false);
          const layout = given.layout === undefined ? null : compositeLayoutJson(given.layout);
          owned.assertActive();
          const merged = {
            title: next.title ?? current.title,
            icon: given.icon === undefined ? current.icon : next.icon,
            resource: given.resource === undefined ? current.resource : next.resource,
            tooltip: given.tooltip === undefined ? current.tooltip : next.tooltip,
            toolbar: next.toolbar ?? current.toolbar,
            scrollLink: next.scrollLink === undefined ? current.scrollLink : next.scrollLink,
          };
          await owned.track(request("updateComposite", destinationAuthority({ target }),
            merged.title, merged.icon === null ? null : JSON.stringify(merged.icon), merged.resource,
            merged.toolbar, merged.scrollLink, merged.tooltip, layout));
          current = merged;
        },
        async currentTarget() {
          owned.assertActive();
          const now = await owned.track(request("compositeTarget", destinationAuthority({ target })));
          return now === null ? null : presentationTarget(now);
        },
        async keep() {
          owned.assertActive();
          await owned.track(request("keepComposite", destinationAuthority({ target })));
        },
        async activate(activateOptions?: Opts) {
          const focus = activateOptions === undefined ? undefined : record(activateOptions, "activate options must be an object").focus;
          if (focus !== undefined && typeof focus !== "boolean") throw new TypeError("focus must be a boolean");
          owned.assertActive();
          await owned.track(request("activateComposite", destinationAuthority({ target }), focus ?? null));
        },
        async close(closeOptions?: Opts) {
          try {
            return await closePresentation(target, closeOptions);
          } catch (error) {
            if ((error as { code?: unknown }).code !== "InvalidTarget") throw error;
            return Object.freeze({ kind: "closed" });
          }
        },
        [Symbol.asyncDispose]: () => owned.dispose(),
      });
    },
    [Symbol.asyncDispose]: () => registration.dispose(),
  });
}
