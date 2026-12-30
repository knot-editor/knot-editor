import { withFrame } from "./frames.js";
import { disposableHandle, ownership } from "./ownership.js";
import { request } from "./requests.js";
import { expectFunction, type Fn, record, string, textList, validateJsonValue } from "./values.js";

export const webViewHandles = new WeakMap<object, Native>();
/** A web view this package owns, which a layout shows with a `web` member. */
export async function createWebView(options: unknown) {
  const given = record(options, "web view options must be an object");
  for (const name of Object.keys(given)) {
    if (name !== "html" && name !== "roots" && name !== "remote") throw new TypeError(`web view options have no ${name}`);
  }
  const roots = given.roots === undefined ? [] : textList(given.roots, "web view roots must be resource URIs");
  if (given.remote !== undefined && typeof given.remote !== "boolean") throw new TypeError("web view remote must be a boolean");
  const id = await request("createWebView", string(given.html, "web view html must be text"), roots, given.remote === true);
  const owned = ownership(() => {}, () => request("disposeWebView", id));
  const listeners = { message: new Set<Fn>(), link: new Set<Fn>() };
  let running = false;
  // Reads the page's events while a listener is attached; events that arrive
  // meanwhile wait in the application. Each event reaches the listeners
  // attached when it is read, one listener after another.
  const pump = () => withFrame(null, async () => {
    try {
      while (listeners.message.size + listeners.link.size > 0) {
        const text = await request("nextWebViewEvent", id);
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
  const view = Object.freeze({
    setHtml: (html: unknown) => owned.track(request("setWebViewHtml", id, string(html, "web view html must be text"))),
    post: (message: unknown) => owned.track(request("postWebView", id, JSON.stringify(validateJsonValue(message)))),
    onMessage: listen(listeners.message, "onMessage"),
    onLink: listen(listeners.link, "onLink"),
    [Symbol.asyncDispose]: () => owned.dispose(),
  });
  webViewHandles.set(view, id);
  return view;
}
