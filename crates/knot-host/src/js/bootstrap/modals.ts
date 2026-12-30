import { compositeLayoutJson, compositeToolbar } from "./composites.js";
import { disposableHandle, ownership } from "./ownership.js";
import { request } from "./requests.js";
import { windowAuthority } from "./targets.js";
import { expectFunction, type Fn, isObject, type Rec, record } from "./values.js";

type ModalEntry = { listeners: Set<Fn>; closed: boolean };
const modalHandles = new Map<Native, ModalEntry>();

export async function dispatchModal(handle: Native) {
  const entry = modalHandles.get(handle);
  if (!entry) return;
  const reason = await request("acknowledgeModal", handle);
  if (reason === null) return;
  entry.closed = true;
  modalHandles.delete(handle);
  const event = Object.freeze({ reason });
  const results = await Promise.allSettled([...entry.listeners].map((listener) => listener(event)));
  entry.listeners.clear();
  const failure = results.find((result) => result.status === "rejected");
  if (failure) throw failure.reason;
}

export async function openModal(window: unknown, options: unknown) {
  const given = record(options, "modal options must be an object");
  const target = windowAuthority(window);
  const { id, title, toolbar, width, height, dismissable } = given;
  if (id !== undefined && (typeof id !== "string" || id === "")) throw new TypeError("modal id must be a non-empty string");
  if (typeof title !== "string") throw new TypeError("modal title must be a string");
  for (const [name, size] of [["width", width], ["height", height]]) {
    if (size !== undefined) {
      const pixels = isObject(size) ? (size as Rec).pixels : undefined;
      if (Object.keys(size as object).length !== 1 || typeof pixels !== "number" || !Number.isFinite(pixels) || pixels <= 0) {
        throw new TypeError(`modal ${name} must be { pixels } with a positive number`);
      }
    }
  }
  if (dismissable !== undefined && typeof dismissable !== "boolean") throw new TypeError("modal dismissable must be a boolean");
  const wire = JSON.stringify({
    ...(id === undefined ? {} : { id }),
    title,
    toolbar: JSON.parse(toolbar === undefined ? "[]" : compositeToolbar(toolbar)),
    ...(width === undefined ? {} : { width: (width as Rec).pixels }),
    ...(height === undefined ? {} : { height: (height as Rec).pixels }),
    ...(dismissable === undefined ? {} : { dismissable }),
  });
  const handle = await request("openModal", target, wire, compositeLayoutJson(given.layout, "modal"));
  const entry: ModalEntry = { listeners: new Set(), closed: false };
  modalHandles.set(handle, entry);
  const owned = ownership(() => {
    modalHandles.delete(handle);
    entry.listeners.clear();
  }, () => request("closeModal", handle));
  return Object.freeze({
    async update(changes: unknown) {
      const next = record(changes, "modal update must be an object");
      if (next.title !== undefined && typeof next.title !== "string") throw new TypeError("modal title must be a string");
      owned.assertActive();
      await owned.track(request("updateModal", handle,
        JSON.stringify({
          ...(next.title === undefined ? {} : { title: next.title }),
          ...(next.toolbar === undefined ? {} : { toolbar: JSON.parse(compositeToolbar(next.toolbar)) }),
        }),
        next.layout === undefined ? null : compositeLayoutJson(next.layout, "modal")));
    },
    async close() {
      if (entry.closed) return;
      await owned.dispose();
    },
    onDidClose(listener: unknown) {
      expectFunction(listener, "onDidClose requires a listener");
      owned.assertActive();
      entry.listeners.add(listener);
      return disposableHandle({ dispose: async () => { entry.listeners.delete(listener); } });
    },
    [Symbol.asyncDispose]: () => owned.dispose(),
  });
}
