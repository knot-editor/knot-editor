import type { files, TextSearchFile, TextSearchOptions, TextSearchResult } from "knot";

export const ROOT = "file:///work/app";

/** A file with a line per text, each matching at its first three bytes. */
export function file(path: string, ...texts: string[]): TextSearchFile {
  return {
    uri: `${ROOT}/${path}`,
    document: null,
    directory: ROOT,
    path,
    lines: texts.map((text, line) => ({ line, text, ranges: [[0, 3]] })),
  };
}

/** Lets released work reach what reads it. */
export const settle = () => new Promise((resolve) => setImmediate(resolve));

type Call = { query: string; options: TextSearchOptions };
type Feed = { batch: TextSearchResult } | { done: true } | { error: unknown };

/** A `searchText` whose batches the test hands out. `push`, `end`, and `fail`
 * feed the search asked for last, or the one at `at`. */
export function searches() {
  const calls: Call[] = [];
  const queues: { feeds: Feed[]; wake: () => void }[] = [];
  const searchText = ((_roots: unknown, query: string, options: TextSearchOptions = {}) => {
    const queue = { feeds: [] as Feed[], wake: () => {} };
    calls.push({ query, options });
    queues.push(queue);
    return (async function* () {
      for (;;) {
        while (queue.feeds.length === 0) await new Promise<void>((resolve) => (queue.wake = resolve));
        const feed = queue.feeds.shift()!;
        if ("error" in feed) throw feed.error;
        if ("done" in feed) return;
        yield feed.batch;
      }
    })();
  }) as unknown as typeof files.searchText;
  const feed = async (next: Feed, at = queues.length - 1) => {
    queues[at]!.feeds.push(next);
    queues[at]!.wake();
    await settle();
  };
  return {
    searchText,
    calls,
    push: (found: TextSearchFile, more = false, at?: number) => feed({ batch: { files: [found], more } }, at),
    end: (at?: number) => feed({ done: true }, at),
    fail: (error: unknown, at?: number) => feed({ error }, at),
  };
}
