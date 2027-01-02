// An in-memory Knot host for extension tests. Under `node --test`, extension
// code importing "knot" receives the fake API (through ./knot.ts), while tests
// import "knot/testing", this file, to arrange windows and documents, script
// prompt answers, run commands, emit application events, and inspect what the
// extension did.
//
// The fake holds state and records calls. It never computes what native code
// computes, such as edits, matches, diffs, or a restored session: an
// unsupported call throws `not faked`, and a product test covers the behavior.
// It does not reproduce host validation, scheduling, or durability either.
//
// Each file under ./host fakes one domain; ./host/state.ts holds the state they
// share.
export { colorDefinitions, resolveIcon } from "./host/appearance.js";
export {
  decorationsOf, menuItems, messages, notices, shownMessages, statusItems, systemNotices, toolbarItems,
} from "./host/chrome.js";
export { bindings, bindKey, commandWhen, emit, launch, run, terminalOpens } from "./host/commands.js";
export { contractClient } from "./host/contracts.js";
export {
  addDocument, closeDocument, closeTab, closeWindow, document, documentIds, documentsIn,
  focusedWindow, opens, openWindow, present, rootsOf, setRoots, setTrusted, tabTarget,
  trustRequests, windowAccent, windowTargets, windowTitle,
} from "./host/documents.js";
export { indexFeedRoots, notifyWatchers, removeFile, revealed, seedFile, watchedUris } from "./host/files.js";
export { settingDefinitions, writtenSetting } from "./host/settings.js";
export { failNext, reset, setHomeUri } from "./host/state.js";
export { captureIds, clipboard, record, records, setRecord } from "./host/storage.js";
export {
  acceptCommandRow, answer, highlight, inputFeedback, inputMessages, pickerRows,
  pickerTabs, prompts, query, selectTab, type,
} from "./host/transient.js";
export {
  closeComposite, composites, pageOptions, pagePosts, postFromPage, selectTreeItems,
  setViewShown, treeItems, treePage, view,
} from "./host/views.js";
