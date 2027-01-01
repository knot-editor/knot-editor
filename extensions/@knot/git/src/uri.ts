// File URI arithmetic. URIs stay strings and are compared lexically, so a
// symlinked directory is never replaced by its real path, which would no
// longer match the document URIs and window roots the provider hands out.
import { uris } from "knot";

/** The URI of the directory `levels` segments above `uri`, or the root when it has fewer. */
export function ancestor(uri: string, levels: number): string {
  let result = uris.trim(uri);
  for (let level = 0; level < levels; level += 1) result = uris.parent(result) ?? result;
  return result;
}
