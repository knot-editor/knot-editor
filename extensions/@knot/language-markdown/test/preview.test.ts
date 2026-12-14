import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { windows } from "knot";
import * as host from "knot/testing";
import { OPEN_PREVIEW, OPEN_PREVIEW_TO_SIDE, PAGE, previewTitle, renderMessage, startPreviews } from "../src/preview.js";

beforeEach(() => host.reset());

async function markdownWindow() {
  const id = host.addDocument({ uri: "file:///w/README.md", text: "# Title\n", language: "markdown" });
  host.openWindow({ documents: [id] });
  return id;
}

test("the commands exist only on Markdown editors", async () => {
  await startPreviews();
  assert.deepEqual(host.commandWhen(OPEN_PREVIEW), ["language:markdown"]);
  assert.deepEqual(host.commandWhen(OPEN_PREVIEW_TO_SIDE), ["language:markdown"]);
});

test("a preview opens a tab whose layout holds the page", async () => {
  await startPreviews();
  await markdownWindow();
  assert.equal(await host.run(OPEN_PREVIEW), "completed");
  const [composite] = host.composites();
  assert.equal(composite?.tab.title, "Preview README.md");
  assert.equal(composite?.layout.children[0]?.type, "web");
  assert.equal(composite?.options.beside, undefined);
});

test("with focus in a tool window the preview is of the active editor's document", async () => {
  await startPreviews();
  await markdownWindow();
  assert.equal(await host.run(OPEN_PREVIEW, { view: "files" }), "completed");
  assert.equal(host.composites()[0]?.tab.title, "Preview README.md");
});

test("to the side opens the tab beside the editor", async () => {
  await startPreviews();
  await markdownWindow();
  await host.run(OPEN_PREVIEW_TO_SIDE);
  assert.equal(host.composites()[0]?.options.beside, true);
});

test("opening a document's preview again shows the one it has", async () => {
  await startPreviews();
  await markdownWindow();
  await host.run(OPEN_PREVIEW);
  await host.run(OPEN_PREVIEW_TO_SIDE);
  assert.equal(host.composites().length, 1);
});

test("closing the document closes its preview", async () => {
  const id = await markdownWindow();
  await startPreviews();
  await host.run(OPEN_PREVIEW);
  host.closeDocument(id);
  await host.emit({ type: "documentClosed", document: id });
  assert.equal(host.composites()[0]?.closed, true);
});

test("a closed preview tab opens anew", async () => {
  await startPreviews();
  await markdownWindow();
  await host.run(OPEN_PREVIEW);
  await host.closeComposite(host.composites()[0]!);
  await host.emit({ type: "presentationsChanged", window: (await windows.get(host.windowTargets()[0]!))! });
  await host.run(OPEN_PREVIEW);
  assert.equal(host.composites().length, 2);
  assert.equal(host.composites()[1]?.closed, false);
});

test("a render message carries the text and the document's resource", () => {
  assert.deepEqual(renderMessage("# A\n", "file:///w/a.md"), { type: "render", text: "# A\n", documentUri: "file:///w/a.md" });
  assert.deepEqual(renderMessage("", null), { type: "render", text: "", documentUri: null });
});

test("the page loads its libraries and script from the package's assets", () => {
  for (const asset of ["assets/vendor/markdown-it.min.js", "assets/vendor/purify.min.js", "assets/preview.js", "assets/preview.css"]) {
    assert.ok(PAGE.includes(`"${asset}"`), asset);
  }
  assert.equal(previewTitle({ title: "notes.md" }), "Preview notes.md");
});
