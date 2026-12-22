// What a search's toggles and keys are called, shared by the popup and the
// results tab.
import { files, platform } from "knot";
import type { TextSearchFile, TextSearchResult } from "knot";

export const CASE = "case";
export const WORD = "word";
export const REGEX = "regex";

/** The search options the IDs of the toggles that are on stand for. */
export function searchOptions(toggled: readonly string[]) {
  return { caseSensitive: toggled.includes(CASE), wholeWord: toggled.includes(WORD), regex: toggled.includes(REGEX) };
}

/** Whether two lists of toggle IDs turn on the same toggles. */
export function sameToggles(a: readonly string[], b: readonly string[]) {
  return a.length === b.length && a.every((id) => b.includes(id));
}

/** All the results of a `files.searchText`, once it ends. */
export async function searchAll(...search: Parameters<typeof files.searchText>): Promise<TextSearchResult> {
  const found: TextSearchFile[] = [];
  let more = false;
  for await (const batch of files.searchText(...search)) {
    found.push(...batch.files);
    more = batch.more;
  }
  return { files: found, more };
}

/** A toggle's key as its tooltip shows it. */
export function shortcut(letter: string): string {
  return platform === "macos" ? `⌥⌘${letter.toUpperCase()}` : `Ctrl+Alt+${letter.toUpperCase()}`;
}

/** The key that opens the popup's search in a tab, as its footer shows it. */
export function openInTabKey(): string {
  return platform === "macos" ? "⌘↵" : "Ctrl+Enter";
}

/** Why a search failed, to show in its place, or null for a failure to rethrow. */
export function searchFailure(error: unknown): string | null {
  const host = error as { code?: string; details?: { message?: string } };
  if (host.code === "InvalidQuery") return host.details?.message ?? "Invalid regular expression";
  if (host.code === "InvalidGlob") return "Invalid file pattern";
  return null;
}
