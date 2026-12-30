import { errorStack } from "./errors.js";
import { nativeBindings } from "./native.js";

// The frame of the invocation a continuation belongs to travels with the
// continuation itself (V8's continuation-preserved embedder data), so it
// survives awaits and promise reactions. `liveFrames` indexes the frames of
// unfinished command invocations for cancellation.
export const liveFrames = new Map<unknown, Frame>();

export type Frame = {
  root: Native;
  invocation?: Native;
  controller?: KnotAbortController;
  buffer?: Native;
  capture?: Native;
  target?: Native;
};

export function currentFrame(): Frame | null {
  return (nativeBindings.frame() as Frame | null | undefined) ?? null;
}

export function withFrame<T>(frame: Frame | null, run: () => T): T {
  const previous = nativeBindings.frame();
  nativeBindings.frame(frame);
  try {
    return run();
  } finally {
    nativeBindings.frame(previous);
  }
}

const signalAborters = new WeakMap<object, (reason: unknown) => void>();

type AbortListener = (this: KnotAbortSignal, event: Readonly<{ type: "abort"; target: KnotAbortSignal }>) => unknown;

class KnotAbortSignal {
  #aborted = false;
  #reason: unknown = undefined;
  #listeners = new Set<AbortListener>();
  constructor() { signalAborters.set(this, (reason: unknown) => this.#abort(reason)); }
  get aborted() { return this.#aborted; }
  get reason() { return this.#reason; }
  addEventListener(type: unknown, listener: unknown) {
    if (type !== "abort" || typeof listener !== "function") throw new TypeError("expected an abort listener");
    if (!this.#aborted) this.#listeners.add(listener as AbortListener);
  }
  removeEventListener(type: unknown, listener: unknown) {
    if (type !== "abort" || typeof listener !== "function") throw new TypeError("expected an abort listener");
    this.#listeners.delete(listener as AbortListener);
  }
  throwIfAborted() {
    if (this.#aborted) throw this.#reason;
  }
  #abort(reason: unknown) {
    if (this.#aborted) return;
    this.#aborted = true;
    this.#reason = reason;
    for (const listener of this.#listeners) {
      try { listener.call(this, Object.freeze({ type: "abort", target: this })); }
      catch (error) {
        let message;
        try { message = errorStack(error); } catch { message = "abort listener failed"; }
        nativeBindings.reportCancellationListenerFailure(message);
      }
    }
    this.#listeners.clear();
  }
}

export class KnotAbortController {
  signal = Object.freeze(new KnotAbortSignal());
  abort(reason: unknown = new Error("command cancelled")) { signalAborters.get(this.signal)!(reason); }
}
