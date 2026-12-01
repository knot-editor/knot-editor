// URI helpers shared by tree views over folders.

/** The URI without trailing slashes. */
export function trimmed(uri: string): string {
  return uri.replace(/\/+$/, "");
}

/** The directory URI holding `uri`. */
export function parentOf(uri: string): string {
  const base = trimmed(uri);
  return base.slice(0, base.lastIndexOf("/"));
}

/** The decoded last segment of a URI. */
export function nameOf(uri: string): string {
  const base = trimmed(uri);
  const name = base.slice(base.lastIndexOf("/") + 1);
  try {
    return decodeURIComponent(name);
  } catch {
    return name;
  }
}
