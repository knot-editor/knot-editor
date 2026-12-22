// Words: offers the words of the current document and of other open
// documents as completions. Each open document keeps a word index that its
// changes update line by line, so a request reads memory, not text.
import { completionContract, documents, settings } from "knot";
import type { CompletionItem, CompletionRequest, CompletionResult, DocumentInfo } from "knot";
import { WordIndex } from "./index.js";
import { AUTO, ENABLED, MIN_LENGTH, SCOPE, defineSettings } from "./settings.js";

/** Most candidates one answer carries; the editor filters them as the user types. */
const LIMIT = 500;

type Tracked = { info: DocumentInfo; index: WordIndex };

/** Whether a word starts with the prefix's first character, ignoring case. */
const starts = (word: string, first: string) => first === "" || word.toLowerCase().startsWith(first);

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
    const scope = await settings.get(SCOPE);
    const language = current.info.language;
    const sources = [current];
    if (scope !== "current") {
      for (const entry of open.values()) {
        if (entry !== current && (scope === "all" || entry.info.language === language)) sources.push(entry);
      }
    }
    for (const source of sources) await source.index.settled();

    // The word being typed counts once in its own document; unless it occurs
    // elsewhere too, it is not a candidate.
    const word = await current.info.buffer.wordAt(request.cursorByteOffset);
    const typed = word !== null && word.kind === "word"
      ? (await current.info.buffer.snapshot(word.range)).text
      : null;

    const first = request.prefix.slice(0, [...request.prefix][0]?.length ?? 0).toLowerCase();
    const seen = new Set<string>();
    const items: CompletionItem[] = [];
    for (const source of sources) {
      for (const [text, count] of source.index.words) {
        if (items.length >= LIMIT) break;
        if (seen.has(text) || !starts(text, first)) continue;
        if (source === current && text === typed && count < 2) continue;
        seen.add(text);
        items.push(
          source === current
            ? { label: text, insertText: text, kind: "word" }
            : { label: text, insertText: text, kind: "word", detail: source.info.title },
        );
      }
    }
    return { items, incomplete: false };
  }

  await completionContract.serve({ provideCompletions });
}
