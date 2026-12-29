import type { Buffer, BufferChange, CompletionItem } from "knot";

/** The shortest word offered. */
export const MIN_LENGTH = 3;

const WORD = /[\p{L}\p{N}_]+/gu;

/** The words of one line that are long enough to offer. */
export function wordsOf(line: string): string[] {
  const found: string[] = [];
  for (const [word] of line.matchAll(WORD)) {
    if ([...word].length >= MIN_LENGTH) found.push(word);
  }
  return found;
}

/** The UTF-8 length of a text. */
function byteLength(text: string): number {
  let length = 0;
  for (const character of text) {
    const code = character.codePointAt(0)!;
    length += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
  }
  return length;
}

/** Lines read per call while building an index. */
const CHUNK = 2000;

/**
 * The words of one buffer: each line's words and how often each word occurs.
 * A change rescans only the lines its edits touch.
 */
export class WordIndex {
  private lines: string[][] = [];
  private counts = new Map<string, number>();
  /** The revision `lines` describes; changes at or before it are skipped. */
  private revision = -1;
  private queue: Promise<void> = Promise.resolve();

  constructor(private readonly buffer: Buffer) {}

  /** Reads the whole buffer. Call once, before `apply`. */
  build(): Promise<void> {
    return this.enqueue(() => this.rebuild());
  }

  /** Brings the index up to a committed change, rescanning the changed lines.
   * A buffer already past the change is read whole instead, since its line
   * numbers no longer match the change's edits. */
  apply(change: BufferChange): Promise<void> {
    return this.enqueue(async () => {
      if (change.revision <= this.revision || change.edits.length === 0) return;
      const { buffer } = change;
      // Text before the first edit and after the last keeps its lines, so the
      // old lines to replace run from the first edit's line to the last one's,
      // shifted by how many lines the change added.
      let shift = 0;
      let firstNew = -1;
      let lastNewEnd = 0;
      for (const edit of change.edits) {
        const start = edit.range.startByteOffset + shift;
        shift += byteLength(edit.text) - (edit.range.endByteOffset - edit.range.startByteOffset);
        if (firstNew < 0) firstNew = start;
        lastNewEnd = start + byteLength(edit.text);
      }
      if (await this.currentRevision(buffer) !== change.revision) return this.rebuild();
      const first = await buffer.lineAt(firstNew);
      const lastNew = await buffer.lineAt(lastNewEnd);
      const count = await buffer.lineCount();
      const fresh: string[][] = [];
      for (const line of await buffer.lines(first, lastNew)) fresh.push(wordsOf(line.text));
      if (await this.currentRevision(buffer) !== change.revision) return this.rebuild();
      const lastOld = lastNew - (count - this.lines.length);
      for (const words of this.lines.slice(first, lastOld + 1)) this.add(words, -1);
      for (const words of fresh) this.add(words, 1);
      this.lines.splice(first, lastOld - first + 1, ...fresh);
      this.revision = change.revision;
    });
  }

  /** Every word with how many times it occurs. */
  get words(): ReadonlyMap<string, number> {
    return this.counts;
  }

  /** Resolves once the queued work is done. */
  settled(): Promise<void> {
    return this.queue;
  }

  private async currentRevision(buffer: Buffer) {
    return (await buffer.snapshot({ startByteOffset: 0, endByteOffset: 0 })).revision;
  }

  /** Reads every line, again if the buffer changed meanwhile. */
  private async rebuild() {
    for (;;) {
      const before = await this.currentRevision(this.buffer);
      const count = await this.buffer.lineCount();
      const lines: string[][] = [];
      for (let first = 0; first < count; first += CHUNK) {
        const last = Math.min(first + CHUNK, count) - 1;
        for (const line of await this.buffer.lines(first, last)) lines.push(wordsOf(line.text));
      }
      if (await this.currentRevision(this.buffer) !== before) continue;
      this.counts.clear();
      this.lines = lines;
      for (const words of lines) this.add(words, 1);
      this.revision = before;
      return;
    }
  }

  private enqueue(work: () => Promise<void>): Promise<void> {
    this.queue = this.queue.then(work, work);
    return this.queue;
  }

  private add(words: readonly string[], by: 1 | -1) {
    for (const word of words) {
      const next = (this.counts.get(word) ?? 0) + by;
      if (next <= 0) this.counts.delete(word);
      else this.counts.set(word, next);
    }
  }
}

/** The words of one document, and the title that names it beside them. */
export type WordSource = { readonly title: string; readonly words: ReadonlyMap<string, number> };

/** Most candidates one answer carries; the editor filters them as the user types. */
export const LIMIT = 500;

/** Which of the other documents' words are offered beside the current one's. */
export function sourcesFor<T extends { readonly info: { readonly language: string | null } }>(
  current: T,
  open: Iterable<T>,
  scope: string,
): T[] {
  const sources = [current];
  if (scope === "current") return sources;
  for (const entry of open) {
    if (entry !== current && (scope === "all" || entry.info.language === current.info.language)) sources.push(entry);
  }
  return sources;
}

/** The words that start with the prefix's first character, ignoring case, those
 * of the first source first and without a detail. `typed` is the word at the
 * cursor: unless it occurs elsewhere too, it is not a candidate. */
export function candidates(sources: readonly WordSource[], prefix: string, typed: string | null): CompletionItem[] {
  const first = prefix.slice(0, [...prefix][0]?.length ?? 0).toLowerCase();
  const seen = new Set<string>();
  const items: CompletionItem[] = [];
  for (const [at, source] of sources.entries()) {
    for (const [text, count] of source.words) {
      if (items.length >= LIMIT) return items;
      if (seen.has(text) || (first !== "" && !text.toLowerCase().startsWith(first))) continue;
      if (at === 0 && text === typed && count < 2) continue;
      seen.add(text);
      items.push(
        at === 0
          ? { label: text, insertText: text, kind: "word" }
          : { label: text, insertText: text, kind: "word", detail: source.title },
      );
    }
  }
  return items;
}
