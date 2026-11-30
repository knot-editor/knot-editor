import { settings } from "knot";

declare module "knot" {
  interface Settings {
    /** Offer the words of open documents as completions. */
    "words.enabled": boolean;
    /** Which open documents word completion reads: "current", "language", or "all". */
    "words.scope": string;
  }
}

export const ENABLED = "words.enabled";
export const SCOPE = "words.scope";

export async function defineSettings() {
  await settings.define({
    key: ENABLED,
    type: "boolean",
    default: true,
    description: "Offer the words of open documents as completions.",
  });
  await settings.define({
    key: SCOPE,
    type: "string",
    default: "language",
    description:
      'Which open documents word completion reads: "current" is the document being edited, "language" adds the open documents of the same language, and "all" adds every open document.',
  });
}
