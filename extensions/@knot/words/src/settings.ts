import { settings } from "knot";

declare module "knot" {
  interface Settings {
    /** Offer the words of open documents as completions. */
    "words.enabled": boolean;
    /** Whether typing a word offers words; scoped by language. */
    "words.auto": boolean;
    /** Characters to type before typing offers words. */
    "words.minLength": number;
    /** Which open documents word completion reads: "current", "language", or "all". */
    "words.scope": string;
  }
}

export const ENABLED = "words.enabled";
export const SCOPE = "words.scope";
export const AUTO = "words.auto";
export const MIN_LENGTH = "words.minLength";

export async function defineSettings() {
  await settings.define({
    key: ENABLED,
    type: "boolean",
    default: true,
    description: "Offer the words of open documents as completions.",
  });
  await settings.define({
    key: AUTO,
    type: "boolean",
    default: true,
    description: "Offer words while typing, except in plain text; Show Completions always does. Off in Markdown.",
  });
  await settings.set(AUTO, false, { language: "markdown" });
  await settings.define({
    key: MIN_LENGTH,
    type: "integer",
    default: 3,
    description: "Characters of a word to type before typing offers words.",
  });
  await settings.define({
    key: SCOPE,
    type: "string",
    default: "language",
    description:
      'Which open documents word completion reads: "current" is the document being edited, "language" adds the open documents of the same language, and "all" adds every open document.',
  });
}
