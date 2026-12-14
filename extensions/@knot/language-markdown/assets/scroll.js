// Scroll mapping for the preview page: between a source line and the page's
// scroll offset, through the blocks that carry `data-line`. Loaded before
// preview.js, it defines `knotScroll`.
"use strict";

globalThis.knotScroll = (() => {
  /** The blocks to map through, from `{ line, top }` entries in document
   * order: the page's start and end bracket them, and an entry that does not
   * advance both its line and its offset (a nested block on its parent's
   * line, say) is left out. */
  function blocksOf(entries, lineCount, end) {
    const blocks = [{ line: 0, top: 0 }];
    for (const entry of [...entries, { line: lineCount, top: end }]) {
      const last = blocks[blocks.length - 1];
      if (entry.line > last.line && entry.top >= last.top) blocks.push(entry);
    }
    return blocks;
  }

  /** Interpolates between the bracketing blocks: `from` is the key searched,
   * `to` the one returned. */
  function map(blocks, value, from, to) {
    let index = 0;
    while (index + 1 < blocks.length && blocks[index + 1][from] <= value) index++;
    const block = blocks[index];
    const next = blocks[index + 1];
    if (next === undefined || next[from] === block[from]) return block[to];
    return block[to] + ((next[to] - block[to]) * (value - block[from])) / (next[from] - block[from]);
  }

  /** The scroll offset that puts source line `line` at the top. */
  function offsetOf(blocks, line) {
    return map(blocks, line, "line", "top");
  }

  /** The source line, fractional, at scroll offset `offset`. */
  function lineAt(blocks, offset) {
    return map(blocks, offset, "top", "line");
  }

  return { blocksOf, offsetOf, lineAt };
})();
