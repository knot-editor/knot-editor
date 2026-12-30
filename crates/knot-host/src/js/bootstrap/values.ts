export type Rec = Record<string, unknown>;
/** Options an extension passes; their fields are validated where read. */
export type Opts = Record<string, Native>;

export function isObject(value: unknown): value is object {
  return typeof value === "object" && value !== null;
}

export function record(value: unknown, message: string): Rec {
  expectRecord(value, message);
  return value;
}
export type Fn = (...args: Native[]) => unknown;
export function expectFunction(value: unknown, message: string): asserts value is Fn {
  if (typeof value !== "function") throw new TypeError(message);
}
export function expectRecord(value: unknown, message: string): asserts value is Rec {
  if (value === null || typeof value !== "object" || Array.isArray(value)) throw new TypeError(message);
}
export function string(value: unknown, message: string) {
  if (typeof value !== "string") throw new TypeError(message);
  return value;
}
export function isNonNegativeInteger(value: unknown): value is number {
  return Number.isSafeInteger(value) && (value as number) >= 0;
}
export function safeInteger(value: unknown) {
  if (typeof value !== "number") throw new TypeError("expected a number");
  if (!isNonNegativeInteger(value)) throw new RangeError("expected a nonnegative safe integer");
  return value;
}

export function arrayItems<T>(items: unknown, convert: (item: unknown) => T): T[] {
  if (!Array.isArray(items)) throw new TypeError("items must be an array");
  return Array.from(items, convert);
}

type Json = null | string | number | boolean | readonly Json[] | { readonly [key: string]: Json };

export function validateJsonValue(value: unknown, seen = new Set<object>()): Json {
  if (value === null || typeof value === "string" || typeof value === "boolean") return value;
  if (typeof value === "number") {
    if (Number.isFinite(value)) return value;
    throw new TypeError("JSON values require finite numbers");
  }
  if (typeof value !== "object") throw new TypeError("values must be JSON-compatible");
  if (seen.has(value)) throw new TypeError("JSON values cannot contain cycles");
  const prototype = Object.getPrototypeOf(value);
  if ((Array.isArray(value) ? prototype !== Array.prototype : prototype !== null && prototype !== Object.prototype) ||
      typeof (value as { toJSON?: unknown }).toJSON === "function" || Object.getOwnPropertySymbols(value).length !== 0) {
    throw new TypeError("values require plain JSON data");
  }
  seen.add(value);
  let copy: Json[] | Record<string, Json>;
  if (Array.isArray(value)) {
    if (Object.keys(value).some((key) => {
      const index = Number(key);
      return !Number.isInteger(index) || index < 0 || index >= value.length || String(index) !== key;
    })) throw new TypeError("JSON arrays must contain only indexed data");
    const items: Json[] = [];
    copy = items;
    Object.defineProperty(items, "toJSON", { value: undefined });
    for (let index = 0; index < value.length; index++) {
      if (!Object.hasOwn(value, index)) throw new TypeError("JSON arrays must be dense");
      items.push(validateJsonValue(value[index], seen));
    }
  } else {
    const fields: Record<string, Json> = Object.create(null);
    copy = fields;
    for (const key of Object.keys(value)) fields[key] = validateJsonValue((value as Rec)[key], seen);
  }
  seen.delete(value);
  return Object.freeze(copy);
}
