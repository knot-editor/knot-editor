import type * as DeclaredContract from "knot/contract";
import { defineContract as defineSchemaContract, s } from "knot/contract";
import { errorMessage, errorStack } from "./errors.js";
import { currentFrame, KnotAbortController } from "./frames.js";
import { disposableHandle, ownership } from "./ownership.js";
import { callable, registerCallable, request } from "./requests.js";
import { windowTarget } from "./targets.js";
import { type Fn, type Rec, validateJsonValue } from "./values.js";

const providerImplementations = new Map<number, Record<string, unknown>>();

// The signal of each provider call still running, by the root it runs as.
const providerCalls = new Map<unknown, KnotAbortController>();

globalThis.__knotCallProvider = async (registration: number, method: string, argument: string, window: Native) => {
  const root = currentFrame()?.root;
  const controller = new KnotAbortController();
  if (root !== undefined) providerCalls.set(root, controller);
  try {
    const implementation = providerImplementations.get(registration)
      ?? await callable(providerImplementations, registration);
    if (!implementation) return { error: "the provider is disposed" };
    const schema = servedMethods.get(registration)?.[method] as Record<string, Rec> | undefined;
    const context = Object.freeze({
      window: window === null ? null : windowTarget({ window }),
      signal: controller.signal,
    });
    if (!isMethod(implementation, method)) throw new TypeError(`provider has no method ${method}`);
    const handler = implementation[method] as Fn;
    const parsed = JSON.parse(argument);
    const result = await handler.call(implementation, schema === undefined ? parsed : fromWire(schema.argument!, parsed), context);
    const wire = schema === undefined ? result : await toWire(schema.result!, result);
    return { result: JSON.stringify(validateJsonValue(wire === undefined ? null : wire)) };
  } catch (error) {
    return { error: errorMessage(error), stack: errorStack(error) };
  } finally {
    if (root !== undefined) providerCalls.delete(root);
  }
};

// Native code dropped the provider call running as `root`.
globalThis.__knotCancelProvider = (root: number) => {
  providerCalls.get(root)?.abort(new Error("provider call cancelled"));
};

// The "knot/contract" module of one owner, the package whose modules import
// it: the shared builder, whose contracts carry the owner and bind through
// the host.
export function contractModule(owner: string): Pick<typeof DeclaredContract, "s" | "defineContract"> {
  const names = new Set<string>();
  function defineContract<const M extends DeclaredContract.ContractMethods>(
    name: string,
    methods: M,
  ): DeclaredContract.Contract<M> {
    const contract = defineSchemaContract(name, methods);
    if (names.has(contract.name)) throw new TypeError(`contract ${contract.name} is defined twice in ${owner}`);
    names.add(contract.name);
    const descriptor = JSON.stringify(contract.methods);
    return Object.freeze({
      name: contract.name,
      methods: contract.methods,
      serve: (implementation: unknown, options?: unknown) =>
        serveContract(owner, contract.name, descriptor, contract.methods, implementation, options),
      client: () => contractClient(owner, contract.name, descriptor, contract.methods),
    }) as unknown as DeclaredContract.Contract<M>;
  }
  return Object.freeze({ s, defineContract });
}

// The contracts Knot itself interprets, owned by `knot`. Any package serves
// them; native code asks every registration (completion) or the latest one
// (paste) and validates each result against the descriptor served here, which
// a provider cannot alter.
const knotContracts = contractModule("knot");
const { s: schema } = knotContracts;

const completionKinds = [
  "text", "word", "keyword", "snippet", "function", "method", "constructor", "variable", "constant",
  "field", "property", "class", "interface", "struct", "enum", "module", "type", "unit", "value",
  "file", "folder", "color", "event", "operator", "reference",
] as const;

export const completionContract = knotContracts.defineContract("completion", {
  provideCompletions: schema.fn(
    schema.object({
      document: schema.string(),
      revision: schema.int(),
      cursorByteOffset: schema.int(),
      prefix: schema.string(),
      languageId: schema.nullable(schema.string()),
      trigger: schema.object({
        kind: schema.enum(["invoked", "typed", "character"]),
        character: schema.optional(schema.string()),
      }),
    }),
    schema.object({
      items: schema.array(schema.object({
        label: schema.string(),
        insertText: schema.string(),
        kind: schema.optional(schema.enum(completionKinds)),
        detail: schema.optional(schema.string()),
        filterText: schema.optional(schema.string()),
      })),
      incomplete: schema.optional(schema.boolean()),
    }),
  ),
});

const pasteContracts = new Map<string, unknown>();
export function pasteContract(languageId: unknown) {
  if (typeof languageId !== "string" || languageId === "") {
    throw new TypeError("pasteContract requires a language ID");
  }
  let contract = pasteContracts.get(languageId);
  if (contract === undefined) {
    contract = knotContracts.defineContract(`paste.${languageId}`, {
      providePaste: schema.fn(
        schema.object({
          document: schema.string(),
          revision: schema.int(),
          text: schema.string(),
          range: schema.tuple([schema.int(), schema.int()]),
          selectedText: schema.string(),
        }),
        schema.nullable(schema.string()),
      ),
    });
    pasteContracts.set(languageId, contract);
  }
  return contract;
}

// A method the implementation defines, own or from its class, not one every
// object inherits such as `toString`.
function isMethod(implementation: Rec, method: string) {
  const handler = implementation[method];
  return typeof handler === "function" &&
    !(method in Object.prototype && handler === (Object.prototype as Rec)[method]);
}

// The trigger characters a completion provider declares in `serve`'s options,
// joined for the host; no other contract takes options.
function serveTriggerCharacters(owner: string, name: string, options: unknown): string {
  if (options === undefined) return "";
  if (owner !== "knot" || name !== "completion") {
    throw new TypeError(`serve takes no options for ${name}`);
  }
  if (options === null || typeof options !== "object" || Array.isArray(options)) {
    throw new TypeError("serve options must be an object");
  }
  const { triggerCharacters, ...rest } = options as Rec;
  if (Object.keys(rest).length > 0) {
    throw new TypeError(`unknown serve option ${Object.keys(rest)[0]}`);
  }
  if (triggerCharacters === undefined) return "";
  if (!Array.isArray(triggerCharacters) ||
      !triggerCharacters.every((character) => typeof character === "string" && [...character].length === 1)) {
    throw new TypeError("triggerCharacters must be an array of single characters");
  }
  return triggerCharacters.join("");
}

// A served contract dispatches like a provider: the host validates each call
// and runs the method through `__knotCallProvider`.
async function serveContract(
  owner: string, name: string, descriptor: string, methods: DeclaredContract.ContractMethods, implementation: unknown,
  options: unknown,
) {
  if (implementation === null || typeof implementation !== "object") {
    throw new TypeError(`serve requires an object with the methods of ${name}`);
  }
  for (const method of Object.keys(methods)) {
    if (!isMethod(implementation as Rec, method)) {
      throw new TypeError(`serve requires a ${method} method for ${name}`);
    }
  }
  const triggerCharacters = serveTriggerCharacters(owner, name, options);
  const registration = await registerCallable(
    (registration: number) => {
      providerImplementations.set(registration, implementation as Rec);
      servedMethods.set(registration, methods as unknown as Rec);
    },
    () => request("serveContract", owner, name, descriptor, triggerCharacters));
  const owned = ownership(() => {
    providerImplementations.delete(registration);
    servedMethods.delete(registration);
  }, () => request("unregisterProvider", registration));
  return disposableHandle(owned);
}

// Callbacks: a function in a contract value crosses as `{ $callback: id }`.
// The sender registers it as a provider of the contract `knot callback`,
// whose method `call` is the function, so it dies with the sender's
// lifecycle; the receiver gets a function that calls it back through the host.

/** The method schemas of each served contract and callback, by registration. */
const servedMethods = new Map<number, Rec>();

/** The registration of each function sent as a callback, by its descriptor. */
const sentCallbacks = new WeakMap<object, Map<string, Promise<number>>>();

const carriers = new WeakMap<object, boolean>();

/** Whether a value of this schema may hold a callback. */
function carriesCallback(schema: Rec): boolean {
  let carries = carriers.get(schema);
  if (carries === undefined) {
    switch (schema.kind) {
      case "callback": carries = true; break;
      case "array": carries = carriesCallback(schema.items as Rec); break;
      case "record": carries = carriesCallback(schema.values as Rec); break;
      case "tuple": carries = (schema.items as Rec[]).some(carriesCallback); break;
      case "union": carries = (schema.options as Rec[]).some(carriesCallback); break;
      case "object":
        carries = Object.values(schema.fields as Record<string, Rec>)
          .some((field) => carriesCallback(field.kind === "optional" ? field.schema as Rec : field));
        break;
      default: carries = false;
    }
    carriers.set(schema, carries);
  }
  return carries;
}

const plain = (value: unknown): value is Rec =>
  value !== null && typeof value === "object" && !Array.isArray(value);

/** Whether the JSON `value` has the shape of a schema that carries callbacks, to choose a union's option. */
function fits(schema: Rec, value: unknown): boolean {
  switch (schema.kind) {
    case "callback": return plain(value) && "$callback" in value;
    case "array": case "tuple": return Array.isArray(value);
    case "record": case "object": return plain(value) && !("$callback" in value);
    default: return false;
  }
}

/** The value with its functions replaced by registered handles. */
async function toWire(schema: Rec, value: unknown): Promise<unknown> {
  if (!carriesCallback(schema)) return value;
  switch (schema.kind) {
    case "callback": return { $callback: await registerCallback(schema, value) };
    case "array":
      return Array.isArray(value) ? Promise.all(value.map((item) => toWire(schema.items as Rec, item))) : value;
    case "tuple":
      return Array.isArray(value)
        ? Promise.all(value.map((item, index) => toWire((schema.items as Rec[])[index] ?? {}, item)))
        : value;
    case "record":
      return plain(value) ? await mapFields(value, () => schema.values as Rec) : value;
    case "object": {
      const fields = schema.fields as Record<string, Rec>;
      return plain(value)
        ? await mapFields(value, (key) => {
          const field = fields[key];
          return field === undefined ? undefined : field.kind === "optional" ? field.schema as Rec : field;
        })
        : value;
    }
    case "union":
      for (const option of schema.options as Rec[]) {
        if (!carriesCallback(option)) continue;
        try {
          return await toWire(option, value);
        } catch {
          // The value is not this option's: try the next.
        }
      }
      return value;
    default: return value;
  }
}

async function mapFields(value: Rec, schemaOf: (key: string) => Rec | undefined): Promise<Rec> {
  const copy: Rec = Object.create(null);
  for (const [key, item] of Object.entries(value)) {
    const schema = schemaOf(key);
    copy[key] = schema === undefined || item === undefined ? item : await toWire(schema, item);
  }
  return copy;
}

/** The JSON value with its handles replaced by functions that call them back. */
function fromWire(schema: Rec, value: unknown): unknown {
  if (!carriesCallback(schema)) return value;
  switch (schema.kind) {
    case "callback":
      return plain(value) && typeof value.$callback === "number" ? callbackFunction(schema, value.$callback) : value;
    case "array":
      return Array.isArray(value) ? value.map((item) => fromWire(schema.items as Rec, item)) : value;
    case "tuple":
      return Array.isArray(value)
        ? value.map((item, index) => fromWire((schema.items as Rec[])[index] ?? {}, item))
        : value;
    case "record":
      return plain(value) ? Object.fromEntries(Object.entries(value).map(([key, item]) =>
        [key, fromWire(schema.values as Rec, item)])) : value;
    case "object": {
      const fields = schema.fields as Record<string, Rec>;
      return plain(value) ? Object.fromEntries(Object.entries(value).map(([key, item]) => {
        const field = fields[key];
        return [key, field === undefined ? item : fromWire(field.kind === "optional" ? field.schema as Rec : field, item)];
      })) : value;
    }
    case "union": {
      const option = (schema.options as Rec[]).find((option) => carriesCallback(option) && fits(option, value));
      return option === undefined ? value : fromWire(option, value);
    }
    default: return value;
  }
}

/** The function the receiver of a callback handle holds. */
function callbackFunction(schema: Rec, handle: number) {
  const call = async (...arguments_: unknown[]) => {
    if (arguments_.length > 1) throw new TypeError("callbacks take at most one argument");
    const wire = await toWire(schema.argument as Rec, arguments_[0] ?? null);
    const argument = JSON.stringify(validateJsonValue(wire === undefined ? null : wire));
    const window = currentFrame()?.capture?.window ?? null;
    const result = JSON.parse(await request("callCallback", handle, argument, window));
    return (schema.result as Rec).kind === "void" ? undefined : fromWire(schema.result as Rec, result);
  };
  if (schema.disposable !== true) return call;
  let disposed: Promise<unknown> | undefined;
  return Object.freeze({ [Symbol.asyncDispose]: async () => { await (disposed ??= call()); } });
}

/** Registers `value` as a callback of `schema` and answers its handle. */
function registerCallback(schema: Rec, value: unknown): Promise<number> {
  const key = JSON.stringify(schema);
  let function_: (argument: unknown, context: unknown) => unknown;
  let owner: object;
  let registered: Promise<number> | undefined;
  if (schema.disposable === true) {
    const dispose = plain(value)
      ? (value as Record<symbol, unknown>)[Symbol.asyncDispose] ?? (value as Record<symbol, unknown>)[Symbol.dispose]
      : undefined;
    if (typeof dispose !== "function") return Promise.reject(new TypeError("a disposable requires a disposable value"));
    owner = value as object;
    function_ = async () => {
      await dispose.call(value);
      const handle = await sentCallbacks.get(owner)?.get(key);
      if (handle !== undefined) await request("unregisterProvider", handle);
      sentCallbacks.get(owner)?.delete(key);
      if (handle !== undefined) { providerImplementations.delete(handle); servedMethods.delete(handle); }
    };
  } else if (typeof value === "function") {
    owner = value;
    function_ = value as typeof function_;
  } else {
    return Promise.reject(new TypeError("a callback requires a function"));
  }
  let sent = sentCallbacks.get(owner);
  if (sent === undefined) sentCallbacks.set(owner, sent = new Map());
  registered = sent.get(key);
  if (registered === undefined) {
    const methods = { call: { kind: "fn", argument: schema.argument, result: schema.result } };
    registered = registerCallable(
      (registration: number) => {
        providerImplementations.set(registration, { call: (argument: unknown, context: unknown) => function_(argument, context) });
        servedMethods.set(registration, methods);
      },
      () => request("serveContract", "knot", "callback", JSON.stringify(methods), ""));
    sent.set(key, registered);
  }
  return registered;
}

// A client calls the registration the host bound it to; each call carries the
// window of the command it runs in.
async function contractClient(owner: string, name: string, descriptor: string, methods: DeclaredContract.ContractMethods) {
  const client = await request("contractClient", owner, name, descriptor);
  const handle: Record<string, (...arguments_: unknown[]) => Promise<unknown>> = Object.create(null);
  for (const [method, schema] of Object.entries(methods)) {
    const returnsVoid = schema.result.kind === "void";
    handle[method] = async (...arguments_: unknown[]) => {
      if (arguments_.length > 1) throw new TypeError("contract methods take at most one argument");
      const wire = await toWire(schema.argument as unknown as Rec, arguments_[0] ?? null);
      const argument = JSON.stringify(validateJsonValue(wire === undefined ? null : wire));
      const window = currentFrame()?.capture?.window ?? null;
      const result = JSON.parse(await request("callContract", client, method, argument, window));
      return returnsVoid ? undefined : fromWire(schema.result as unknown as Rec, result);
    };
  }
  return Object.freeze(handle);
}
