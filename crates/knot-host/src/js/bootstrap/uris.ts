/** A URI's text up to its path, and the path, without a query or fragment. */
function splitUri(uri: string): { origin: string; path: string } {
  const [, origin, path] = uri.match(/^((?:[a-z][a-z0-9+.-]*:)?(?:\/\/[^/?#]*)?)([^?#]*)/i)!;
  return { origin: origin!, path: path! };
}

/** The path without trailing slashes, empty at a root. */
const barePath = (path: string) => path.replace(/\/+$/, "");

/** Whether a bare path is the root of a filesystem or of a Windows drive. */
const isRootPath = (bare: string) => bare === "" || /^\/[a-z]:$/i.test(bare);

/** Joins an origin and a bare path: a root ends with its slash. */
const uriOf = (origin: string, bare: string) => `${origin}${bare}${isRootPath(bare) ? "/" : ""}`;

/** Decodes each run of escapes that is valid UTF-8 and keeps the others. */
function decodeEscapes(text: string): string {
  return text.replace(/(?:%[0-9a-f]{2})+/gi, (run) => {
    try {
      return decodeURIComponent(run);
    } catch {
      return run;
    }
  });
}

/** Encodes a path segment as the host does, which leaves more punctuation than `encodeURIComponent`. */
const encodeSegment = (name: string) =>
  encodeURIComponent(name).replace(/%(?:24|26|2B|2C|3A|3B|3D|40|5B|5D|7C)/g, decodeURIComponent);

/** The bare path of `uri` below that of `root`, still encoded, or null when it is not at or under it. */
function encodedBelow(root: string, uri: string): string | null {
  const [base, target] = [splitUri(root), splitUri(uri)];
  const [from, to] = [barePath(base.path), barePath(target.path)];
  if (base.origin !== target.origin) return null;
  if (to === from) return "";
  return to.startsWith(`${from}/`) ? to.slice(from.length + 1) : null;
}

export const uris = Object.freeze({
  trim(uri: string): string {
    const { origin, path } = splitUri(uri);
    return uriOf(origin, barePath(path));
  },
  parent(uri: string): string | null {
    const { origin, path } = splitUri(uri);
    const bare = barePath(path);
    const cut = bare.lastIndexOf("/");
    return isRootPath(bare) || cut < 0 ? null : uriOf(origin, barePath(bare.slice(0, cut)));
  },
  name(uri: string): string {
    const bare = barePath(splitUri(uri).path);
    return decodeEscapes(bare.slice(bare.lastIndexOf("/") + 1));
  },
  path(uri: string): string {
    const { path } = splitUri(uri);
    const bare = barePath(path);
    return decodeEscapes(uriOf("", bare)).replace(/^\/(?=[a-z]:\/)/i, "");
  },
  join(base: string, path: string): string {
    const { origin, path: start } = splitUri(base);
    const names = path.split("/").filter((name) => name !== "");
    return uriOf(origin, [barePath(start), ...names.map(encodeSegment)].join("/"));
  },
  contains(root: string, uri: string): boolean {
    return encodedBelow(root, uri) !== null;
  },
  relative(root: string, uri: string): string | null {
    const below = encodedBelow(root, uri);
    return below === null ? null : decodeEscapes(below);
  },
});
