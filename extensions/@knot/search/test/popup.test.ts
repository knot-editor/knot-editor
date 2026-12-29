import assert from "node:assert/strict";
import { mock, test } from "node:test";
import type { PickerAnswer, PickerRow } from "knot";
import { TYPING_DELAY_MS } from "../src/options.js";
import { createPopup, POPUP_GROUP, POPUP_LIMIT, SEARCHING_DELAY_MS } from "../src/popup.js";
import { file, ROOT, searches, settle } from "./searches.js";

/** Collects what one query is answered with, as it arrives. */
function ask(popup: ReturnType<typeof createPopup>, query: string, toggled: string[] = [], roots = [ROOT]) {
  const answers: { rows: readonly PickerRow[]; footer?: string | null }[] = [];
  const done = (async () => {
    for await (const answer of popup.answers(roots, query, toggled, "⌘↵")) {
      answers.push(answer as Extract<PickerAnswer, { rows: readonly PickerRow[] }>);
    }
  })();
  const labels = () => answers.map((answer) => answer.rows.map((row) => row.label));
  return { answers, labels, done };
}

test("rows grow batch by batch, and the footer says when the search ends", async () => {
  const search = searches();
  const asked = ask(createPopup(search.searchText), "hit");
  await search.push(file("a", "hit a"));
  await search.push(file("b", "hit b"));
  await search.end();
  await asked.done;
  assert.deepEqual(asked.labels(), [["hit a"], ["hit a", "hit b"], ["hit a", "hit b"]]);
  assert.deepEqual(asked.answers.map((answer) => answer.footer?.split(" · ")[1]), [
    "Searching… 1 matching line",
    "Searching… 2 matching lines",
    "2 matching lines",
  ]);
});

test("a search without matches says so only at its end", async () => {
  const search = searches();
  const asked = ask(createPopup(search.searchText), "nowhere");
  await settle();
  assert.deepEqual(asked.labels(), []);
  await search.end();
  await asked.done;
  assert.deepEqual(asked.labels(), [["No matches"]]);
});

test("a search slow to find a match clears the rows and says it is searching", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  try {
    const search = searches();
    const asked = ask(createPopup(search.searchText), "hit");
    await settle();
    mock.timers.tick(SEARCHING_DELAY_MS - 1);
    await settle();
    assert.equal(asked.answers.length, 0);
    mock.timers.tick(1);
    await settle();
    assert.deepEqual(asked.labels(), [[]]);
    assert.match(asked.answers[0]!.footer ?? "", / · Searching…$/);
    await search.end();
    await asked.done;
  } finally {
    mock.timers.reset();
  }
});

test("typing searches only once it pauses, a flipped toggle at once, and a closed popup not at all", async () => {
  mock.timers.enable({ apis: ["setTimeout"] });
  try {
    const search = searches();
    const popup = createPopup(search.searchText);
    const opened = ask(popup, "m");
    await search.end();
    await opened.done;
    const early = ask(popup, "ma");
    mock.timers.tick(TYPING_DELAY_MS - 1);
    const late = ask(popup, "main");
    mock.timers.tick(1);
    await early.done;
    assert.deepEqual(search.calls.map((call) => call.query), ["m"]);
    mock.timers.tick(TYPING_DELAY_MS);
    await settle();
    assert.deepEqual(search.calls.map((call) => call.query), ["m", "main"]);
    await search.end();
    await late.done;

    const flipped = ask(popup, "main", ["case"]);
    await settle();
    assert.equal(search.calls.length, 3);
    await search.end();
    await flipped.done;

    const closed = ask(popup, "mai");
    popup.restart();
    mock.timers.tick(TYPING_DELAY_MS);
    await closed.done;
    assert.equal(search.calls.length, 3);
  } finally {
    mock.timers.reset();
  }
});

test("a query searches in the popup's group, capped, with the toggles' options", async () => {
  const search = searches();
  const popup = createPopup(search.searchText);
  const asked = ask(popup, "hit", ["case", "regex"]);
  await search.end();
  await asked.done;
  assert.deepEqual(search.calls[0]!.options, {
    caseSensitive: true, wholeWord: false, regex: true, limit: POPUP_LIMIT, group: POPUP_GROUP,
  });
  assert.deepEqual(popup.toggled(), ["case", "regex"]);
});

test("the listed results are those of the last search, marked unfinished while it runs", async () => {
  const search = searches();
  const popup = createPopup(search.searchText);
  const asked = ask(popup, "hit");
  await search.push(file("a", "hit a"));
  assert.equal(popup.listed("hit", [])?.more, true);
  assert.equal(popup.listed("other", []), null);
  assert.equal(popup.listed("hit", ["case"]), null);
  await search.end();
  await asked.done;
  assert.equal(popup.listed("hit", [])?.more, false);
});

test("an invalid regular expression lists its message", async () => {
  const search = searches();
  const asked = ask(createPopup(search.searchText), "(", ["regex"]);
  await search.fail({ code: "InvalidQuery", details: { message: "unclosed group" } });
  await asked.done;
  assert.equal(asked.answers[0]!.rows[0]!.disabled, true);
  assert.equal(asked.answers[0]!.rows[0]!.label, "unclosed group");
});

test("a window without roots says so, and an empty query offers a tab", async () => {
  const search = searches();
  const popup = createPopup(search.searchText);
  const rootless = ask(popup, "hit", [], []);
  await rootless.done;
  assert.deepEqual(rootless.labels(), [["Open a folder to search its files"]]);
  const empty = ask(popup, "");
  await empty.done;
  assert.deepEqual(empty.answers, [{ rows: [], footer: "⌘↵ Open a search tab" }]);
  assert.equal(search.calls.length, 0);
});
