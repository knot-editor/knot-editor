declare module "knot" {
  export interface CreateWebViewOptions {
    /** The page the view shows. */
    readonly html: string;
    /** Resource URIs the page may read. A request for one at or under a root
     * is answered through its resource provider: the page asks for
     * `/resource/` followed by `encodeURIComponent(uri)`. Anything outside
     * the roots is refused. */
    readonly roots?: readonly string[];
    /** Lets the page load `https:` resources. Needs the `network`
     * entitlement.
     * @throws HostError with EntitlementNotDeclared. */
    readonly remote?: boolean;
  }
  /**
   * A web view this package owns, which a composite or layout tool window
   * shows with a `web` member. The page talks to the package only through
   * messages: its global `knot` has `post(message)` and
   * `onMessage(listener)`, and messages for the page wait until it listens. Ending it, by disposal or by the package's unload, makes its
   * operations reject with WebViewClosed, and a layout that still holds it
   * shows it closed.
   */
  export interface ExtensionWebView extends AsyncDisposable {
    /** Replaces the page.
     * @throws HostError with WebViewClosed, or Cancelled on teardown. */
    setHtml(html: string): Promise<void>;
    /** Sends a message to the page.
     * @throws TypeError for a value that is not JSON; HostError with
     * WebViewClosed, or Cancelled on teardown. */
    post(message: JsonValue): Promise<void>;
    /** Calls `listener` with each message the page posts. Messages that
     * arrive while no listener is attached wait until one is. */
    onMessage(listener: (message: JsonValue) => void | Promise<void>): Disposable;
    /** Calls `listener` with the URL of each link the user follows in the
     * page, which never leaves the page itself. */
    onLink(listener: (url: string) => void | Promise<void>): Disposable;
  }
  export const web: Readonly<{
    /**
     * Creates a web view owned by this lifecycle.
     * @throws TypeError for invalid options; HostError with Cancelled on
     * teardown.
     */
    create(options: CreateWebViewOptions): Promise<ExtensionWebView>;
  }>;
}
