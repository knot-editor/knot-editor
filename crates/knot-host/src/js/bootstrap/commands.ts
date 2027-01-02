import { bufferFor } from "./buffers.js";
import { editorFor } from "./editor.js";
import { errorStack, hostError } from "./errors.js";
import { currentFrame, KnotAbortController, liveFrames, withFrame } from "./frames.js";
import { nativeBindings } from "./native.js";
import { disposableHandle, ownership } from "./ownership.js";
import { callable, registerCallable, request, requestForInvocation } from "./requests.js";
import {
  optionalWindowAuthority, presentationTarget, viewAuthority, viewNodeTarget, windowTarget,
} from "./targets.js";
import {
  expectFunction, type Fn, isObject, type Opts, type Rec, record, string, validateJsonValue,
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
  const handle = await request("activeBuffer", { target: contextualAuthority(target) });
  return handle === null ? null : bufferFor(handle);
}

async function ownCommand(handler: Fn, register: () => Promise<number>) {
  const registration = await registerCallable(
    (registration: number) => commandHandlers.set(registration, handler), register);
  return disposableHandle(ownership(() => commandHandlers.delete(registration),
    () => request("unregisterCommand", { registration })));
}

export async function registerCommand(name: Native, handler: unknown, options: unknown = {}) {
  expectFunction(handler, "commands.register requires a name and handler");
  const { title, description, palette, keywords, icon, when, opens }: Opts =
    record(options, "command options must be an object");
  return ownCommand(handler,
    () => request("registerCommand", { name, title, description, palette, keywords, icon, when, opens }));
}

export async function setKeyContext(name: Native, active: Native, window?: unknown) {
  await request("workbenchSetKeyContext", { name, active, window: optionalWindowAuthority(window) });
}

export async function registerViewCommand(viewKind: Native, name: Native, handler: unknown) {
  expectFunction(handler, "commands.registerForView requires a view, command name, and handler");
  return ownCommand(handler, () => request("registerViewCommand", { viewKind, name }));
}

export async function treeSelection(target: unknown) {
  const { lead, ids } = await request("treeSelection", { target: contextualAuthority(target) }) as Native;
  return Object.freeze({ lead, ids: Object.freeze(ids) });
}

export async function listCommands(view: unknown) {
  const commands = await request("listCommands", { view: view === undefined ? undefined : viewAuthority(view) });
  return Object.freeze(commands.map((command: unknown) => Object.freeze(command)));
}
export async function invokeCommand(name: Native, commandArguments: unknown) {
  const normalized = validateJsonValue(commandArguments === undefined ? null : commandArguments);
  const dispatch = await request("invokeCommand", { name, arguments: normalized });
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
    { invocation: dispatch.invocation, outcome },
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

function commandResource({ uri, kind }: Native) {
  return Object.freeze({ uri, kind });
}

async function invokeRegisteredCommand(
  invocation: Native,
  registration: number,
  activeHandle: Native,
  commandArguments: unknown,
  capture: Native,
): Promise<CommandOutcome> {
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
        resource: capture?.resource == null ? null : commandResource(capture.resource),
        resources: Object.freeze((capture?.resources ?? []).map(commandResource)),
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

export async function registerKeymapPreset(definition: unknown) {
  const { name, title, bindings }: Opts = record(definition, "keymaps.registerPreset requires a preset object");
  const registration = await request("registerKeymapPreset", { name, title: title ?? name, bindings });
  return disposableHandle(ownership(() => {}, () => request("unregisterKeymapPreset", { registration })));
}
export async function getKeymapPreset(name: Native) {
  const preset = await request("getKeymapPreset", { name });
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
