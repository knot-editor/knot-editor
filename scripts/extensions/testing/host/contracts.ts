// Contracts, served and called in one module world.
import type * as Knot from "knot";
import { disposers, hostError, neverAborts, state, type FakeProvider, type KnotApi } from "./state.js";

// The fake cannot tell packages apart, so a contract is keyed by its name, or
// by `knot:<name>` for the contracts Knot defines. It validates no schema.
// Calls run in the same module world, with arguments and results passed
// through JSON as across isolates, and the focused window (or the first) as
// the caller's window. A client stays bound to the registration it found, and
// the fake never rejects a package calling a contract it serves itself.
/** What a method or a callback receives after its argument. */
const callContext = () =>
  Object.freeze({ window: state.focused ?? state.windows[0]?.target ?? null, signal: neverAborts() });

/** A value as it crosses a contract: JSON data copied, a callback a function
 * that answers asynchronously with a copy, and a disposable a handle that
 * disposes the sender's once. */
function carry(value: any): any {
  if (typeof value === "function") {
    return async (...args: unknown[]) => {
      if (args.length > 1) throw new TypeError("callbacks take at most one argument");
      return carry(await value(carry(args[0] ?? null), callContext()));
    };
  }
  if (Array.isArray(value)) return value.map(carry);
  if (value === null || typeof value !== "object") return value;
  const dispose = value[Symbol.asyncDispose] ?? value[Symbol.dispose];
  if (typeof dispose === "function") {
    let disposed: Promise<void> | undefined;
    return Object.freeze({ [Symbol.asyncDispose]: () => (disposed ??= Promise.resolve(dispose.call(value))) });
  }
  return Object.fromEntries(
    Object.entries(value).filter(([, item]) => item !== undefined).map(([key, item]) => [key, carry(item)]),
  );
}

function clientHandle(provider: FakeProvider): any {
  const handle: Record<string, (argument?: Knot.JsonValue) => Promise<Knot.JsonValue | undefined>> = {};
  for (const method of provider.methods) {
    handle[method] = async (...args: (Knot.JsonValue | undefined)[]) => {
      if (args.length > 1) throw new TypeError("contract methods take at most one argument");
      if (!state.served.includes(provider)) throw hostError("ContractNotFound");
      const argument = carry(args[0] ?? null);
      try {
        const result = await (provider.implementation as any)[method](argument, callContext());
        return result === undefined ? undefined : carry(result);
      } catch (error) {
        throw hostError("ProviderFailure", error instanceof Error ? error.message : String(error));
      }
    };
  }
  return Object.freeze(handle);
}

/** The serve and client of the contract `key` whose methods are `methods`. */
export function bindContract(key: string, methods: string[]) {
  return {
    serve: async (implementation: object) => {
      if (implementation === null || typeof implementation !== "object") {
        throw new TypeError(`serve requires an object with the methods of ${key}`);
      }
      for (const method of methods) {
        if (typeof (implementation as any)[method] !== "function") {
          throw new TypeError(`serve requires a ${method} method for ${key}`);
        }
      }
      const provider = { key, implementation, methods };
      state.served.push(provider);
      return {
        ...disposers(async () => {
          state.served = state.served.filter((candidate) => candidate !== provider);
        }),
      };
    },
    client: async () => {
      const provider = [...state.served].reverse().find((candidate) => candidate.key === key);
      if (provider === undefined) throw hostError("ContractNotFound", `no package serves ${key}`);
      return clientHandle(provider);
    },
  };
}

/** A client of the contract `key`, as the consuming package's `client()` binds
 * it: Knot's own contracts are `knot:completion` and `knot:paste.<languageId>`. */
export function contractClient(key: string): Promise<any> {
  return bindContract(key, []).client();
}

// The fake serves Knot's contracts under `knot:completion` and
// `knot:paste.<languageId>`, which a test calls through `contractClient`; it
// validates nothing and never asks them itself.
function knotContract(name: string, methods: string[]): any {
  return Object.freeze({ name, methods: Object.freeze({}), serve: bindContract(`knot:${name}`, methods).serve });
}

export const completionContractApi: KnotApi["completionContract"] = knotContract("completion", ["provideCompletions"]);

export const pasteContractApi: KnotApi["pasteContract"] = (languageId) => {
  if (typeof languageId !== "string" || languageId === "") throw new TypeError("pasteContract requires a language ID");
  return knotContract(`paste.${languageId}`, ["providePaste"]);
};
