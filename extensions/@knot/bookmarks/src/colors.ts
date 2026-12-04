import { themes } from "knot";

export const MARKER_COLOR = "bookmark.marker";

export async function defineColors() {
  await themes.defineColor({
    key: MARKER_COLOR,
    description: "The dot of a bookmark in the gutter.",
    defaults: { dark: "#4aa3df", light: "#1e88c9" },
  });
}
