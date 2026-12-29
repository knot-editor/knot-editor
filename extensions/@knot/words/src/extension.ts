// Words: offers the words of the current document and of other open
// documents as completions. Each open document keeps a word index that its
// changes update line by line, so a request reads memory, not text.
import { completionContract, documents, settings } from "knot";
import type { CompletionRequest, CompletionResult, DocumentInfo } from "knot";
import { candidates, sourcesFor, WordIndex } from "./index.js";
import { AUTO, ENABLED, MIN_LENGTH, SCOPE, defineSettings } from "./settings.js";

type Tracked = { info: DocumentInfo; index: WordIndex };

export async function start() {
  await defineSettings();
  const open = new Map<string, Tracked>();

  await documents.track(async (info, tracked) => {
    const entry: Tracked = { info, index: new WordIndex(info.buffer) };
    open.set(info.id, entry);
    const subscription = await info.buffer.onDidChange((change) => entry.index.apply(change));
    await entry.index.build();
    tracked.onDidChange((now) => {
      entry.info = now;
    });
    tracked.onDidClose(async () => {
      open.delete(info.id);
      await subscription[Symbol.asyncDispose]();
    });
  });

  /** Whether typing alone is reason enough to offer words here. */
  async function offeredWhileTyping(request: CompletionRequest): Promise<boolean> {
    const language = request.languageId;
    if (language === null || !(await settings.get(AUTO, { language }))) return false;
    return [...request.prefix].length >= (await settings.get(MIN_LENGTH))!;
  }

  async function provideCompletions(request: CompletionRequest): Promise<CompletionResult> {
    if (!(await settings.get(ENABLED))) return { items: [] };
    // Incomplete, so a longer prefix asks again.
    if (request.trigger.kind === "typed" && !(await offeredWhileTyping(request))) {
      return { items: [], incomplete: true };
    }
    const current = open.get(request.document);
    if (current === undefined) return { items: [] };
    const sources = sourcesFor(current, open.values(), (await settings.get(SCOPE))!);
    for (const source of sources) await source.index.settled();

    // The word being typed counts once in its own document; unless it occurs
    // elsewhere too, it is not a candidate.
    const word = await current.info.buffer.wordAt(request.cursorByteOffset);
    const typed = word !== null && word.kind === "word"
      ? (await current.info.buffer.snapshot(word.range)).text
      : null;

    const items = candidates(
      sources.map(({ info, index }) => ({ title: info.title, words: index.words })),
      request.prefix,
      typed,
    );
    return { items, incomplete: false };
  }

  await completionContract.serve({ provideCompletions });
}
