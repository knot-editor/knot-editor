// Pickers, inputs, and confirmations, settled by scripted answers.
import type * as Knot from "knot";
import { run } from "./commands.js";
import { state, type Answers, type KnotApi, type Prompt } from "./state.js";

/** Queues the result of the next prompt of this kind. */
export function answer<K extends keyof Answers>(kind: K, result: Answers[K]) {
  const queued = state.answers.get(kind) ?? [];
  queued.push(result);
  state.answers.set(kind, queued);
}

/** Highlights the next picker reports to its `onHighlight`, in order,
 * before it settles with its scripted answer. */
export function highlight(...ids: (string | null)[]) {
  state.pickerHighlights.push(...ids);
}

/** Rows with a `command` the next picker accepts, in order, by their ID among
 * the rows it last showed, before it settles with its scripted answer. */
export function acceptCommandRow(...ids: string[]) {
  state.pickerCommandRows.push(...ids);
}

/** Queries the next picker with `onQuery` reports after the empty one, in
 * order, before it settles with its scripted answer. */
export function query(...queries: string[]) {
  state.pickerQueries.push(...queries.map((query) => ({ query })));
}

/** Tabs the next picker with `tabs` and `onQuery` switches to after the
 * empty query, in order, interleaved with `query`; each asks again with the
 * typed text. */
export function selectTab(...ids: string[]) {
  state.pickerQueries.push(...ids.map((tab) => ({ tab })));
}

/** The rows of each `onQuery` answer, in order; an async iterable gives
 * several to one call. */
export function pickerRows(): readonly (readonly Knot.PickerRow[])[] {
  return state.pickerRows;
}

/** The active tab after each `onQuery` answer, in order: the tab asked for,
 * or the one the answer switched to. */
export function pickerTabs(): readonly (string | null)[] {
  return state.pickerTabs;
}

/** Values the next input reports to its `onChange` after its initial value,
 * in order, before it settles with its scripted answer. */
export function type(...values: string[]) {
  state.inputValues.push(...values);
}

/** The message each `onChange` call returned, in order; null when it
 * returned nothing. */
export function inputMessages(): readonly (string | null)[] {
  return state.inputMessages;
}

/** The completions each `onChange` call returned, in order; empty when it
 * returned none. */
export function inputFeedback(): readonly (readonly Knot.InputCompletion[])[] {
  return state.inputFeedback;
}

/** Settles an inline edit with its scripted answer, after validating the
 * initial value and each `type`d one. */
export async function editTree(kind: "editLabel" | "editNewItem", id: string, options: Knot.TreeNewItemOptions = {}) {
  const result = prompt(kind, { id, ...options });
  const values = [options.value ?? "", ...state.inputValues];
  state.inputValues = [];
  if (options.validate !== undefined) {
    for (const value of values) state.inputMessages.push((await options.validate(value)) ?? null);
  }
  return result;
}

export function prompt<K extends keyof Answers>(kind: K, options: unknown): Answers[K] {
  state.prompts.push({ kind, options });
  const result = state.answers.get(kind)?.shift();
  if (result === undefined) throw new Error(`no scripted answer for ${kind}`);
  return result as Answers[K];
}

export function prompts(): readonly Prompt[] {
  return state.prompts;
}

/** What this file fakes of `workbench`. */
export const transientWorkbench = {
  showPicker: async (options) => {
    const answered = prompt("showPicker", options);
    const result = (answered.kind === "dismissed" ? answered : { ...answered, path: answered.path ?? [] }) as Knot.PickerResult;
    const highlights = state.pickerHighlights;
    state.pickerHighlights = [];
    const accepted = state.pickerCommandRows;
    state.pickerCommandRows = [];
    const asks = state.pickerQueries;
    state.pickerQueries = [];
    if (options.onQuery !== undefined) {
      const onQuery = options.onQuery;
      let text = "";
      let tab = options.initialTab ?? options.tabs?.[0]?.id ?? null;
      const toggled = Object.freeze((options.toggles ?? []).filter((toggle) => toggle.toggled === true).map((toggle) => toggle.id));
      // Reads the answers to one query.
      const ask = async () => {
        const answered = await onQuery(text, tab, toggled);
        if (!(Symbol.asyncIterator in answered)) {
          take(answered);
          return;
        }
        let any = false;
        for await (const answer of answered) {
          any = true;
          if (take(answer)) return;
        }
        if (!any) take([]);
      };
      // Records an answer and tells whether it switched the tab.
      const take = (answer: readonly Knot.PickerRow[] | Knot.PickerAnswer) => {
        const rows = "rows" in answer ? answer.rows : answer;
        state.pickerRows.push(rows);
        const named = "rows" in answer ? answer.tab : null;
        const switched = named != null && named !== tab && options.tabs?.some((candidate) => candidate.id === named) === true;
        if (switched) tab = named;
        state.pickerTabs.push(tab);
        return switched;
      };
      await ask();
      for (const next of asks) {
        if ("query" in next) text = next.query;
        else tab = next.tab;
        await ask();
      }
    }
    if (options.onHighlight !== undefined) {
      for (const id of highlights) await options.onHighlight(id, []);
    }
    const shown = options.onQuery === undefined ? options.items : state.pickerRows.at(-1);
    for (const id of accepted) {
      const command = shown?.find((row) => row.id === id)?.command;
      if (command == null) throw new Error(`no picker row ${id} with a command`);
      await options.onCommand?.(id, []);
      await run(command, options.target === undefined ? {} : { window: options.target });
    }
    return result;
  },
  showInput: async (options) => {
    const result = prompt("showInput", options);
    const values = [options.value ?? "", ...state.inputValues];
    state.inputValues = [];
    if (options.onChange !== undefined) {
      for (const value of values) {
        const result = await options.onChange(value);
        const feedback = typeof result === "string" ? { message: result } : (result ?? {});
        state.inputMessages.push(feedback.message ?? null);
        state.inputFeedback.push(feedback.items ?? []);
      }
    }
    return result;
  },
  showConfirmation: async (options) => prompt("showConfirmation", options),
} satisfies Partial<KnotApi["workbench"]>;
