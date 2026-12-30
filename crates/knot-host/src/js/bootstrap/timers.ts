import { nativeBindings } from "./native.js";

// Node-compatible timer globals. The host owns IDs and waits; each expiry
// runs as its own root, and lifecycle teardown cancels every timer.
const TIMEOUT_MAX = 2 ** 31 - 1;
type TimerCallback = (this: unknown, ...args: unknown[]) => unknown;
type TimerEntry = {
  id: number;
  owner: object;
  callback: TimerCallback;
  args: unknown[];
  delay?: number;
  repeat?: boolean;
  immediate?: boolean;
  cleared: boolean;
};
const armedTimers = new Map<number, TimerEntry>();
const timerEntries = new WeakMap<object, TimerEntry>();

function timerDelay(after: unknown) {
  const delay = Number(after) * 1;
  return delay >= 1 && delay <= TIMEOUT_MAX ? delay : 1;
}

function timerCallback(callback: unknown): TimerCallback {
  if (typeof callback === "function") return callback as TimerCallback;
  const error: Error & { code?: string } = new TypeError(
    `The "callback" argument must be of type function. Received ${typeof callback}`,
  );
  error.code = "ERR_INVALID_ARG_TYPE";
  throw error;
}

function cancelTimer(entry: TimerEntry) {
  if (entry.cleared) return;
  entry.cleared = true;
  armedTimers.delete(entry.id);
  nativeBindings.timer("cancel", entry.id);
}

class Timeout {
  #refed = true;
  constructor(callback: TimerCallback, delay: number, args: unknown[], repeat: boolean) {
    const entry: TimerEntry = { id: nativeBindings.timer("start", delay), owner: this, callback, args, delay, repeat, cleared: false };
    timerEntries.set(this, entry);
    armedTimers.set(entry.id, entry);
  }
  refresh() {
    const entry = timerEntries.get(this)!;
    if (!entry.cleared) {
      nativeBindings.timer("restart", entry.id, entry.delay!);
      armedTimers.set(entry.id, entry);
    }
    return this;
  }
  close() { clearTimeout(this); return this; }
  ref() { this.#refed = true; return this; }
  unref() { this.#refed = false; return this; }
  hasRef() { return this.#refed; }
  [Symbol.toPrimitive]() { return timerEntries.get(this)!.id; }
}

export class Immediate {
  #refed = true;
  constructor(callback: TimerCallback, args: unknown[]) {
    const entry: TimerEntry = { id: nativeBindings.timer("start"), owner: this, callback, args, immediate: true, cleared: false };
    timerEntries.set(this, entry);
    armedTimers.set(entry.id, entry);
  }
  ref() { this.#refed = true; return this; }
  unref() { this.#refed = false; return this; }
  hasRef() { return this.#refed; }
}

Object.defineProperty(Timeout.prototype, Symbol.dispose, {
  value: function (this: Timeout) { clearTimeout(this); },
  writable: true, configurable: true,
});
Object.defineProperty(Immediate.prototype, Symbol.dispose, {
  value: function (this: Immediate) { clearImmediate(this); },
  writable: true, configurable: true,
});

function clearTimeout(timer: unknown) {
  const entry = typeof timer === "number" || typeof timer === "string"
    ? armedTimers.get(Number(timer))
    : timer !== null && typeof timer === "object" ? timerEntries.get(timer) : undefined;
  if (entry && !entry.immediate) cancelTimer(entry);
}

function clearImmediate(immediate: unknown) {
  const entry = immediate !== null && typeof immediate === "object" ? timerEntries.get(immediate) : undefined;
  if (entry?.immediate) cancelTimer(entry);
}

Object.assign(globalThis, {
  setTimeout: (callback: unknown, delay: unknown, ...args: unknown[]) => new Timeout(timerCallback(callback), timerDelay(delay), args, false),
  setInterval: (callback: unknown, delay: unknown, ...args: unknown[]) => new Timeout(timerCallback(callback), timerDelay(delay), args, true),
  setImmediate: (callback: unknown, ...args: unknown[]) => new Immediate(timerCallback(callback), args),
  clearTimeout,
  clearInterval: clearTimeout,
  clearImmediate,
});

globalThis.__knotDispatchTimer = async (id: number) => {
  const entry = armedTimers.get(id);
  if (!entry) return;
  if (!entry.repeat) {
    armedTimers.delete(id);
    if (entry.immediate) entry.cleared = true;
  }
  let result;
  try {
    result = entry.callback.apply(entry.owner, entry.args);
  } finally {
    // An interval waits again only once its callback has returned, so slow
    // callbacks never stack missed ticks.
    if (entry.repeat && !entry.cleared) nativeBindings.timer("restart", id, entry.delay!);
  }
  await result;
};
