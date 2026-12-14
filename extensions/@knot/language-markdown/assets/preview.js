// The Markdown preview page. Each `render` message from the package carries a
// document's text, which is rendered with markdown-it, sanitized with
// DOMPurify, and shown; fenced `mermaid` blocks become diagrams, loading
// Mermaid the first time one is present. Block elements carry their first
// source line as `data-line`.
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
let last = null;
let documentUri = null;
let mermaidLoad = null;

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
  const diagrams = [...content.querySelectorAll("pre.mermaid")];
  if (diagrams.length === 0) return;
  const mermaid = await loadMermaid();
  mermaid.initialize({ startOnLoad: false, securityLevel: "strict", theme: scheme() === "dark" ? "dark" : "default" });
  // A diagram Mermaid cannot parse shows its error in place of the others' output.
  await mermaid.run({ nodes: diagrams, suppressErrors: true });
}

function show(text) {
  last = text;
  rendering = rendering.then(() => render(text)).catch((error) => console.error(error));
}

knot.onMessage((message) => {
  if (message?.type !== "render" || typeof message.text !== "string") return;
  documentUri = message.documentUri ?? null;
  show(message.text);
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
