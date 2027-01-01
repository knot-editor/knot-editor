/**
 * Public API version 1 reference for module "knot".
 * See docs/extension-api/README.md for package admission and authoring.
 *
 * Offsets, revisions and generations are nonnegative safe integers. Recognized
 * fields are validated without coercion; unknown option/data fields are ignored.
 * Invalid types raise TypeError; numeric limits and coordinates raise RangeError.
 * Host failures are Error instances with a stable code (see HostError).
 * Accepted requests settle once at native acknowledgement. Cancellation before
 * mutation prevents it; rejection after a commit does not imply rollback.
 * Public snapshots, contexts, proxies and callback payloads are read-only.
 */
/// <reference path="./knot/appearance.d.ts" />
/// <reference path="./knot/buffers.d.ts" />
/// <reference path="./knot/chrome.d.ts" />
/// <reference path="./knot/commands.d.ts" />
/// <reference path="./knot/common.d.ts" />
/// <reference path="./knot/composites.d.ts" />
/// <reference path="./knot/contracts.d.ts" />
/// <reference path="./knot/documents.d.ts" />
/// <reference path="./knot/editor.d.ts" />
/// <reference path="./knot/files.d.ts" />
/// <reference path="./knot/globals.d.ts" />
/// <reference path="./knot/languages.d.ts" />
/// <reference path="./knot/processes.d.ts" />
/// <reference path="./knot/settings.d.ts" />
/// <reference path="./knot/storage.d.ts" />
/// <reference path="./knot/transient.d.ts" />
/// <reference path="./knot/uris.d.ts" />
/// <reference path="./knot/views.d.ts" />
/// <reference path="./knot/web.d.ts" />
/// <reference path="./knot/windows.d.ts" />
