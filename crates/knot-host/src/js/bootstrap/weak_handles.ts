const MIN_SWEEP_SIZE = 64;

/** Handles by native key: one object per key while the extension holds it, so
 * handles compare by identity without outliving their last use. */
export class WeakHandles<K, V extends object> {
  readonly #refs = new Map<K, WeakRef<V>>();
  #sweepSize = MIN_SWEEP_SIZE;

  get(key: K): V | undefined {
    return this.#refs.get(key)?.deref();
  }

  /** Drops the entries of collected handles each time the map doubles. No
   * `FinalizationRegistry`: its callbacks need V8's platform message loop,
   * which the host doesn't run. */
  set(key: K, handle: V) {
    if (this.#refs.size >= this.#sweepSize) {
      for (const [key, ref] of this.#refs) {
        if (ref.deref() === undefined) this.#refs.delete(key);
      }
      this.#sweepSize = Math.max(MIN_SWEEP_SIZE, this.#refs.size * 2);
    }
    this.#refs.set(key, new WeakRef(handle));
  }
}
