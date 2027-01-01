import type * as Declared from "knot";
import {
  activeBuffer, createBuffer,
  storageRead, storageWrite, storageDelete, storageList,
  historyRecent, historyRecord, historyForget, historyOrder,
  recoveryList, recoveryRetain, recoveryRelease, recoveryRestore,
  observeWorkbench, trackDocuments, documentSymbols, onDidChangeDocumentSymbols, textObjects, textObjectNeighbors, closePresentation, registerComposite, openEditor, replaceWindows, captureLayout,
  openDocument, loadDocument, createUntitled, presentDocument, reloadDocument, saveDocument, listDocuments, getDocument, setDocumentLanguage, listWindows, getWindow, findView, openWindow, focusWindow, setWindowTitle, setWindowAccent, getWorkspace, folderConfigRoot, openFolder, replaceWorkspaceRoots, pickFolder, isFolderTrusted, requestFolderTrust, readFileText, listFiles, searchFiles, searchText, isFileIgnored, statFile, writeFileText, createFile, createDirectory, renameFile, copyFile, revealFile, deleteFile, watchFiles, onFileIndexChanged, runProcess, spawnProcess, openTerminal, createWebView,
  invalidCommandArguments,
  unavailableCommand,
  keybinding,
  removeKeybinding,
  textBinding,
  removeTextBinding,
  registerKeymapPreset, getKeymapPreset, listKeymapPresets,
  platform,
  invokeCommand,
  listCommands,
  registerCommand,
  registerViewCommand,
  selectedTreeItem,
  writeClipboardText,
  setKeyContext,
  openModal,
  openExternal,
  readClipboardText,
  showPicker,
  showInput,
  showConfirmation,
  showMessage,
  showNotice,
  markNotificationsRead,
  dismissNotification,
  clearNotifications,
  registerStatusItem,
  addMenuItem,
  createDecorationSource,
  matchCandidates,
  completionContract, pasteContract,
  registerView,
  lastFocusedDocument,
  registerLanguage,
  associateLanguage,
  listLanguages,
  getLanguage,
  languageForFile,
  listGrammars,
  defineSetting, setSettings, getSetting, resetSetting, observeSetting,
  registerTheme, getTheme, listThemes, defineColor,
  defineIcon, overrideIcon, associateIcons, registerIconPack, listIconPacks,
  homeUri,
  diff,
  errorCode, isGone, utf8Length, uris,
} from "knot:bootstrap";

export { platform, homeUri, diff, errorCode, isGone, utf8Length, uris };
diff satisfies typeof Declared.diff;
platform satisfies typeof Declared.platform;
homeUri satisfies typeof Declared.homeUri;
errorCode satisfies typeof Declared.errorCode;
isGone satisfies typeof Declared.isGone;
utf8Length satisfies typeof Declared.utf8Length;
uris satisfies typeof Declared.uris;

export const keymaps = Object.freeze({
  bind: keybinding,
  unbind: removeKeybinding,
  bindText: textBinding,
  unbindText: removeTextBinding,
  registerPreset: registerKeymapPreset,
  getPreset: getKeymapPreset,
  listPresets: listKeymapPresets,
}) satisfies typeof Declared.keymaps;

export const editor = Object.freeze({
  activeBuffer,
}) satisfies typeof Declared.editor;

export const commands = Object.freeze({
  invalidArguments: invalidCommandArguments,
  invoke: invokeCommand,
  list: listCommands,
  register: registerCommand,
  registerForView: registerViewCommand,
  unavailable: unavailableCommand,
}) satisfies typeof Declared.commands;

export const workbench = Object.freeze({
  observe: observeWorkbench,
  close: closePresentation,
  registerComposite,
  editor: openEditor,
  replaceWindows,
  captureLayout,
  registerView,
  lastFocusedDocument,
  selectedTreeItem,
  writeClipboardText,
  setKeyContext,
  openModal,
  openExternal,
  readClipboardText,
  showPicker,
  showInput,
  showConfirmation,
  showMessage,
  showNotice,
  markNotificationsRead,
  dismissNotification,
  clearNotifications,
  registerStatusItem,
}) satisfies typeof Declared.workbench;

export const decorations = Object.freeze({ createSource: createDecorationSource }) satisfies typeof Declared.decorations;
export const menus = Object.freeze({ add: addMenuItem }) satisfies typeof Declared.menus;
export const completion = Object.freeze({ match: matchCandidates }) satisfies typeof Declared.completion;
export { completionContract, pasteContract };
export const documents = Object.freeze({ list: listDocuments, get: getDocument, open: openDocument, load: loadDocument, createUntitled, present: presentDocument, reload: reloadDocument, save: saveDocument, setLanguage: setDocumentLanguage, track: trackDocuments, symbols: documentSymbols, onDidChangeSymbols: onDidChangeDocumentSymbols, textObjects, textObjectNeighbors }) satisfies typeof Declared.documents;
export const languages = Object.freeze({ register: registerLanguage, associate: associateLanguage, get: getLanguage, forFile: languageForFile, list: listLanguages, grammars: listGrammars }) satisfies typeof Declared.languages;
export const settings = Object.freeze({ define: defineSetting, set: setSettings, get: getSetting, reset: resetSetting, observe: observeSetting }) satisfies typeof Declared.settings;
export const terminals = Object.freeze({ open: openTerminal }) satisfies typeof Declared.terminals;
export const themes = Object.freeze({ register: registerTheme, get: getTheme, list: listThemes, defineColor }) satisfies typeof Declared.themes;
export const icons = Object.freeze({ define: defineIcon, override: overrideIcon, associate: associateIcons, registerPack: registerIconPack, listPacks: listIconPacks }) satisfies typeof Declared.icons;
export const windows = Object.freeze({ list: listWindows, get: getWindow, findView, open: openWindow, focus: focusWindow, setTitle: setWindowTitle, setAccent: setWindowAccent }) satisfies typeof Declared.windows;
export const files = Object.freeze({ readText: readFileText, list: listFiles, search: searchFiles, searchText, isIgnored: isFileIgnored, stat: statFile, writeText: writeFileText, createFile, createDirectory, rename: renameFile, copy: copyFile, reveal: revealFile, delete: deleteFile, watch: watchFiles, onIndexChanged: onFileIndexChanged }) satisfies typeof Declared.files;
export const processes = Object.freeze({ run: runProcess, spawn: spawnProcess }) satisfies typeof Declared.processes;
export const workspaces = Object.freeze({ get: getWorkspace, openFolder, replaceRoots: replaceWorkspaceRoots, pickFolder, isTrusted: isFolderTrusted, requestTrust: requestFolderTrust }) satisfies typeof Declared.workspaces;

export const folderConfig = Object.freeze({ root: folderConfigRoot }) satisfies typeof Declared.folderConfig;
export const buffers = Object.freeze({ create: createBuffer }) satisfies typeof Declared.buffers;
export const web = Object.freeze({ create: createWebView }) satisfies typeof Declared.web;
export const history = Object.freeze({ recent: historyRecent, record: historyRecord, forget: historyForget, order: historyOrder }) satisfies typeof Declared.history;
export const storage = Object.freeze({ read: storageRead, write: storageWrite, delete: storageDelete, list: storageList }) satisfies typeof Declared.storage;
export const recovery = Object.freeze({ list: recoveryList, retain: recoveryRetain, release: recoveryRelease, restore: recoveryRestore }) satisfies typeof Declared.recovery;

// Fails the build when the facade's exports and the public declaration
// diverge in either direction.
// (Values of a symbol type are the declaration's private brands.)
type ExportNames<T> = { [K in keyof T]: T[K] extends symbol ? never : K }[keyof T];
type Matches<A, B> = [A] extends [B] ? ([B] extends [A] ? true : never) : never;
const exportsMatch: Matches<ExportNames<typeof import("./knot")>, ExportNames<typeof Declared>> = true;
void exportsMatch;
