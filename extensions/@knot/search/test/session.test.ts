import assert from "node:assert/strict";
import { mock, test } from "node:test";
import { SEARCHING, TYPING_DELAY_MS } from "../src/options.js";
import { render } from "../src/results.js";
import { changeSearch, refresh, show, step, type Tab, typed } from "../src/session.js";
import { file, ROOT, searches, settle } from "./searches.js";

/** A tab whose editor, buffer, and bar only hold what is written to them. */
function open(query: string, highlighted: { line: number; uri: string } | null = null) {
  const search = searches();
  const view = { text: "", anchor: 0, caret: 0, title: "" };
  const tab: Tab = {
    searchText: search.searchText,
    showBar: async () => {},
    composite: { target: "" as unknown as Tab["composite"]["target"], update: async (next) => void (view.title = next.title!) },
    buffer: {
      setText: async (text) => void (view.text = text),
      snapshot: async () => ({ revision: 1 }) as Awaited<ReturnType<Tab["buffer"]["snapshot"]>>,
      lineAt: async () => 0,
      contributions: { replace: async () => {} },
    },
    editor: {
      selection: (async () => ({ anchor: view.anchor, caret: view.caret })) as Tab["editor"]["selection"],
      setSelection: async (selection) => void Object.assign(view, { anchor: selection.anchor, caret: selection.caret }),
    },
    roots: [ROOT],
    search: { query, toggled: [], files: "" },
    rendered: null,
    shown: null,
    arriving: {
      highlighted: highlighted === null ? null : { ...highlighted, document: null, start: 0, end: 3 },
      caret: 0,
    },
    message: null,
    group: "results:0",
    generation: 0,
    showing: Promise.resolve(),
    typing: undefined,
    closed: false,
  };
  const moveCaret = (caret: number) => Object.assign(view, { anchor: caret, caret });
  return { tab, view, search, moveCaret };
}

const HITS = ["a\n  1: hit a\n", "a\n  1: hit a\n\nb\n  1: hit b\n", "a\n  1: hit a\n\nb\n  1: hit b\n\nc\n  1: hit c\n"];
const FILES = ["a", "b", "c"].map((name) => file(name, `hit ${name}`));
const CARET = "a\n  1: ".length;

test("results grow batch by batch, with a running count, and the caret stays", async () => {
  const { tab, view, search, moveCaret } = open("hit");
  const running = refresh(tab);
  await settle();
  assert.equal(tab.message, SEARCHING);
  await search.push(FILES[0]!);
  assert.equal(view.text, HITS[0]);
  assert.equal(tab.message, `${SEARCHING} 1 match in 1 file`);
  assert.equal(view.caret, CARET);
  // A caret at the end of the text does not follow what is appended.
  moveCaret(HITS[0]!.length);
  await search.push(FILES[1]!);
  assert.equal(view.text, HITS[1]);
  assert.equal(tab.message, `${SEARCHING} 2 matches in 2 files`);
  assert.equal(view.caret, HITS[0]!.length);
  await search.push(FILES[2]!);
  await search.end();
  await running;
  assert.equal(view.text, HITS[2]);
  assert.equal(tab.message, "3 matches in 3 files");
  assert.equal(view.caret, HITS[0]!.length);
});

test("the highlighted match is selected once its batch arrives, unless the caret moved", async () => {
  const second = `${HITS[0]}\nb\n  1: `.length;
  for (const moved of [false, true]) {
    const { tab, view, search, moveCaret } = open("hit", { uri: `${ROOT}/b`, line: 0 });
    const running = refresh(tab);
    await settle();
    await search.push(FILES[0]!);
    assert.equal(view.caret, CARET);
    if (moved) moveCaret(2);
    await search.push(FILES[1]!);
    assert.equal(view.caret, moved ? 2 : second);
    await search.end();
    await running;
    assert.equal(view.caret, moved ? 2 : second);
  }
});

test("results already listed stay shown while the tab searches on", async () => {
  const { tab, view, search } = open("hit");
  const known = render({ files: [FILES[0]!], more: true }, false);
  tab.showing = show(tab, tab.search, known, SEARCHING);
  await tab.showing;
  const running = refresh(tab);
  await settle();
  assert.equal(view.text, HITS[0]);
  assert.equal(tab.message, SEARCHING);
  await search.push(FILES[0]!);
  assert.equal(view.text, HITS[0]);
  await search.push(FILES[1]!);
  await search.end();
  await running;
  assert.equal(view.text, HITS[1]);
  assert.equal(tab.message, "2 matches in 2 files");
});

/** A tab that has shown the results of a finished search for `query`. */
async function searched(query: string, ...found: ReturnType<typeof file>[]) {
  const opened = open(query);
  const running = refresh(opened.tab);
  await settle();
  for (const batch of found) await opened.search.push(batch);
  await opened.search.end();
  await running;
  return opened;
}

test("a changed search keeps the old results until its first batch", async () => {
  const { tab, view, search } = await searched("main", file("old", "main"));
  const before = view.text;
  changeSearch(tab, { ...tab.search, query: "hit" });
  const running = refresh(tab);
  await settle();
  assert.equal(view.text, before);
  assert.equal(tab.message, SEARCHING);
  await search.push(FILES[0]!);
  assert.equal(view.text, HITS[0]);
  assert.equal(view.title, "Find: hit");
  await search.end();
  await running;
});

test("a changed search without matches clears the old results at its end", async () => {
  const { tab, view, search } = await searched("main", file("old", "main"));
  changeSearch(tab, { ...tab.search, query: "nowhere" });
  const running = refresh(tab);
  await settle();
  await search.end();
  await running;
  assert.equal(view.text, "");
  assert.equal(tab.message, "No matches");
});

test("Refresh never shows fewer lines until it ends", async () => {
  const { tab, view, search } = await searched("hit", ...FILES);
  const running = refresh(tab);
  await settle();
  for (const [index, count] of ["1 match in 1 file", "2 matches in 2 files", "3 matches in 3 files"].entries()) {
    await search.push(FILES[index]!);
    assert.equal(view.text, HITS[2]);
    assert.equal(tab.message, `${SEARCHING} ${count}`);
  }
  await search.push(file("d", "hit d"));
  assert.equal(view.text, `${HITS[2]}\nd\n  1: hit d\n`);
  await search.end();
  await running;
  // At the end, fewer lines replace more.
  const again = refresh(tab);
  await settle();
  await search.push(FILES[0]!);
  await search.end();
  await again;
  assert.equal(view.text, HITS[0]);
});

test("a search replaced midway shows only the later one's results", async () => {
  const { tab, view, search } = open("hit");
  const first = refresh(tab);
  await settle();
  await search.push(FILES[0]!);
  changeSearch(tab, { ...tab.search, query: "Run" });
  const second = refresh(tab);
  await settle();
  await search.push(FILES[1]!, false, 0);
  await search.end(0);
  await first;
  assert.equal(view.text, HITS[0]);
  await search.push(file("README.md", "Run main."));
  await search.end();
  await second;
  assert.equal(view.text, "README.md\n  1: Run main.\n");
  assert.equal(tab.message, "1 match in 1 file");
});

test("a tab closed midway ends its search quietly", async () => {
  const { tab, view, search } = open("hit");
  const running = refresh(tab);
  await settle();
  await search.push(FILES[0]!);
  tab.closed = true;
  await search.push(FILES[1]!);
  await running;
  assert.equal(view.text, HITS[0]);
});

test("an error after some batches keeps what was found and says so", async () => {
  const { tab, view, search } = open("hit");
  const running = assert.rejects(refresh(tab), { code: "ProviderFailure" });
  await settle();
  await search.push(FILES[0]!);
  await search.fail({ code: "ProviderFailure" });
  await running;
  assert.equal(view.text, HITS[0]);
  assert.equal(tab.message, "Search failed");
});

test("typing in the bar searches once, when it pauses, and a refresh meanwhile searches at once", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  try {
    const { tab, search } = open("main");
    for (const query of ["M", "Ma", "Mai"]) {
      typed(tab, query, "");
      mock.timers.tick(TYPING_DELAY_MS - 1);
    }
    assert.equal(search.calls.length, 0);
    mock.timers.tick(1);
    await settle();
    assert.deepEqual(search.calls.map((call) => call.query), ["Mai"]);
    await search.end();

    typed(tab, "Main", "");
    void refresh(tab);
    await settle();
    await search.end();
    mock.timers.tick(TYPING_DELAY_MS);
    await settle();
    assert.equal(search.calls.length, 2);
  } finally {
    mock.timers.reset();
  }
});

test("a tab searches in its own group, with the files field as globs", async () => {
  const { tab, search } = open("main");
  tab.search = { query: "main", toggled: ["word"], files: "*.rs, !tests" };
  const running = refresh(tab);
  await settle();
  await search.end();
  await running;
  const { group, include, exclude, wholeWord } = search.calls[0]!.options;
  assert.deepEqual([group, include, exclude, wholeWord], ["results:0", ["*.rs"], ["tests"], true]);
});

test("stepping while the last results arrive keeps the caret on the match stepped to", async () => {
  for (const during of ["contributions", "placing"]) {
    const { tab, view, search } = open("hit");
    const running = refresh(tab);
    await settle();
    await search.push(FILES[0]!);
    await search.push(FILES[1]!);
    assert.equal(view.caret, CARET);
    tab.buffer.lineAt = async () => 1;
    const { selection } = tab.editor;
    let stepped = false;
    const stepOnce = async () => {
      if (stepped) return;
      stepped = true;
      await step(tab, true);
    };
    tab.buffer.contributions.replace = async () => {
      if (during === "contributions") return stepOnce();
      // The next read of the caret is the one that places it.
      tab.editor.selection = (async () => {
        await stepOnce();
        return selection();
      }) as typeof selection;
    };
    await search.end();
    await running;
    assert.ok(stepped);
    assert.equal(view.caret, `${HITS[0]}\nb\n  1: `.length, during);
  }
});
