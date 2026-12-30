import { nativeLayout } from "./composites.js";
import { disposableHandle, ownership } from "./ownership.js";
import { request } from "./requests.js";
import { windowAuthority } from "./targets.js";
import { expectFunction, type Fn, type Opts, record } from "./values.js";

type ModalEntry = { listeners: Set<Fn>; closed: boolean };
const modalHandles = new Map<Native, ModalEntry>();

export async function dispatchModal(handle: Native) {
  const entry = modalHandles.get(handle);
  if (!entry) return;
  const reason = await request("acknowledgeModal", { modal: handle });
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
  const { id, title, toolbar, width, height, dismissable, layout }: Opts = record(options, "modal options must be an object");
  const handle = await request("openModal", {
    window: windowAuthority(window), id, title, toolbar, width, height, dismissable, layout: nativeLayout(layout),
  });
  const entry: ModalEntry = { listeners: new Set(), closed: false };
  modalHandles.set(handle, entry);
  const owned = ownership(() => {
    modalHandles.delete(handle);
    entry.listeners.clear();
  }, () => request("closeModal", { modal: handle }));
  return Object.freeze({
    async update(changes: unknown) {
      const { title, toolbar, layout }: Opts = record(changes, "modal update must be an object");
      owned.assertActive();
      await owned.track(request("updateModal", { modal: handle, title, toolbar, layout: nativeLayout(layout) }));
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
