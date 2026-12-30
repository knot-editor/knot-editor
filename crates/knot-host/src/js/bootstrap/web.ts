import { withFrame } from "./frames.js";
import { disposableHandle, ownership } from "./ownership.js";
import { request } from "./requests.js";
import { expectFunction, type Fn, validateJsonValue } from "./values.js";

export const webViewHandles = new WeakMap<object, Native>();
/** A web view this package owns, which a layout shows with a `web` member. */
export async function createWebView(options: Native) {
  const view = await request("createWebView", options);
  const owned = ownership(() => {}, () => request("disposeWebView", { view }));
  const listeners = { message: new Set<Fn>(), link: new Set<Fn>() };
  let running = false;
  // Reads the page's events while a listener is attached; events that arrive
  // meanwhile wait in the application. Each event reaches the listeners
  // attached when it is read, one listener after another.
  const pump = () => withFrame(null, async () => {
    try {
      while (listeners.message.size + listeners.link.size > 0) {
        const text = await request("nextWebViewEvent", { view });
        if (text === null) break;
        const event = JSON.parse(text);
        const [targets, value] = event.kind === "message"
          ? [listeners.message, JSON.parse(event.data)]
          : [listeners.link, event.url];
        for (const listener of [...targets]) {
          try { await listener(value); } catch (error) { void Promise.reject(error); }
        }
      }
    } finally {
      running = false;
    }
  });
  const listen = (targets: Set<Fn>, name: string) => (listener: unknown) => {
    expectFunction(listener, `${name} requires a listener`);
    targets.add(listener);
    if (!running) {
      running = true;
      pump().catch(() => {});
    }
    return disposableHandle({ dispose: () => { targets.delete(listener); return Promise.resolve(); } });
  };
  const handle = Object.freeze({
    setHtml: (html: Native) => owned.track(request("setWebViewHtml", { view, html })),
    post: (message: unknown) => owned.track(request("postWebView", {
      view, message: JSON.stringify(validateJsonValue(message)),
    })),
    onMessage: listen(listeners.message, "onMessage"),
    onLink: listen(listeners.link, "onLink"),
    [Symbol.asyncDispose]: () => owned.dispose(),
  });
  webViewHandles.set(handle, view);
  return handle;
}
