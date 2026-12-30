import { bufferFor } from "./buffers.js";
import { editorFor } from "./editor.js";
import { errorStack, hostError } from "./errors.js";
import { currentFrame, KnotAbortController, liveFrames, withFrame } from "./frames.js";
import { nativeBindings } from "./native.js";
import { disposableHandle, ownership } from "./ownership.js";
import { callable, registerCallable, request, requestForInvocation } from "./requests.js";
import {
  destinationAuthority, optionalWindowAuthority, presentationTarget, viewNodeTarget, windowTarget,
} from "./targets.js";
import {
  expectFunction, flag, type Fn, isObject, optionalText, type Opts, type Rec, record, string, textList,
  validateJsonValue,
} from "./values.js";

export function keybinding(key: string, command: unknown, options?: Opts) {
  if (command !== null && typeof command === "object" && !Array.isArray(command)) {
    const object = command as Rec;
    try {
      command = {
        name: object.name,
        arguments: object.arguments === undefined ? null : validateJsonValue(object.arguments),
      };
    } catch (error) {
      nativeBindings.keybinding("invalid", String(error), undefined, undefined);
      return;
    }
  }
  nativeBindings.keybinding("set", key, command, options);
}

export function removeKeybinding(key: string, options?: Opts) {
  nativeBindings.keybinding("remove", key, undefined, options);
}

export function textBinding(command: unknown, options?: Opts) {
  nativeBindings.keybinding("setText", "", command, options);
}

export function removeTextBinding(options?: Opts) {
  nativeBindings.keybinding("removeText", "", undefined, options);
}

const commandHandlers = new Map<number, Fn>();

const targetAuthorities = new WeakMap<object, Native>();
const invalidArgumentErrors = new WeakSet<object>();
const unavailableErrors = new WeakSet<object>();

function contextualAuthority(target: unknown) {
  if (target === undefined) return null;
  const frame = currentFrame();
  const authority = targetAuthorities.get(target as object);
  if (authority === undefined || !frame?.target ||
      authority !== targetAuthorities.get(frame.target)) hostError("InvalidTarget");
  return authority;
}

export async function activeBuffer(target?: unknown) {
  const handle = await request("activeBuffer", contextualAuthority(target));
  return handle === null ? null : bufferFor(handle);
}

export async function registerCommand(name: unknown, handler: unknown, options: unknown = {}) {
  if (typeof name !== "string" || typeof handler !== "function") {
    throw new TypeError("commands.register requires a name and handler");
  }
  expectFunction(handler, "commands.register requires a name and handler");
  if (options === null || typeof options !== "object") {
    throw new TypeError("command options must be an object");
  }
  const fields = options as Rec;
  const title = fields.title == null ? name : string(fields.title, "command title must be text");
  const description = optionalText(fields.description);
  if (fields.palette != null && typeof fields.palette !== "boolean") {
    throw new TypeError("command palette option must be a boolean");
  }
  const palette = fields.palette === false ? 0 : 1;
  const keywords = textList(fields.keywords, "command keywords must be text");
  if (keywords.some((keyword) => keyword.trim().length === 0)) {
    throw new TypeError("command keywords must not be blank");
  }
  const icon = optionalText(fields.icon);
  const when = textList(fields.when, "command when terms must be text");
  const opens = fields.opens == null ? false : flag(fields.opens, "command opens option must be a boolean");
  const registration = await registerCallable(
    (registration: number) => commandHandlers.set(registration, handler),
    () => request("registerCommand", name, title, description, palette, keywords, when, icon, opens ? 1 : 0));
  const owned = ownership(() => commandHandlers.delete(registration),
    () => request("unregisterCommand", registration));
  return disposableHandle(owned);
}

export async function setKeyContext(name: unknown, active: unknown, window?: unknown) {
  if (typeof name !== "string" || name === "") {
    throw new TypeError("key context must be a non-empty string");
  }
  if (typeof active !== "boolean") throw new TypeError("active must be a boolean");
  await request("workbenchSetKeyContext", name, active, optionalWindowAuthority(window));
}

export async function registerViewCommand(viewKind: unknown, name: unknown, handler: unknown) {
  if (typeof viewKind !== "string" || typeof name !== "string" || typeof handler !== "function") {
    throw new TypeError("commands.registerForView requires a view, command name, and handler");
  }
  expectFunction(handler, "commands.registerForView requires a view, command name, and handler");
  const registration = await registerCallable(
    (registration: number) => commandHandlers.set(registration, handler),
    () => request("registerViewCommand", viewKind, name));
  const owned = ownership(() => commandHandlers.delete(registration),
    () => request("unregisterCommand", registration));
  return disposableHandle(owned);
}

export async function selectedTreeItem(target: unknown) {
  return request("selectedTreeItem", contextualAuthority(target));
}

export async function listCommands(view: unknown) {
  const target = view === undefined ? undefined : { target: view };
  return Object.freeze((await request("listCommands", destinationAuthority(target))).map((command: unknown) => Object.freeze(command)));
}
export async function invokeCommand(name: unknown, commandArguments: unknown) {
  if (typeof name !== "string") {
    throw new TypeError("commands.invoke requires a command name");
  }
  const arguments_ = commandArguments === undefined ? null : commandArguments;
  const normalized = validateJsonValue(arguments_);
  const dispatch = await request("invokeCommand", name, normalized);
  if (dispatch.kind === "outcome") return Object.freeze(dispatch.outcome);

  const outcome = await invokeRegisteredCommand(
    dispatch.invocation,
    dispatch.registration,
    currentFrame()?.buffer ?? null,
    normalized,
    currentFrame()?.capture ?? null,
  );
  await requestForInvocation(
    dispatch.invocation,
    "completeInlineCommand",
    dispatch.invocation,
    outcome,
  );
  return Object.freeze(outcome);
}

export function invalidCommandArguments(message: string): never {
  const error = new Error(string(message, "invalidArguments requires a message"));
  error.name = "InvalidCommandArgumentsError";
  invalidArgumentErrors.add(error);
  throw error;
}

export function unavailableCommand(): never {
  const error = new Error("command unavailable");
  error.name = "UnavailableCommandError";
  unavailableErrors.add(error);
  throw error;
}

async function invokeRegisteredCommand(
  invocation: Native,
  registration: number,
  activeHandle: Native,
  commandArguments: unknown,
  capture: Native,
) {
  const handler = commandHandlers.get(registration)
    ?? await callable(commandHandlers, registration);
  if (!handler) {
    return {
      kind: "handlerFailure",
      message: "Knot command registration is disposed",
    };
  }
  const controller = new KnotAbortController();
  const target = capture === null ? null : Object.freeze({
    window: capture.window,
    windowTarget: windowTarget({ window: capture.window }),
    viewTarget: capture.viewTarget === null ? null : presentationTarget(capture.viewTarget),
    focusedView: capture.focusedView === null ? null : viewNodeTarget(capture.focusedView),
    viewChain: Object.freeze(capture.viewChain.map(viewNodeTarget)),
    activeEditor: capture.activeEditor === null ? null : viewNodeTarget(capture.activeEditor),
    view: capture.view,
    tool: capture.tool,
  });
  if (target) targetAuthorities.set(target, capture.authority);
  const frame = {
    root: currentFrame()?.root ?? null,
    invocation,
    controller,
    buffer: activeHandle,
    capture,
    target,
  };
  liveFrames.set(invocation, frame);
  try {
    try {
      await withFrame(frame, () => handler(Object.freeze({
        target,
        buffer: activeHandle === null ? null : bufferFor(activeHandle),
        editor: capture?.editor ? editorFor(capture.authority) : null,
        resource: capture?.resource == null ? null : Object.freeze({ uri: capture.resource.uri, kind: capture.resource.kind }),
        arguments: validateJsonValue(commandArguments),
        signal: controller.signal,
      })));
      return controller.signal.aborted
        ? { kind: "cancelled" }
        : { kind: "completed" };
    } catch (error) {
      if (controller.signal.aborted) {
        return { kind: "cancelled" };
      }
      if (isObject(error) && unavailableErrors.has(error)) return { kind: "unavailable" };
      const message = errorStack(error);
      if (isObject(error) && invalidArgumentErrors.has(error)) {
        return { kind: "invalidArgument", message };
      }
      return { kind: "handlerFailure", message };
    }
  } finally {
    liveFrames.delete(invocation);
  }
}

globalThis.__knotInvokeCommand = (
  invocation,
  registration,
  activeHandle,
  commandArguments,
  capture,
) => invokeRegisteredCommand(
  invocation,
  registration,
  activeHandle,
  commandArguments,
  capture,
);

// Whether the command is running in this isolate.
globalThis.__knotCancelCommand = (invocation: Native) => {
  const frame = liveFrames.get(invocation);
  frame?.controller?.abort(new Error("command cancelled"));
  return frame !== undefined;
};

function presetCommand(command: unknown) {
  if (command === null) return null;
  if (typeof command === "string") return { name: command, arguments: null };
  const value = record(command, "keymap preset command must be a name, a command object, or null");
  return {
    name: string(value.name, "keymap preset command name must be text"),
    arguments: value.arguments === undefined ? null : validateJsonValue(value.arguments),
  };
}
export async function registerKeymapPreset(definition: unknown) {
  const value = record(definition, "keymaps.registerPreset requires a preset object");
  const name = string(value.name, "keymap preset name must be text");
  const title = value.title === undefined ? name : string(value.title, "keymap preset title must be text");
  if (!Array.isArray(value.bindings)) throw new TypeError("keymap preset bindings must be an array");
  const bindings = value.bindings.map((binding: unknown) => {
    const entry = record(binding, "keymap preset binding must be an object");
    if (entry.command === undefined) throw new TypeError("keymap preset binding requires a command or null");
    const view = entry.view ?? null;
    if (view !== null) string(view, "keymap preset binding view must be text");
    const context = entry.context ?? null;
    if (context !== null) string(context, "keymap preset binding context must be text");
    return {
      key: string(entry.key, "keymap preset binding key must be text"),
      command: presetCommand(entry.command),
      view,
      context,
    };
  });
  const registration = await request("registerKeymapPreset", { name, title, bindings });
  const owned = ownership(() => {}, () => request("unregisterKeymapPreset", registration));
  return disposableHandle(owned);
}
export async function getKeymapPreset(name: unknown) {
  const preset = await request("getKeymapPreset", string(name, "keymap preset name must be text"));
  if (preset === null) return null;
  const bindings = preset.bindings.map((binding: Native) => Object.freeze({
    ...binding,
    command: binding.command === null ? null : Object.freeze(binding.command),
  }));
  return Object.freeze({ ...preset, bindings: Object.freeze(bindings) });
}
export async function listKeymapPresets() {
  return Object.freeze((await request("listKeymapPresets")).map((preset: Native) => Object.freeze(preset)));
}
