// The Markdown preview page. Each `render` message from the package carries a
// document's text, which is rendered with markdown-it, sanitized with
// DOMPurify, and shown; fenced `mermaid` blocks become diagrams, loading
// Mermaid the first time one is present. Block elements carry their first
// source line as `data-line`, through which the page and the package's editor
// keep each other's scroll position: `scroll` messages carry the source line
// at the top, both ways.
"use strict";

const md = markdownit({ html: true, linkify: true });

md.core.ruler.push("source_lines", (state) => {
  for (const token of state.tokens) {
    if (token.map !== null && token.block && token.nesting >= 0) token.attrSet("data-line", String(token.map[0]));
  }
});

const fence = md.renderer.rules.fence;
md.renderer.rules.fence = (tokens, index, options, env, self) => {
  const token = tokens[index];
  if (token.info.trim().split(/\s+/)[0] !== "mermaid") return fence(tokens, index, options, env, self);
  const line = token.attrGet("data-line");
  return `<pre class="mermaid" data-line="${line}">${md.utils.escapeHtml(token.content)}</pre>\n`;
};

const content = document.getElementById("content");
const notice = document.getElementById("notice");
notice.querySelector("button").addEventListener("click", () => knot.post({ type: "trust" }));
let last = null;
let documentUri = null;
let mermaidLoad = null;
/** The source line last scrolled to, from either side; a render returns to it. */
let syncedLine = null;

function loadMermaid() {
  mermaidLoad ??= new Promise((resolve, reject) => {
    const script = document.createElement("script");
    script.src = "assets/vendor/mermaid.min.js";
    script.onload = () => resolve(globalThis.mermaid);
    script.onerror = () => reject(new Error("Mermaid failed to load"));
    document.head.append(script);
  });
  return mermaidLoad;
}

function scheme() {
  return getComputedStyle(document.documentElement).colorScheme === "dark" ? "dark" : "light";
}

let rendering = Promise.resolve();
/** Whether the document's folder is trusted, so remote images load. */
let trusted = true;

function place() {
  for (const image of content.querySelectorAll("img[src]")) {
    const src = knotLinks.imageSource(image.getAttribute("src"), documentUri);
    if (src === null) image.removeAttribute("src");
    else image.setAttribute("src", src);
  }
  const seen = new Map();
  for (const heading of content.querySelectorAll("h1, h2, h3, h4, h5, h6")) {
    heading.id = knotLinks.slug(heading.textContent, seen);
  }
}

async function render(text) {
  content.innerHTML = DOMPurify.sanitize(md.render(text));
  place();
  notice.hidden = trusted || content.querySelector('img[src^="https:"]') === null;
  const diagrams = [...content.querySelectorAll("pre.mermaid")];
  if (diagrams.length === 0) return;
  const mermaid = await loadMermaid();
  mermaid.initialize({ startOnLoad: false, securityLevel: "strict", theme: scheme() === "dark" ? "dark" : "default" });
  // A diagram Mermaid cannot parse shows its error in place of the others' output.
  await mermaid.run({ nodes: diagrams, suppressErrors: true });
}

function blocks() {
  const entries = [];
  for (const element of content.querySelectorAll("[data-line]")) {
    entries.push({ line: Number(element.dataset.line), top: element.getBoundingClientRect().top + window.scrollY });
  }
  const end = content.getBoundingClientRect().bottom + window.scrollY;
  return knotScroll.blocksOf(entries, (last ?? "").split("\n").length, end);
}

/** The offset the page scrolled itself to, whose scroll event is not reported. */
let ownScroll = null;

function scrollToLine(line) {
  syncedLine = line;
  const before = window.scrollY;
  window.scrollTo(0, knotScroll.offsetOf(blocks(), line));
  if (window.scrollY !== before) ownScroll = window.scrollY;
}

function show(text) {
  last = text;
  rendering = rendering
    .then(() => render(text))
    .then(() => (syncedLine === null ? undefined : scrollToLine(syncedLine)))
    .catch((error) => console.error(error));
}

knot.onMessage((message) => {
  if (message?.type === "render" && typeof message.text === "string") {
    documentUri = message.documentUri ?? null;
    trusted = message.trusted !== false;
    show(message.text);
  } else if (message?.type === "scroll" && typeof message.line === "number") {
    // After the render before it, so the line maps through the current blocks.
    const line = message.line;
    rendering = rendering.then(() => scrollToLine(line));
  }
});

// The user's scrolling reports the line at the top, once a frame.
let reportQueued = false;
window.addEventListener("scroll", () => {
  const own = ownScroll !== null && Math.abs(window.scrollY - ownScroll) < 1;
  ownScroll = null;
  if (own || reportQueued) return;
  reportQueued = true;
  requestAnimationFrame(() => {
    reportQueued = false;
    syncedLine = knotScroll.lineAt(blocks(), window.scrollY);
    knot.post({ type: "scroll", line: syncedLine });
  });
});

// Following a link scrolls to an anchor here, or asks the package to open the rest.
document.addEventListener("click", (event) => {
  const link = event.target.closest?.("a[href]");
  if (link === null || link === undefined) return;
  event.preventDefault();
  const target = knotLinks.linkTarget(link.getAttribute("href"), documentUri);
  if (target === null) return;
  if (target.anchor === undefined) knot.post({ type: "link", url: target.url });
  else document.getElementById(target.anchor)?.scrollIntoView();
});

// A theme change sets the root's style, so diagrams follow a new color scheme.
let shownScheme = scheme();
new MutationObserver(() => {
  const now = scheme();
  if (now === shownScheme) return;
  shownScheme = now;
  if (last !== null) show(last);
}).observe(document.documentElement, { attributes: true, attributeFilter: ["style"] });
