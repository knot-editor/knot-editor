declare module "knot" {
  /**
   * Arithmetic on resource URIs as text, in the normalized form that documents,
   * roots, and files have. No function touches a file or normalizes its
   * argument; a query and a fragment are dropped. Names and paths come back
   * decoded, and a malformed escape keeps its text.
   *
   * A root, `file:///` or a Windows drive as `file:///C:/`, ends with its
   * slash; every other URI these functions return has no trailing slash.
   */
  export const uris: {
    /** The URI without trailing slashes, except a root's own. */
    trim(uri: string): string;
    /** The URI of the directory holding `uri`, or null for a root. */
    parent(uri: string): string | null;
    /** The name of the last path segment; empty for `file:///`. */
    name(uri: string): string;
    /** The path to show a person, with `/` separators on every platform:
     * `/work/a b.txt`, or `C:/work/a b.txt` on a Windows drive. */
    path(uri: string): string;
    /** The URI of the path `names` below `directory`. Each name is one segment
     * and is encoded, a slash in it included; empty names are skipped, so
     * `...path.split("/")` joins a relative path. */
    join(directory: string, ...names: string[]): string;
    /** Whether `uri` is `root` or lies below it, comparing whole segments. */
    contains(root: string, uri: string): boolean;
    /** The path of `uri` below `root`, with `/` separators: empty for `root`
     * itself, null when `root` does not contain it. */
    relative(root: string, uri: string): string | null;
  };
}
