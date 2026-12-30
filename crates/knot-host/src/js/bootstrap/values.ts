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
export function flag(value: unknown, message: string) {
  if (typeof value !== "boolean") throw new TypeError(message);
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

export function byteRange(value: unknown) {
  expectRecord(value, "range must be an object");
  const startByteOffset = safeInteger(value.startByteOffset);
  const endByteOffset = safeInteger(value.endByteOffset);
  if (startByteOffset > endByteOffset) throw new RangeError("range endpoints must be ordered");
  return { startByteOffset, endByteOffset };
}
export function revision(options?: Opts) {
  return safeInteger(record(options, "revision options are required").ifRevision);
}
export function arrayItems<T>(items: unknown, convert: (item: unknown) => T): T[] {
  if (!Array.isArray(items)) throw new TypeError("items must be an array");
  return Array.from(items, convert);
}
export function historyEntries(value: unknown) {
  if (value == null) return [];
  return arrayItems(value, (entry: unknown) => string(entry, "history entries must be text"));
}
export function optionalText(value: unknown) {
  return value == null ? null : string(value, "expected text or null");
}
export function iconRef(value: unknown) {
  if (value == null || typeof value === "string") return value ?? null;
  expectRecord(value, "icon must be a name, { file } or { folder }");
  if (value.file != null) return { file: string(value.file, "icon file must be text") };
  return { folder: string(value.folder, "icon folder must be text") };
}
export function token<const T extends string>(value: unknown, allowed: readonly T[]): T | null {
  if (value == null) return null;
  if (!allowed.includes(value as T)) throw new TypeError("invalid semantic token");
  return value as T;
}
/** The `fontWeight` and `fontStyle` that `value` gives. */
export function fontFace(value: Rec, what: string) {
  const face: Rec = {};
  if (value.fontWeight != null) {
    const weight = value.fontWeight;
    if (!Number.isInteger(weight) || (weight as number) < 100 || (weight as number) > 900) {
      throw new TypeError(`${what} fontWeight must be an integer from 100 to 900`);
    }
    face.fontWeight = weight;
  }
  if (value.fontStyle != null) {
    if (value.fontStyle !== "normal" && value.fontStyle !== "italic") {
      throw new TypeError(`${what} fontStyle must be "normal" or "italic"`);
    }
    face.fontStyle = value.fontStyle;
  }
  return face;
}
/** The `color`, font, `underline`, and `strikethrough` that `value` gives. */
export function textStyle(value: Rec, what: string) {
  const style: Rec = fontFace(value, what);
  if (value.color != null) style.color = string(value.color, `${what} color must be a color key`);
  if (value.underline != null) style.underline = flag(value.underline, `${what} underline must be a boolean`);
  if (value.strikethrough != null) {
    style.strikethrough = flag(value.strikethrough, `${what} strikethrough must be a boolean`);
  }
  return style;
}
/** Text given as a string or as styled `{ text }` pieces. */
export function styledText(value: unknown, what: string) {
  if (typeof value === "string") return value;
  if (!Array.isArray(value)) throw new TypeError(`${what} must be text or an array of { text } pieces`);
  return value.map((piece: unknown) => {
    expectRecord(piece, `${what} piece must be an object`);
    return { text: string(piece.text, `${what} piece text must be text`), ...textStyle(piece, what) };
  });
}

export function iterableItems<T>(value: unknown, convert: (item: unknown) => T): T[] {
  if (value == null || typeof value === "string" ||
      typeof (value as Partial<Iterable<unknown>>)[Symbol.iterator] !== "function") {
    throw new TypeError("provider result must be an iterable of items");
  }
  return Array.from(value as Iterable<unknown>, convert);
}

export function textRange(value: unknown) {
  if (!Array.isArray(value) || value.length !== 2 || !value.every((unit) => Number.isSafeInteger(unit) && unit >= 0)) {
    throw new TypeError("input completion matches must be pairs of text offsets");
  }
  return [value[0], value[1]];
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

export function lineRange(value: unknown, side: string, floor: number): { start: number; end: number } {
  const range = record(value, `composite scroll link ${side} must be a line range`);
  const { start, end } = range;
  if (!Number.isInteger(start) || !Number.isInteger(end) || (start as number) < floor || (end as number) < (start as number)) {
    throw new TypeError(`composite scroll link ${side} must be a line range after the one before it`);
  }
  return { start: start as number, end: end as number };
}

export function textList(value: unknown, message: string) {
  return value === undefined ? [] : arrayItems(value, (item: unknown) => string(item, message));
}
