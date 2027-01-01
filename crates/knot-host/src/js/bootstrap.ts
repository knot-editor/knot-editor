// The host's private module: installs the globals and dispatch handles, and
// exports what the "knot" facade and the owned contract modules import. The
// modules under `bootstrap/` hold one domain each, over the ones they share:
// `native`, `errors`, `ownership`, `values`, `frames`, `requests`, and
// `targets`. The build joins them all into this one, so they share a scope:
// a top-level name is declared once among them, and imports don't rename.

import "./bootstrap/console.js";
import "./bootstrap/timers.js";

export {
  registerTheme, getTheme, listThemes, defineColor, defineIcon, overrideIcon, associateIcons, registerIconPack,
  listIconPacks,
} from "./bootstrap/appearance.js";
export { createBuffer, diff } from "./bootstrap/buffers.js";
export {
  writeClipboardText, openExternal, readClipboardText, showMessage, showNotice, markNotificationsRead,
  dismissNotification, clearNotifications, registerStatusItem, addMenuItem, createDecorationSource,
} from "./bootstrap/chrome.js";
export {
  activeBuffer, invalidCommandArguments, unavailableCommand, keybinding, removeKeybinding, textBinding,
  removeTextBinding, registerKeymapPreset, getKeymapPreset, listKeymapPresets, invokeCommand, listCommands,
  registerCommand, registerViewCommand, selectedTreeItem, setKeyContext,
} from "./bootstrap/commands.js";
export { registerComposite } from "./bootstrap/composites.js";
export { completionContract, pasteContract, contractModule } from "./bootstrap/contracts.js";
export {
  trackDocuments, closePresentation, openDocument, loadDocument, createUntitled, presentDocument, reloadDocument,
  saveDocument, listDocuments, getDocument, openTerminal, lastFocusedDocument,
} from "./bootstrap/documents.js";
export { openEditor } from "./bootstrap/editor.js";
export { errorCode, isGone } from "./bootstrap/errors.js";
export {
  folderConfigRoot, isFolderTrusted, requestFolderTrust, readFileText, listFiles, searchFiles, searchText,
  isFileIgnored, statFile, writeFileText, createFile, createDirectory, renameFile, copyFile, revealFile, deleteFile,
  watchFiles, onFileIndexChanged,
} from "./bootstrap/files.js";
export {
  documentSymbols, onDidChangeDocumentSymbols, textObjects, textObjectNeighbors, setDocumentLanguage,
  registerLanguage, associateLanguage, listLanguages, getLanguage, languageForFile, listGrammars,
} from "./bootstrap/languages.js";
export { openModal } from "./bootstrap/modals.js";
export { platform, homeUri } from "./bootstrap/native.js";
export { ownership } from "./bootstrap/ownership.js";
export { runProcess, spawnProcess } from "./bootstrap/processes.js";
export { defineSetting, setSettings, getSetting, resetSetting, observeSetting } from "./bootstrap/settings.js";
export {
  storageRead, storageWrite, storageDelete, storageList, historyRecent, historyRecord, historyForget, historyOrder,
  recoveryList, recoveryRetain, recoveryRelease, recoveryRestore,
} from "./bootstrap/storage.js";
export { utf8Length } from "./bootstrap/text.js";
export { pickFolder, showPicker, showInput, showConfirmation, matchCandidates } from "./bootstrap/transient.js";
export { uris } from "./bootstrap/uris.js";
export { safeInteger, validateJsonValue } from "./bootstrap/values.js";
export { registerView } from "./bootstrap/views.js";
export { createWebView } from "./bootstrap/web.js";
export {
  observeWorkbench, replaceWindows, captureLayout, listWindows, getWindow, findView, openWindow, focusWindow,
  setWindowTitle, setWindowAccent, getWorkspace, openFolder, replaceWorkspaceRoots,
} from "./bootstrap/windows.js";
