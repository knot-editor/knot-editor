import { bufferHandles } from "./buffers.js";
import { closePresentation } from "./documents.js";
import { ownership } from "./ownership.js";
import { request } from "./requests.js";
import { destinationAuthority, presentationTarget, viewAuthority } from "./targets.js";
import { type Opts, record } from "./values.js";
import { embeddedViews } from "./views.js";
import { webViewHandles } from "./web.js";

/** A layout with the identities of its buffers and views in place of their handles. */
export function nativeLayout(node: Native): Native {
  switch (node?.type) {
    case "editor": {
      if (node.buffer === undefined) return node;
      const buffer = bufferHandles.get(node.buffer);
      if (buffer === undefined) throw new TypeError("composite buffer must be a buffer of buffers.create");
      return { ...node, buffer };
    }
    case "tree": {
      const embedded = embeddedViews.get(node.view);
      if (embedded === undefined) throw new TypeError("composite tree must be a tree view registered with embedded");
      embedded.owned.assertActive();
      return { ...node, view: embedded.id };
    }
    case "web": {
      const view = webViewHandles.get(node.view);
      if (view === undefined) throw new TypeError("composite web view must be a view of web.create");
      return { ...node, view };
    }
    default:
      return Array.isArray(node?.children) ? { ...node, children: node.children.map(nativeLayout) } : node;
  }
}
/** Register a composite view kind and return the registration that opens instances of it. */
export async function registerComposite(contribution: unknown) {
  const { id }: Opts = record(contribution, "composite contribution must be an object");
  await request("registerComposite", { kind: id });
  const registration = ownership(() => {}, () => request("unregisterComposite", { kind: id }));
  return Object.freeze({
    id,
    async open(options: unknown) {
      registration.assertActive();
      const { title, icon, resource, tooltip, toolbar, scrollLink, layout, preview, focus, beside }: Opts =
        record(options, "composite options must be an object");
      const value = await registration.track(request("openComposite", {
        target: destinationAuthority(options), kind: id, title, icon, resource, tooltip, toolbar, scrollLink,
        layout: nativeLayout(layout), preview, focus, beside,
      }));
      const target = presentationTarget(value.target);
      const owned = ownership(() => {}, async () => {
        try { await closePresentation(target); } catch (error) {
          if ((error as { code?: unknown }).code !== "InvalidTarget") throw error;
        }
      });
      return Object.freeze({
        target,
        async update(changes: unknown) {
          const { title, icon, resource, tooltip, toolbar, scrollLink, layout }: Opts =
            record(changes, "composite update must be an object");
          owned.assertActive();
          await owned.track(request("updateComposite", {
            target: viewAuthority(target), title, icon, resource, tooltip, toolbar, scrollLink, layout: nativeLayout(layout),
          }));
        },
        async currentTarget() {
          owned.assertActive();
          const now = await owned.track(request("compositeTarget", { target: viewAuthority(target) }));
          return now === null ? null : presentationTarget(now);
        },
        async keep() {
          owned.assertActive();
          await owned.track(request("keepComposite", { target: viewAuthority(target) }));
        },
        async activate(options?: Opts) {
          const { focus }: Opts = options === undefined ? {} : record(options, "activate options must be an object");
          owned.assertActive();
          await owned.track(request("activateComposite", { target: viewAuthority(target), focus }));
        },
        async close(closeOptions?: Opts) {
          try {
            return await closePresentation(target, closeOptions);
          } catch (error) {
            if ((error as { code?: unknown }).code !== "InvalidTarget") throw error;
            return Object.freeze({ kind: "closed" });
          }
        },
        [Symbol.asyncDispose]: () => owned.dispose(),
      });
    },
    [Symbol.asyncDispose]: () => registration.dispose(),
  });
}
