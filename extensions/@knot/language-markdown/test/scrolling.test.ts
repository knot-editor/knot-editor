import assert from "node:assert/strict";
import { test } from "node:test";
import type { EditorHandle, ViewNodeTarget, Viewport } from "knot";
import { follow, fromPage, scrolledLine, scrollMessage, type Followed } from "../src/scrolling.js";

test("a scroll message from the page carries a fractional source line", () => {
  assert.equal(scrolledLine({ type: "scroll", line: 7.8 }), 7.8);
  assert.equal(scrolledLine({ type: "scroll", line: -1 }), 0);
  assert.equal(scrolledLine({ type: "scroll", line: "7" }), null);
  assert.equal(scrolledLine({ type: "link", url: "x" }), null);
  assert.deepEqual(scrollMessage(3), { type: "scroll", line: 3 });
});

/** An editor that reports each scroll, as the native one does. */
function editor(top = 0) {
  let listener: ((viewport: Viewport) => unknown) | null = null;
  const scroll = async (line: number) => {
    top = line;
    await listener?.({ line } as Viewport);
  };
  const handle = {
    viewport: async () => ({ line: top }),
    scrollToLine: scroll,
    onDidChangeViewport: async (next: (viewport: Viewport) => unknown) => {
      listener = next;
      return { [Symbol.asyncDispose]: async () => void (listener = null) };
    },
    [Symbol.asyncDispose]: async () => {},
  } as unknown as EditorHandle;
  return { handle, scroll, top: () => top };
}

function page() {
  const lines: (number | null)[] = [];
  const preview: Followed = {
    view: { post: async (message) => void lines.push(scrolledLine(message)) },
    following: null,
    source: null,
    closed: false,
  };
  return { preview, lines };
}

const target = (name: string) => name as unknown as ViewNodeTarget;

test("the page starts at the editor's top line and follows its scrolling", async () => {
  const { preview, lines } = page();
  const source = editor(3);
  await follow(preview, target("a"), async () => source.handle);
  await source.scroll(20.25);
  assert.deepEqual(lines, [3, 20.25]);
});

test("scrolling the page scrolls the editor without echoing back", async () => {
  const { preview, lines } = page();
  const source = editor();
  await follow(preview, target("a"), async () => source.handle);
  await fromPage(preview, 30.4);
  await fromPage(preview, 30.5);
  assert.equal(source.top(), 30.5);
  assert.deepEqual(lines, [0]);
  await source.scroll(10);
  assert.deepEqual(lines, [0, 10]);
});

test("the preview follows the last editor it was given", async () => {
  const { preview, lines } = page();
  const first = editor(5);
  const second = editor(25);
  await follow(preview, target("a"), async () => first.handle);
  await follow(preview, target("b"), async () => second.handle);
  await first.scroll(8);
  assert.deepEqual(lines, [5, 25]);
  await fromPage(preview, 40);
  assert.equal(second.top(), 40);
});
