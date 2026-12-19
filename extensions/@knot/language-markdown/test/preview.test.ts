import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { documents, windows } from "knot";
import * as host from "knot/testing";
import { readFileSync } from "node:fs";
import { runInThisContext } from "node:vm";
import {
  OPEN_PREVIEW, OPEN_PREVIEW_TO_SIDE, PAGE, SHOW_SOURCE, linkAction, pageRoots, previewTitle, renderMessage, scrollMessage, scrolledLine, startPreviews, trustRequested,
} from "../src/preview.js";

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

test("closing the document leaves its preview, which follows the file again once reopened", async () => {
  const id = await markdownWindow();
  await startPreviews();
  await host.run(OPEN_PREVIEW);
  host.closeDocument(id);
  await host.emit({ type: "documentClosed", document: id });
  assert.equal(host.composites()[0]?.closed, false);
  assert.equal(await host.run(SHOW_SOURCE, { composite: host.composites()[0]! }), "completed");
  assert.deepEqual(host.opens().map((open) => open.uri), ["file:///w/README.md"]);
  const [reopened] = await documents.list();
  await host.emit({ type: "documentOpened", document: reopened! });
  assert.equal(await host.run(OPEN_PREVIEW), "completed");
  assert.equal(host.composites().length, 1);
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

test("show source exists only on web views and reveals the document's editor", async () => {
  await startPreviews();
  assert.deepEqual(host.commandWhen(SHOW_SOURCE), ["view:web"]);
  await markdownWindow();
  await host.run(OPEN_PREVIEW);
  const composite = host.composites()[0]!;
  assert.equal(await host.run(SHOW_SOURCE), "unavailable");
  assert.equal(await host.run(SHOW_SOURCE, { composite }), "completed");
  assert.deepEqual(host.opens(), []);
});

test("show source presents the document again when its editor tab was closed", async () => {
  await startPreviews();
  const id = await markdownWindow();
  await host.run(OPEN_PREVIEW);
  const window = host.windowTargets()[0]!;
  await host.closeTab((await windows.get(window))!.panes[0]!.tabs[0]!.target);
  assert.equal(await host.run(SHOW_SOURCE, { composite: host.composites()[0]! }), "completed");
  assert.equal((await windows.get(window))!.panes[0]!.tabs.some((tab) => tab.document === id), true);
});

test("show source opens the file when the document itself is gone", async () => {
  await startPreviews();
  const id = await markdownWindow();
  await host.run(OPEN_PREVIEW);
  host.closeDocument(id);
  assert.equal(await host.run(SHOW_SOURCE, { composite: host.composites()[0]! }), "completed");
  assert.deepEqual(host.opens().map((open) => open.uri), ["file:///w/README.md"]);
});

test("a render message carries the text and the document's resource", () => {
  assert.deepEqual(renderMessage("# A\n", "file:///w/a.md", true), {
    type: "render", text: "# A\n", documentUri: "file:///w/a.md", trusted: true,
  });
  assert.deepEqual(renderMessage("", null, false), { type: "render", text: "", documentUri: null, trusted: false });
});

function pageView(index = 0) {
  const layout = host.composites()[index]!.layout.children[0]!;
  assert.equal(layout.type, "web");
  return (layout as { view: import("knot").ExtensionWebView }).view;
}

test("the page loads remote images only for a trusted folder", async () => {
  await startPreviews();
  await markdownWindow();
  await host.run(OPEN_PREVIEW);
  assert.equal(host.pageOptions(pageView()).remote, false);
  await host.closeComposite(host.composites()[0]!);
  await host.emit({ type: "presentationsChanged", window: (await windows.get(host.windowTargets()[0]!))! });
  host.setTrusted("file:///w", true);
  await host.run(OPEN_PREVIEW);
  assert.equal(host.pageOptions(pageView(1)).remote, true);
});

test("a document with no folder loads remote images", async () => {
  await startPreviews();
  const id = host.addDocument({ text: "# T\n", language: "markdown" });
  host.openWindow({ documents: [id] });
  await host.run(OPEN_PREVIEW);
  assert.equal(host.pageOptions(pageView()).remote, true);
});

test("a change of trust replaces the page and renders it again", async () => {
  await startPreviews();
  await markdownWindow();
  await host.run(OPEN_PREVIEW);
  const untrusted = pageView();
  host.setTrusted("file:///w", true);
  await host.emit({ type: "trustChanged" });
  const trusted = pageView();
  assert.notEqual(trusted, untrusted);
  assert.equal(host.pageOptions(trusted).remote, true);
  assert.deepEqual(host.pagePosts(trusted)[0], renderMessage("# Title\n", "file:///w/README.md", true));
  await assert.rejects(untrusted.post({}));
  host.setTrusted("file:///w", false);
  await host.emit({ type: "trustChanged" });
  assert.equal(host.pageOptions(pageView()).remote, false);
});

test("a trust change that leaves the preview's trust alone keeps its page", async () => {
  await startPreviews();
  await markdownWindow();
  await host.run(OPEN_PREVIEW);
  const view = pageView();
  await host.emit({ type: "trustChanged" });
  assert.equal(pageView(), view);
});

test("the page's trust action asks to trust the document's folder", async () => {
  await startPreviews();
  await markdownWindow();
  await host.run(OPEN_PREVIEW);
  assert.equal(trustRequested({ type: "trust" }), true);
  assert.equal(trustRequested({ type: "scroll", line: 1 }), false);
  await host.postFromPage(pageView(), { type: "trust" });
  assert.deepEqual(host.trustRequests(), [{ uri: "file:///w", target: host.windowTargets()[0] }]);
});

test("the page loads its libraries and script from the package's assets", () => {
  for (const asset of [
    "assets/vendor/markdown-it.min.js", "assets/vendor/purify.min.js", "assets/links.js", "assets/scroll.js", "assets/preview.js",
    "assets/preview.css",
  ]) {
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
const source = import.meta.url.replace("scripts/extensions/.test-build/", "");
runInThisContext(readFileSync(new URL("../assets/links.js", source), "utf8"));
runInThisContext(readFileSync(new URL("../assets/scroll.js", source), "utf8"));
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

type Block = { line: number; top: number };
type Scroll = {
  blocksOf(entries: Block[], lineCount: number, end: number): Block[];
  offsetOf(blocks: Block[], line: number): number;
  lineAt(blocks: Block[], offset: number): number;
};
const scroll = (globalThis as unknown as { knotScroll: Scroll }).knotScroll;

test("blocks run from the page's start to its end, skipping nested blocks on their parent's line", () => {
  const entries = [{ line: 2, top: 10 }, { line: 2, top: 10 }, { line: 4, top: 50 }, { line: 6, top: 40 }, { line: 9, top: 300 }];
  assert.deepEqual(scroll.blocksOf(entries, 20, 500), [
    { line: 0, top: 0 }, { line: 2, top: 10 }, { line: 4, top: 50 }, { line: 9, top: 300 }, { line: 20, top: 500 },
  ]);
});

test("lines and offsets map through the blocks around them", () => {
  const blocks = scroll.blocksOf([{ line: 2, top: 100 }, { line: 12, top: 300 }], 20, 700);
  assert.equal(scroll.offsetOf(blocks, 2), 100);
  assert.equal(scroll.offsetOf(blocks, 7), 200);
  assert.equal(scroll.offsetOf(blocks, 1), 50);
  assert.equal(scroll.offsetOf(blocks, 30), 700);
  assert.equal(scroll.lineAt(blocks, 200), 7);
  assert.equal(scroll.lineAt(blocks, 900), 20);
  for (const line of [0, 3, 12, 15]) assert.equal(scroll.lineAt(blocks, scroll.offsetOf(blocks, line)), line);
});

test("a scroll message from the page carries a fractional source line", () => {
  assert.equal(scrolledLine({ type: "scroll", line: 7.8 }), 7.8);
  assert.equal(scrolledLine({ type: "scroll", line: -1 }), 0);
  assert.equal(scrolledLine({ type: "scroll", line: "7" }), null);
  assert.equal(scrolledLine({ type: "link", url: "x" }), null);
  assert.deepEqual(scrollMessage(3), { type: "scroll", line: 3 });
});

const LONG = Array.from({ length: 60 }, (_, index) => `line ${index}`).join("\n");

async function longPreview() {
  const id = host.addDocument({ uri: "file:///w/long.md", text: LONG, language: "markdown" });
  const window = host.openWindow({ documents: [id] });
  await startPreviews();
  await host.run(OPEN_PREVIEW);
  const layout = host.composites()[0]!.layout.children[0]!;
  assert.equal(layout.type, "web");
  const view = (layout as { view: import("knot").ExtensionWebView }).view;
  const scrolls = () => host.pagePosts(view).filter((message) => scrolledLine(message) !== null);
  return { id, window, view, scrolls };
}

test("the page starts at the editor's top line and follows its scrolling", async () => {
  const { scrolls } = await longPreview();
  assert.deepEqual(scrolls(), [scrollMessage(0)]);
  await host.scrollEditor(20);
  assert.deepEqual(scrolls().at(-1), scrollMessage(20));
  await host.scrollEditor(20.25);
  assert.deepEqual(scrolls().at(-1), scrollMessage(20.25));
});

test("scrolling the page scrolls the editor without echoing back", async () => {
  const { window, view, scrolls } = await longPreview();
  await host.postFromPage(view, scrollMessage(30.4));
  assert.equal(host.editorView(window).top, 30.4);
  assert.equal(scrolls().length, 1);
  await host.postFromPage(view, scrollMessage(30.5));
  assert.equal(host.editorView(window).top, 30.5);
  assert.equal(scrolls().length, 1);
  await host.scrollEditor(10);
  assert.deepEqual(scrolls().at(-1), scrollMessage(10));
});

test("the preview follows the last focused editor on its document", async () => {
  const { id, view, scrolls } = await longPreview();
  const other = host.openWindow({ documents: [id] });
  await host.emit({ type: "presentationsChanged", window: (await windows.get(other))! });
  await host.scrollEditor(25, other);
  assert.deepEqual(scrolls().at(-1), scrollMessage(25));
  await host.scrollEditor(5);
  assert.deepEqual(scrolls().at(-1), scrollMessage(25));
  await host.postFromPage(view, scrollMessage(40));
  assert.equal(host.editorView(other).top, 40);
});
