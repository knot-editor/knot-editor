import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { windows } from "knot";
import * as host from "knot/testing";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { runInThisContext } from "node:vm";
import { OPEN_PREVIEW, OPEN_PREVIEW_TO_SIDE, PAGE, linkAction, pageRoots, previewTitle, renderMessage, startPreviews } from "../src/preview.js";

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
  for (const asset of ["assets/vendor/markdown-it.min.js", "assets/vendor/purify.min.js", "assets/links.js", "assets/preview.js", "assets/preview.css"]) {
    assert.ok(PAGE.includes(`"${asset}"`), asset);
  }
  assert.equal(previewTitle({ title: "notes.md" }), "Preview notes.md");
});

type Links = {
  imageSource(src: string, documentUri: string | null): string | null;
  linkTarget(href: string, documentUri: string | null): { anchor: string } | { url: string } | null;
  slug(text: string, seen: Map<string, number>): string;
};
// The page script is a plain script, run here from the package's source tree.
const source = fileURLToPath(import.meta.url).replace("scripts/extensions/.test-build/", "");
runInThisContext(readFileSync(new URL("../assets/links.js", `file://${source}`), "utf8"));
const links = (globalThis as unknown as { knotLinks: Links }).knotLinks;
const doc = "file:///w/docs/README.md";

test("images resolve against the document and load through /resource/", () => {
  const resource = (uri: string) => "/resource/" + encodeURIComponent(uri);
  assert.equal(links.imageSource("img/a b.png", doc), resource("file:///w/docs/img/a%20b.png"));
  assert.equal(links.imageSource("../logo.png", doc), resource("file:///w/logo.png"));
  assert.equal(links.imageSource("/abs/x.png", doc), resource("file:///abs/x.png"));
  assert.equal(links.imageSource("https://img.shields.io/x.svg", doc), "https://img.shields.io/x.svg");
  assert.equal(links.imageSource("a.png", null), null);
  assert.equal(links.imageSource("http://insecure/x.png", doc), null);
});

test("links scroll, open in Knot, or open outside it", () => {
  assert.deepEqual(links.linkTarget("#my-title", doc), { anchor: "my-title" });
  assert.deepEqual(links.linkTarget("other.md#top", doc), { url: "file:///w/docs/other.md#top" });
  assert.deepEqual(links.linkTarget("https://example.com/a", doc), { url: "https://example.com/a" });
  assert.deepEqual(links.linkTarget("mailto:a@b.c", doc), { url: "mailto:a@b.c" });
  assert.equal(links.linkTarget("javascript:alert(1)", doc), null);
  assert.equal(links.linkTarget("other.md", null), null);
});

test("headings get GitHub-style anchors", () => {
  const seen = new Map<string, number>();
  assert.equal(links.slug("Hello, World!", seen), "hello-world");
  assert.equal(links.slug("Hello, World!", seen), "hello-world-1");
});

test("the package opens what the page reports", () => {
  assert.deepEqual(linkAction({ type: "link", url: "https://a.b/" }), { type: "external", url: "https://a.b/" });
  assert.deepEqual(linkAction({ type: "link", url: "mailto:a@b.c" }), { type: "external", url: "mailto:a@b.c" });
  assert.deepEqual(linkAction({ type: "link", url: "file:///w/a.md" }), { type: "file", url: "file:///w/a.md" });
  assert.equal(linkAction({ type: "link", url: "javascript:1" }), null);
  assert.equal(linkAction({ type: "other" }), null);
  assert.equal(linkAction("link"), null);
});

test("a page may read the document's folder and the workspace roots", () => {
  assert.deepEqual(pageRoots(doc, ["file:///w", "file:///w/docs"]), ["file:///w/docs", "file:///w"]);
  assert.deepEqual(pageRoots(null, ["file:///w"]), ["file:///w"]);
});
