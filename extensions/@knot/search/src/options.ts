// What a search's toggles and keys are called, shared by the popup and the
// results tab.
import { platform } from "knot";

export const CASE = "case";
export const WORD = "word";
export const REGEX = "regex";

/** The search options the IDs of the toggles that are on stand for. */
export function searchOptions(toggled: readonly string[]) {
  return { caseSensitive: toggled.includes(CASE), wholeWord: toggled.includes(WORD), regex: toggled.includes(REGEX) };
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
