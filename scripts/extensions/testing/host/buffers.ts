// Buffers. Text edits, queries, and diffs are native, so none is faked.
import type * as Knot from "knot";
import { disposers, faked, nextId, notFaked, state, type FakeDocument, type KnotApi } from "./state.js";

// A fake buffer holds the text it was given and hands it back whole: it never
// edits, slices, or measures it, so its change listeners never run.
const buffers = new WeakMap<FakeDocument, Knot.Buffer>();

export function buffer(document: FakeDocument): Knot.Buffer {
  let proxy = buffers.get(document);
  if (proxy === undefined) {
    buffers.set(document, (proxy = faked<Knot.Buffer>("buffer", bufferMembers(document))));
    bufferDocuments.set(proxy, document);
  }
  return proxy;
}

export const bufferDocuments = new WeakMap<object, FakeDocument>();

function bufferMembers(document: FakeDocument) {
  return {
    snapshot: async (range?: Knot.ByteRange) => {
      if (range !== undefined) return notFaked("buffer.snapshot of a range")();
      return faked<Knot.TextSnapshot>("snapshot", { text: document.text, revision: document.revision });
    },
    onDidChange: async () => disposers(async () => {}),
  };
}

export const buffersApi: KnotApi["buffers"] = {
  // The fake persists no text, so a persisted buffer starts empty.
  create: async (options = {}) => {
    const document: FakeDocument = {
      id: nextId("buffer") as Knot.DocumentId,
      title: "",
      kind: "untitled",
      resourceUri: null,
      dirty: false,
      revision: 0,
      text: options.text ?? "",
      language: options.language ?? "plaintext",
    };
    state.bufferDocuments.set(document.id, document);
    const result = faked<Knot.ExtensionBuffer>("buffer", {
      ...bufferMembers(document),
      setText: async (text: string) => {
        document.text = text;
        document.revision += 1;
      },
      [Symbol.asyncDispose]: async () => {},
    });
    bufferDocuments.set(result, document);
    return result;
  },
};

export const diffApi: KnotApi["diff"] = notFaked("diff");

export const editorApi: KnotApi["editor"] = {
  activeBuffer: notFaked("editor.activeBuffer"),
};
