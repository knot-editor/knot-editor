declare module "knot" {
  export type FileKind = "file" | "directory";
  export interface FileEntry {
    readonly uri: string;
    /** The entry's name within its directory. */
    readonly name: string;
    readonly kind: FileKind;
    /** Whether the ignore policy ignores the entry: `.gitignore` and friends,
     * or a `files.ignored` pattern, or a directory above it that is ignored.
     * Explorers dim ignored entries; searches skip them. */
    readonly ignored: boolean;
  }
  /** A file `files.search` matched. */
  export interface FileSearchHit {
    readonly uri: string;
    /** The searched directory the file was found in, as normalized. */
    readonly directory: string;
    /** The path below `directory`, with `/` separators. */
    readonly path: string;
    /** The last segment of `path`. */
    readonly name: string;
    /** UTF-16 ranges of `path` that matched, sorted and disjoint. */
    readonly ranges: readonly (readonly [start: number, end: number])[];
  }
  export interface FileSearchResult {
    /** The best matches, best first. */
    readonly results: readonly FileSearchHit[];
    /** Whether more files matched than `results` holds. */
    readonly more: boolean;
  }
  /** How `files.searchText` matches and which files it reads. */
  export interface TextSearchOptions {
    /** Compare characters exactly; otherwise by their simple case fold. */
    readonly caseSensitive?: boolean;
    /** Accept a match only at word boundaries, by the editor's word classes. */
    readonly wholeWord?: boolean;
    /** Read the query as a Rust `regex` pattern; `^` and `$` match at line
     * boundaries, and a pattern that needs a line break is invalid. */
    readonly regex?: boolean;
    /** Search only files whose path below the searched directory, or one of
     * its directories, matches one of these globs; every file when empty. A
     * glob without a slash matches at any depth, as in a gitignore. */
    readonly include?: readonly string[];
    /** Skip files whose path below the searched directory, or one of its
     * directories, matches one of these globs. */
    readonly exclude?: readonly string[];
    /** The most lines to find; 1000 by default, at most 100000. */
    readonly limit?: number;
    /** Names a series of searches, such as the ones a field's changing text
     * asks for. Starting a search in a group cancels the one the group still
     * runs, whose waiting or next read rejects with Cancelled. */
    readonly group?: string;
  }
  /** One line `files.searchText` matched. */
  export interface TextSearchLine {
    /** The zero-based line number. */
    readonly line: number;
    /** The line without its terminator, invalid UTF-8 replaced, and cut to
     * 4096 bytes: a match that does not start in what is kept is not
     * reported, and a line with no such match is left out. */
    readonly text: string;
    /** UTF-16 ranges of `text` that matched, sorted and disjoint. */
    readonly ranges: readonly (readonly [start: number, end: number])[];
  }
  /** The matching lines of one file, in line order. */
  export interface TextSearchFile {
    /** The file's resource; null for an open document that has none. */
    readonly uri: string | null;
    /** The identity of an open document that has no file, such as an untitled
     * one, otherwise null. Such documents are searched, ahead of the files,
     * only when `include` is empty, and by their text as edited. */
    readonly document: DocumentId | null;
    /** The searched directory the file was found in, as normalized; null for
     * a document without a file. */
    readonly directory: string | null;
    /** The path below `directory`, with `/` separators; the title of a
     * document without a file. */
    readonly path: string;
    readonly lines: readonly TextSearchLine[];
  }
  /** A batch of the results of `files.searchText`. */
  export interface TextSearchResult {
    /** The next files with matching lines, by directory and then by path. */
    readonly files: readonly TextSearchFile[];
    /** Whether more lines matched than the limit let through. True only on the
     * last batch, which may then have no files. */
    readonly more: boolean;
  }
  export interface FileStat {
    readonly kind: FileKind;
    /** Opaque text that changes when the file is written or replaced, to
     * compare with an earlier `stat` of the same URI; null for a directory. */
    readonly version: string | null;
  }
  /** Reads, lists, stats, and changes stored resources through the registered resource
   * providers. Any URI with a registered provider is readable, independently of
   * workspace roots. These operations see only what is stored: an open
   * document's unsaved edits are ignored. `list`, `search`, and `isIgnored`
   * under an open workspace root answer from an in-memory index that follows
   * disk changes after the file watch's coalescing delay (about 100 ms); the
   * answers are otherwise the same as reading the disk. */
  export const files: Readonly<{
    /** Reads the stored file and decodes it as UTF-8, dropping a leading byte
     * order mark. It never reads an open document's buffer, so unsaved edits are
     * not visible; use `documents` and `Buffer.snapshot` for live text.
     * @throws HostError with InvalidUri, ResourceNotFound, ResourceWrongKind for
     * a directory, InvalidUtf8, or ProviderFailure. */
    readText(uri: string): Promise<string>;
    /** Lists exactly one directory, in unspecified order. Callers sort and
     * filter. Entries the `files.hidden` setting names (`.git`, `.DS_Store`, ...)
     * are omitted, and entries the repository ignore files or `files.ignored`
     * match are returned with `ignored` set. Entries a listing cannot represent
     * (broken symlinks, special files, and names that are not UTF-8) are skipped.
     * @throws HostError with InvalidUri, ResourceNotFound, ResourceWrongKind for
     * a file, or ProviderFailure. */
    list(uri: string): Promise<readonly FileEntry[]>;
    /** Matches `query` against the paths of the files below a directory, or
     * below each of a list of directories, at any depth, and resolves the best
     * `options.limit` (default 100, at most 1000) with whether others matched
     * too. Several directories are ranked as one search, so a strong match in a
     * later one outranks a weak match in an earlier one. Matching uses the editor's shared
     * matcher and the `completion.styles` setting. A file whose name matches
     * ranks above one that matches only through its directories; within each
     * group the matcher's order applies, then the order of the directories,
     * then path order. A query of only
     * whitespace matches every file, so the first files in path order come
     * back. Hidden and ignored files are left out, symlinked directories are
     * not followed, and directories that cannot be read are skipped. Searching
     * an ignored or hidden directory resolves empty.
     * @throws TypeError for a limit that is not a positive integer; HostError
     * with InvalidUri, ResourceNotFound, ResourceWrongKind for a file, or
     * ProviderFailure. */
    search(
      uri: string | readonly string[],
      query: string,
      options?: { readonly limit?: number },
    ): Promise<FileSearchResult>;
    /** Searches the text of the files below a directory, or below each of a
     * list of directories in order, and yields the matching lines in batches
     * while it runs, up to `options.limit`. The search starts on the first
     * read, serves one reader, and stops when the reader leaves its loop. A
     * search without matches yields nothing. Results found while the reader is
     * busy join its next batch. Files are the ones `search` would consider: hidden and
     * ignored files are left out. Binary files and files that cannot be read
     * are skipped, and no match spans lines. Files come in path order, where
     * paths compare segment by segment, and a result the limit cuts short
     * holds the first lines in that order. An empty query matches nothing. An
     * open document with unsaved edits is searched as its buffer reads, in
     * place of its stored file.
     * @throws TypeError at once for invalid options. A read rejects with
     * HostError: Cancelled when a
     * later search in the same `group` started, InvalidQuery for
     * an invalid regular expression (`details.message`), InvalidGlob for an
     * invalid include or exclude glob, InvalidUri, ResourceNotFound,
     * ResourceWrongKind for a file, or ProviderFailure. */
    searchText(
      uri: string | readonly string[],
      query: string,
      options?: TextSearchOptions,
    ): AsyncIterable<TextSearchResult>;
    /** Resolves the kind of the resource and the version of a file, or null
     * when it does not exist. Symlinks report their target's.
     * @throws HostError with InvalidUri or ProviderFailure. */
    stat(uri: string): Promise<FileStat | null>;
    /** Writes `text` to a file, replacing it or creating it and any missing
     * parent directories, and resolves its normalized URI. No document is
     * affected.
     * @throws HostError with InvalidUri, ResourceWrongKind for a directory or a
     * file parent, or ProviderFailure. */
    writeText(uri: string, text: string): Promise<string>;
    /** Creates an empty file, and any missing parent directories, and resolves
     * its normalized URI. Nothing is overwritten.
     * @throws HostError with InvalidUri, ResourceAlreadyExists when anything
     * exists at `uri`, ResourceWrongKind when a parent is a file, or
     * ProviderFailure. */
    createFile(uri: string): Promise<string>;
    /** Creates a directory, and any missing parents, and resolves its
     * normalized URI.
     * @throws HostError with InvalidUri, ResourceAlreadyExists when anything
     * exists at `uri`, ResourceWrongKind when a parent is a file, or
     * ProviderFailure. */
    createDirectory(uri: string): Promise<string>;
    /** Moves a file or a directory tree to `to`, creating its missing parents,
     * and resolves the normalized destination. Nothing is overwritten: delete
     * the destination first to replace it. Open documents at or under `from`,
     * clean or modified, follow to the new URI, keeping their text, history,
     * and views; their titles and languages are re-detected. Renames made
     * outside Knot are not followed: the old file vanishes and its document
     * becomes a deleted one.
     * @throws HostError with InvalidUri for a destination inside `from` or in
     * another scheme, ResourceNotFound, ResourceAlreadyExists when anything
     * exists at `to`, ResourceWrongKind when a parent of `to` is a file, or
     * ProviderFailure. */
    rename(from: string, to: string): Promise<string>;
    /** Copies a file or a directory tree to `to`, creating its missing
     * parents, and resolves the normalized destination. Nothing is
     * overwritten, and the copy of a file keeps its permissions.
     * @throws HostError with InvalidUri for a destination inside `from` or in
     * another scheme, ResourceNotFound, ResourceAlreadyExists when anything
     * exists at `to`, ResourceWrongKind when a parent of `to` is a file, or
     * ProviderFailure. */
    copy(from: string, to: string): Promise<string>;
    /** Shows the file or folder in the operating system's file manager (Finder
     * on macOS), selecting it.
     * @throws HostError with InvalidUri, or ProviderFailure for a resource that
     * is not a local file. */
    reveal(uri: string): Promise<void>;
    /** Deletes a file or a directory tree. By default the entry moves to the
     * operating system's trash; with `permanent` it is removed outright. A
     * provider without a trash, such as the in-memory one, always removes.
     * Open documents at or under `uri` keep their text and become deleted
     * documents, dirty and associated with the missing file, so saving
     * recreates it. Nothing is confirmed and no document is closed.
     * @throws HostError with InvalidUri, ResourceNotFound, or ProviderFailure,
     * including when the platform cannot trash the entry. */
    delete(uri: string, options?: { readonly permanent?: boolean }): Promise<void>;
    /** Whether the resource is hidden or ignored by the same policy `list`
     * applies, including through an ignored or hidden directory above it. A
     * missing resource is judged by its name alone.
     * @throws HostError with InvalidUri or ProviderFailure. */
    isIgnored(uri: string): Promise<boolean>;
    /** Calls `listener` with the URIs that changed under `uri`, in batches that
     * gather about 100 ms of changes and name each URI once. A batch does not
     * say whether an entry was created, changed, or removed: stat or list what
     * you care about. Without `recursive` a directory reports itself and its
     * direct children, and a file reports itself; with it, everything below.
     * When the platform drops events, the batch names `uri` itself, so rescan.
     * Entries the `files.hidden` setting names are not reported unless
     * `includeHidden` is set, as for a watch of a directory like `.git`;
     * ignored entries always are. Watching sees every change on disk, including Knot's own
     * saves, and independently of open documents. Notifications reach one
     * listener in order, and it stops with its lifecycle or when it is disposed. Resolves
     * once the watch runs, so a read after it misses no later change.
     * @throws HostError with InvalidUri, ResourceNotFound when `uri` does not
     * exist, or ProviderFailure when the provider cannot watch. */
    watch(
      uri: string,
      listener: (uris: readonly string[]) => void | Promise<void>,
      options?: { readonly recursive?: boolean; readonly includeHidden?: boolean },
    ): Promise<Disposable>;
    /** Calls `listener` with the URIs of each batch of changes the workspace
     * file index applied under the workspace root `root`, once `list` and
     * `search` already reflect it. Batches name what the root's recursive
     * watch reported, including entries inside ignored directories, and
     * `root` itself after the index rescanned; entries the `files.hidden`
     * setting names are left out.
     *
     * A batch means "re-read these", never one event per change. The same
     * change can arrive twice: a change Knot makes itself is delivered when
     * Knot applies it and again when the watch reports it, and a batch may
     * name an entry that did not change. Never count, diff, or act once per
     * delivery.
     *
     * Notifications reach one listener in order, and it stops with its
     * lifecycle or when it is disposed.
     * @throws HostError with InvalidUri, or ProviderFailure when `root` is not
     * a workspace root the index follows. */
    onIndexChanged(
      root: string,
      listener: (uris: readonly string[]) => void | Promise<void>,
    ): Promise<Disposable>;
  }>;
}
