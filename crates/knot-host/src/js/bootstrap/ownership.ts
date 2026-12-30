import { hostError } from "./errors.js";

export function ownership(removeLocal: () => void, release: () => Promise<unknown>) {
  let inactive = false;
  let cleanup: Promise<void> | undefined;
  const pending = new Set<Promise<unknown>>();
  return {
    assertActive() { if (inactive) hostError("OwnershipDisposed"); },
    track<T>(promise: Promise<T>) {
      pending.add(promise);
      promise.then(() => pending.delete(promise), () => pending.delete(promise));
      return promise;
    },
    dispose() {
      if (cleanup) return cleanup;
      inactive = true;
      removeLocal();
      const releasePromise = release();
      const earlier = [...pending];
      cleanup = Promise.allSettled([...earlier, releasePromise]).then((results) => {
        const releaseResult = results.at(-1)!;
        if (releaseResult.status === "rejected") throw releaseResult.reason;
      });
      return cleanup;
    },
  };
}

/** A frozen handle released by `await using` or `[Symbol.asyncDispose]()`. */
export function disposableHandle(owned: { dispose(): Promise<void> }) {
  return Object.freeze({
    [Symbol.asyncDispose]: () => owned.dispose(),
  });
}
