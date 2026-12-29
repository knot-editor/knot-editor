// How the keys of the search's toggles and tab are shown on this platform.
import { platform } from "knot";

/** A toggle's key as its tooltip shows it. */
export function shortcut(letter: string): string {
  return platform === "macos" ? `⌥⌘${letter.toUpperCase()}` : `Ctrl+Alt+${letter.toUpperCase()}`;
}

/** The key that opens the popup's search in a tab, as its footer shows it. */
export function openInTabKey(): string {
  return platform === "macos" ? "⌘↵" : "Ctrl+Enter";
}
