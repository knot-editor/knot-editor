declare module "knot" {
  /**
   * A contract Knot defines and asks itself: any package serves it, with no
   * `requires` entry, and none calls it through a client. The host validates
   * each result against Knot's schema, so a malformed answer fails only that
   * provider's part.
   */
  export type KnotContract<M extends import("knot/contract").ContractMethods> =
    Pick<import("knot/contract").Contract<M>, "name" | "methods" | "serve">;
  /** What a completion provider declares when it serves. */
  export interface CompletionServeOptions {
    /**
     * Characters that open a completion at once when typed, asking only the
     * providers that declared them; each is one character. Other typing opens
     * the list after `completion.delay`, asking every provider.
     */
    readonly triggerCharacters?: readonly string[];
  }
  /**
   * The completion contract, owned by `knot`. Unlike generic contracts, its
   * `serve` accepts options.
   * @throws TypeError from `serve` for an option that is not declared above.
   */
  export const completionContract: Omit<KnotContract<{
    readonly provideCompletions: import("knot/contract").FnSchema<CompletionRequest, CompletionResult>;
  }>, "serve"> & {
    serve(
      implementation: CompletionProvider,
      options?: CompletionServeOptions,
    ): Promise<Disposable>;
  };
  /**
   * The paste contract of one language, owned by `knot`.
   * @throws TypeError for an empty language ID.
   */
  export function pasteContract(languageId: string): KnotContract<{
    readonly providePaste: import("knot/contract").FnSchema<PasteRequest, string | null>;
  }>;
}

/**
 * Schema-built contracts between packages. A package's contract module
 * imports only this module and its own relative modules. Each schema value is
 * plain, frozen data: the host compiles it and validates every value that
 * crosses a contract against it, so the contract module is the single source
 * of a contract's types and its runtime checks.
 */
declare module "knot/contract" {
  import type { Disposable, JsonValue, WindowTarget } from "knot";

  const inferred: unique symbol;
  /** A schema for values of type `T`. Build it with `s`. */
  export interface Schema<T> {
    readonly kind:
      | "string" | "int" | "number" | "boolean" | "null" | "json"
      | "literal" | "enum" | "array" | "tuple" | "record" | "object" | "union" | "callback";
    /** Never present at runtime: carries `T` for inference. */
    readonly [inferred]?: T;
  }
  /** An object field that may be absent; only `s.object` takes one. */
  export interface OptionalSchema<T> {
    readonly kind: "optional";
    readonly schema: Schema<T>;
  }
  /** No value: a method without an argument or result. */
  export interface VoidSchema {
    readonly kind: "void";
  }
  /** One contract method: async, at most one argument, one result. */
  export interface FnSchema<A, R> {
    readonly kind: "fn";
    readonly argument: Schema<A> | VoidSchema;
    readonly result: Schema<R> | VoidSchema;
  }

  /** The type of the values `S` accepts. */
  export type Infer<S> = S extends Schema<infer T> ? T : S extends VoidSchema ? void : never;

  type ObjectFields = Readonly<Record<string, Schema<any> | OptionalSchema<any>>>;
  type Flatten<T> = { readonly [K in keyof T]: T[K] } & {};
  type InferObject<F extends ObjectFields> = Flatten<
    { readonly [K in keyof F as F[K] extends OptionalSchema<any> ? never : K]: Infer<F[K]> } &
    { readonly [K in keyof F as F[K] extends OptionalSchema<any> ? K : never]?:
      F[K] extends OptionalSchema<infer T> ? T : never }
  >;
  type Scalar = string | number | boolean | null;

  /**
   * The schema builder. Values are JSON-shaped: `int` accepts safe integers
   * only, objects reject fields they do not declare, `json` accepts any JSON
   * value, and `nullable(x)` is `union([x, null()])`.
   * @throws TypeError for an argument that is not a schema of the expected
   * kind, a literal that is not a JSON scalar, or an empty or repeated enum.
   */
  export const s: Readonly<{
    string(): Schema<string>;
    int(): Schema<number>;
    number(): Schema<number>;
    boolean(): Schema<boolean>;
    null(): Schema<null>;
    json(): Schema<JsonValue>;
    /** Only an `s.fn` argument or result. */
    void(): VoidSchema;
    literal<const T extends Scalar>(value: T): Schema<T>;
    enum<const T extends readonly [string, ...string[]]>(values: T): Schema<T[number]>;
    array<T>(items: Schema<T>): Schema<readonly T[]>;
    tuple<const T extends readonly Schema<any>[]>(items: T): Schema<{ readonly [K in keyof T]: Infer<T[K]> }>;
    record<T>(values: Schema<T>): Schema<Readonly<Record<string, T>>>;
    object<const F extends ObjectFields>(fields: F): Schema<InferObject<F>>;
    optional<T>(schema: Schema<T>): OptionalSchema<T>;
    union<const T extends readonly [Schema<any>, ...Schema<any>[]]>(options: T): Schema<Infer<T[number]>>;
    nullable<T>(schema: Schema<T>): Schema<T | null>;
    fn<A = void, R = void>(argument: Schema<A> | VoidSchema, result: Schema<R> | VoidSchema): FnSchema<A, R>;
    /**
     * A function of the sending package, which the receiving package calls
     * through the host: the sender passes a function and the receiver gets
     * one that resolves with its result, after the argument and result are
     * checked like a method's. The host passes the function a
     * `ContractCallContext` after the argument, as it does a method; the
     * receiver passes only the argument. It runs in the sender's isolate, ends with the
     * sender's lifecycle (calls then reject ContractNotFound), and only the
     * package it was sent to may call it. A callback is kept until its
     * lifecycle ends, so send few.
     */
    callback<A = void, R = void>(
      argument: Schema<A> | VoidSchema,
      result: Schema<R> | VoidSchema,
    ): Schema<ContractCallback<A, R>>;
    /**
     * A handle the sender returns or passes and the receiver disposes. The
     * sender supplies a `Disposable` (or one with `Symbol.dispose`), which
     * runs once when the receiver disposes its handle.
     */
    disposable(): Schema<Disposable>;
  }>;

  export type ContractMethods = Readonly<Record<string, FnSchema<any, any>>>;
  /**
   * A contract: its name, unique within the package whose contract module
   * defines it, and its methods. The host identifies it by that package and
   * name, and validates every call against the schemas of both sides.
   */
  export interface Contract<M extends ContractMethods> {
    readonly name: string;
    readonly methods: M;
    /**
     * Serves the contract from this package. Any package may serve any
     * contract; a client binds to the latest live registration, and disposing
     * it uncovers the previous one.
     * @throws TypeError when `implementation` lacks one of the methods.
     */
    serve(implementation: ContractImplementation<M>): Promise<Disposable>;
    /**
     * Binds to the latest registration serving the contract. The client stays
     * bound to it: once that registration is disposed or its package stops,
     * calls reject with ContractNotFound, and a new client binds to whatever
     * serves the contract then.
     * @throws HostError ContractNotFound when no package serves the contract.
     */
    client(): Promise<ContractClient<M>>;
  }

  /**
   * What a consumer calls: each method runs in the serving package and
   * resolves with its result.
   * @throws HostError ContractViolation when the argument or result does not
   * match the consumer's or the provider's schema, naming the method and the
   * path of the offending value; ProviderFailure when the method throws;
   * ContractNotFound when the registration is gone; UnsupportedOperation when
   * the package calls a registration it serves itself.
   */
  export type ContractClient<M extends ContractMethods> = {
    readonly [K in keyof M]: M[K] extends FnSchema<infer A, infer R>
      ? [A] extends [void] ? () => Promise<R> : (argument: A) => Promise<R>
      : never;
  };
  /** The command a call runs in: its window, or null outside a window. */
  export interface ContractCallContext {
    readonly window: WindowTarget | null;
    /** Aborts when the caller stops waiting for the answer. */
    readonly signal: import("knot").CancellationSignal;
  }
  /**
   * A function in a contract value. The context is optional because the
   * receiver leaves it out; the sender's function always gets one, and may
   * declare its parameter as a `ContractCallContext`.
   */
  export type ContractCallback<A, R> = {
    // A method's parameters are bivariant, which lets the sender require the context.
    call(argument: A, context?: ContractCallContext): R | Promise<R>;
  }["call"];
  /** What a provider serves: each method receives the validated argument. */
  export type ContractImplementation<M extends ContractMethods> = {
    readonly [K in keyof M]: M[K] extends FnSchema<infer A, infer R>
      ? (argument: A, context: ContractCallContext) => R | Promise<R>
      : never;
  };

  /**
   * Defines a contract from `s.fn` method schemas.
   * @throws TypeError for an empty name, no methods, a method that is not
   * an `s.fn` schema, or a name the package already defined.
   */
  export function defineContract<const M extends ContractMethods>(name: string, methods: M): Contract<M>;
}
