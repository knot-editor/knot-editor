// Selected rows where a folder and something inside it may both be selected.
import { uris } from "knot";

/** The `items` whose URI is not inside another item's folder, in order. Of
 * several items with the same URI, the first stays. */
export function withoutNested<T>(items: readonly T[], uriOf: (item: T) => string): T[] {
  return items.filter((item, index) =>
    !items.some((other, at) =>
      at !== index
      && uris.contains(uriOf(other), uriOf(item))
      && (at < index || !uris.contains(uriOf(item), uriOf(other)))));
}
