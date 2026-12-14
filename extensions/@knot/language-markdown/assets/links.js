// URL handling for the preview page: where an image or link in a document
// points, resolved against the document's own URI. Loaded before preview.js,
// it defines `knotLinks`.
"use strict";

globalThis.knotLinks = (() => {
  function resolve(reference, documentUri) {
    try {
      return new URL(reference, documentUri ?? undefined);
    } catch {
      return null;
    }
  }

  /** The `src` an image should load: remote and inline images as written, a
   * local one through `/resource/`; null for one that cannot be placed. */
  function imageSource(src, documentUri) {
    const url = resolve(src, documentUri);
    if (url === null) return null;
    if (url.protocol === "https:" || url.protocol === "data:") return url.href;
    if (url.protocol !== "file:") return null;
    url.hash = "";
    return "/resource/" + encodeURIComponent(url.href);
  }

  /** What following a link does: `{ anchor }` to scroll the page, `{ url }`
   * for the package to open, or null for a link that goes nowhere. */
  function linkTarget(href, documentUri) {
    if (href.startsWith("#")) return { anchor: decodeURIComponent(href.slice(1)) };
    const url = resolve(href, documentUri);
    if (url === null) return null;
    const known = ["http:", "https:", "mailto:", "file:"];
    return known.includes(url.protocol) ? { url: url.href } : null;
  }

  /** The anchor a heading gets, as GitHub forms it; `seen` counts repeats. */
  function slug(text, seen) {
    const base = text.trim().toLowerCase().replace(/[^\p{L}\p{N}\s-]/gu, "").replace(/\s/g, "-");
    const count = seen.get(base) ?? 0;
    seen.set(base, count + 1);
    return count === 0 ? base : `${base}-${count}`;
  }

  return { imageSource, linkTarget, slug };
})();
