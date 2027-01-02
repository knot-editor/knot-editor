declare module "knot" {
  export type NoticeSeverity = "info" | "warning" | "error";
  /** A button on a notice that runs a command in the popup's window. */
  export interface NoticeAction {
    readonly title: string;
    readonly command: { readonly name: string; readonly arguments?: JsonValue };
  }
  export interface NoticeOptions extends TransientTargetOptions {
    readonly message: string;
    readonly title?: string;
    /** Defaults to "info". */
    readonly severity?: NoticeSeverity;
    /** Whether the popup hides on its own after `notifications.timeout`.
     * Defaults to true for "info" and false for the other severities. */
    readonly autoDismiss?: boolean;
    readonly actions?: readonly NoticeAction[];
    /** The window whose popup shows the notice; every window when omitted. */
    readonly target?: WindowTarget;
    /** Whether the notice also goes to the system's notification center while
     * no Knot window is active. Defaults to false. */
    readonly system?: boolean;
  }
  /** One notice in the application's history. */
  export interface Notice {
    readonly id: number;
    readonly message: string;
    readonly title: string | null;
    readonly severity: NoticeSeverity;
    readonly autoDismiss: boolean;
    readonly actions: readonly {
      readonly title: string;
      readonly command: string;
      readonly arguments: JsonValue;
    }[];
    /** The window the popup is limited to; null for every window. */
    readonly target: WindowTarget | null;
    /** The package that raised the notice, or "Knot" for native ones. */
    readonly source: string;
    /** Milliseconds since the Unix epoch. */
    readonly time: number;
    /** Whether the user closed its popup, ran an action, or it was marked read. */
    readonly read: boolean;
  }
  /** What the status bar or toolbar shows for one item. */
  export interface StatusItemOptions {
    /** An item with neither text nor icon is not shown, so a window's value
     * can hide an item there. */
    readonly text: string;
    /** A pill painted first: `text` tinted with the theme color key `color`.
     * An item with only a badge is shown. */
    readonly badge?: { readonly text: string; readonly color: string };
    /** An icon painted before the text, in `color` when one is set. */
    readonly icon?: IconRef;
    /** Shown while the pointer rests on the item. */
    readonly tooltip?: string;
    /** Run when the item is clicked, in the window that shows it. */
    readonly command?: { readonly name: string; readonly arguments?: JsonValue };
    /** A theme color key for the text, such as "warning". */
    readonly color?: string;
    /** Which end of the bar the item sits at. Defaults to "left". */
    readonly side?: "left" | "right";
    /** The bar that shows the item: the status bar below the workbench or the
     * toolbar above it. Defaults to "statusBar". */
    readonly placement?: "statusBar" | "toolbar";
    /** Higher values sit further left within a side; equal values keep
     * registration order. Defaults to 0. */
    readonly priority?: number;
  }
  /**
   * One status bar item. `update` replaces the whole value, so pass every
   * field each time. With a window it sets that window's own value, which
   * shadows the application-wide one until a null clears it.
   */
  export interface StatusItem extends Disposable {
    readonly id: string;
    update(options: StatusItemOptions): Promise<void>;
    update(options: StatusItemOptions | null, scope: { readonly window: WindowTarget }): Promise<void>;
  }
  /** Where `menus.add` places an item. `tab` is the right-click menu of a tab
   * header and `content` the one inside an editor or terminal. `resource`
   * items follow a tab's or a tree row's own items when it stands for a
   * resource, which their commands act on as `CommandContext.resource`; the menu of
   * several selected rows shows only the `multiple` ones. The
   * `menubar` locations are the application menu bar's menus. */
  export type MenuLocation =
    | "tab" | "content" | "resource"
    | "menubar.file" | "menubar.edit" | "menubar.view" | "menubar.go";
  /** One command in a menu. */
  export interface MenuItemOptions {
    /** The command to run, with its menu's target: the clicked tab or
     * surface, not the focused one. An unavailable command does nothing. */
    readonly command: string;
    readonly arguments?: JsonValue;
    /** Items of a group sit together, groups in alphabetical order, with a
     * separator between them (`"1_close"`, `"2_split"`). Ungrouped items come
     * last. */
    readonly group?: string;
    /** Within a group, lower values come first, then titles. Defaults to 0. */
    readonly order?: number;
    /** Show the item only on surfaces of this view kind: `"editor"`,
     * `"terminal"`, or a contributed view ID. Not for menu bar locations. */
    readonly view?: string;
    /** Show the item only where the surface has this editor key context;
     * needs `view`. Not for menu bar locations. */
    readonly context?: string;
    /** Show the item only where these terms all hold, in the syntax of
     * `CommandOptions.when`, such as `["resource:file"]`. Not for menu bar
     * locations. */
    readonly when?: readonly string[];
    /** The command takes several resources (`CommandContext.resources`), so
     * the item also shows in the menu of several selected rows. Only for the
     * `resource` location. */
    readonly multiple?: boolean;
  }
  /** What one source paints on a resource. */
  export interface ResourceDecoration {
    /** A theme color key that tints the label in trees and the title of a
     * document tab. */
    readonly color?: string;
    /** Painted at the right of a tree row, in `color`, as an icon named in
     * the icon registry or as one or two characters such as "M". */
    readonly badge?: { readonly icon: string } | { readonly text: string };
    /** Shown while the pointer rests on the row or tab. */
    readonly tooltip?: string;
    /** Also tint the ancestors of the resource with `color`, which only
     * colors them. Defaults to false. */
    readonly propagate?: boolean;
  }
  /**
   * One source of resource decorations, which Knot paints wherever it shows a
   * resource. The source keeps its own map from URI to decoration, and
   * disposing it or tearing down the lifecycle removes all of them.
   *
   * When several sources decorate a URI, the color and the badge are each
   * taken from the `error`, `warning`, or `info` decoration first, then from
   * the most recently created source; tooltips are joined, one per line. A
   * propagated color ranks below a color set directly on the ancestor.
   */
  export interface DecorationSource extends Disposable {
    /** Change the named URIs, leaving the others as they are; null removes a
     * URI's decoration. URIs are normalized as elsewhere, and decorations
     * apply in every window.
     * @throws TypeError for a malformed decoration, an unknown field, an
     * empty icon name, or badge text that is not one or two characters;
     * HostError with InvalidUri or Cancelled. */
    set(decorations: Readonly<Record<string, ResourceDecoration | null>>): Promise<void>;
    /** Remove every decoration of this source. */
    clear(): Promise<void>;
  }
  export const decorations: Readonly<{
    /** Create a source owned by this lifecycle. */
    createSource(): Promise<DecorationSource>;
  }>;
  export const menus: Readonly<{
    /** Adds a command to a menu until the returned handle or the owning
     * lifecycle is disposed.
     * @throws TypeError for an unknown location, a bad item, or a view,
     * context, or `when` on a menu bar location; RangeError for a bad `when`
     * term. */
    add(location: MenuLocation, item: MenuItemOptions): Promise<Disposable>;
  }>;
}
