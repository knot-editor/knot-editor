// Pasting a URL over selected text makes a link, in prose and in the inline
// language a paragraph's text parses as. A document's preview renders it in a
// tab of its own. Activation completes before startup restores windows, so
// restored documents have both from their first frame.
import { pasteContract } from "knot";
import { startPreviews } from "./preview.js";
import { pasteProvider } from "./paste.js";

export async function start() {
  await Promise.all([
    pasteContract("markdown").serve(pasteProvider),
    pasteContract("markdown_inline").serve(pasteProvider),
  ]);
  await startPreviews();
}
