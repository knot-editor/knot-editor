import { commands, diff, editor, workbench, keymaps, platform, completionContract, pasteContract } from "knot";
import type { Buffer, CommandInfo, CommandTarget, Disposable, HostError, HostErrorCode } from "knot";

void commands.register("described", async () => {}, {
  title: "Described Command",
  description: "Shown beside the title.",
  palette: false,
});
const listed: Promise<readonly CommandInfo[]> = commands.list();
void listed;
// @ts-expect-error palette is a boolean
void commands.register("bad", async () => {}, { palette: "no" });
const registration: Promise<Disposable> = commands.register("check", async (context) => {
  const target: CommandTarget = context.target;
  const buffer: Buffer | null = await editor.activeBuffer(target);
  context.signal.addEventListener("abort", (event) => event.target.throwIfAborted());
  if (buffer === null) return;
  const snapshot = await buffer.snapshot(null);
  const revision: number = snapshot.revision;
  await buffer.applyEdits([], { ifRevision: revision });
  await buffer.contributions.replace([], { ifRevision: revision });
  const subscription = await buffer.onDidChange(async (event) => {
    const sameBuffer: Buffer = event.buffer;
    await sameBuffer.snapshot();
  });
  const completion: Promise<void> = subscription[Symbol.asyncDispose]();
  await completion;
  await buffer.contributions[Symbol.asyncDispose]();
  const lines: number = await buffer.lineCount();
  const line: import("knot").ByteRange = await buffer.lineRange(lines - 1);
  const lineIndex: number = await buffer.lineAt(line.startByteOffset);
  void lineIndex;
  const found: import("knot").FindResult = await buffer.find("text", { caseSensitive: true, wholeWord: false, range: line, limit: 5 });
  const matched: readonly import("knot").ByteRange[] = found.matches;
  const foundRevision: number = found.revision;
  const hasMore: boolean = found.more;
  void [matched, foundRevision, hasMore];
  const compared: import("knot").DiffResult = await diff(buffer, "text", { ignoreWhitespace: true });
  const hunk: import("knot").DiffHunk | undefined = compared.hunks[0];
  const firstLine: number | undefined = hunk?.old.start;
  const comparedRevision: number | undefined = compared.oldRevision;
  void [firstLine, comparedRevision];
  // @ts-expect-error a side is a string or a buffer
  void diff(1, "text");
  const word: import("knot").WordSegment | null = await buffer.wordAt(line.startByteOffset);
  const wordKind: "word" | "separator" | "space" | undefined = word?.kind;
  void wordKind;
  const editorHandle: import("knot").Editor | null = context.editor;
  if (editorHandle !== null) {
    const state = await editorHandle.viewState();
    const { caret } = await editorHandle.selection();
    await editorHandle.setSelection({ anchor: caret, caret }, { reveal: "center" });
    await editorHandle.setSelection({ anchor: caret, caret }, { reveal: "top" });
    await editorHandle.setSelection({ anchor: caret, caret }, { reveal: "always-center" });
    // @ts-expect-error reveal is "nearest", "center", "always-center", "top" or "bottom"
    await editorHandle.setSelection({ anchor: 0, caret: 0 }, { reveal: "middle" });
    const { first, rows }: import("knot").Viewport = await editorHandle.viewport();
    const { line: firstLine, column }: import("knot").RowStart = await editorHandle.rowAt(first);
    void column;
    const caretRow: number = await editorHandle.rowOf(firstLine, 0);
    await editorHandle.scrollBy(rows - caretRow);
    await editorHandle.restoreViewState(state);
  } else {
    commands.unavailable();
  }
  const outcome = await commands.invoke("child", { nested: [null, true, 42, "text"] });
  if (outcome.kind === "invalidArgument" || outcome.kind === "handlerFailure") {
    const message: string = outcome.message;
    void message;
  }
  // @ts-expect-error target is opaque and cannot be fabricated
  const forged: CommandTarget = { window: "1", view: null };
  // @ts-expect-error revision option is required
  await buffer.applyEdits([]);
  // @ts-expect-error revision field is required
  await buffer.contributions.replace([], {});
  // @ts-expect-error UTF-8 offsets are numbers
  await buffer.snapshot({ startByteOffset: "0", endByteOffset: 1 });
  // @ts-expect-error buffer proxy is opaque
  const fakeBuffer: Buffer = {};
  // @ts-expect-error supported cancellation interface has no browser options
  context.signal.addEventListener("abort", () => {}, { once: true });
  void [forged, fakeBuffer];
});
void registration;

const tree = await workbench.registerView({
  id: "check.outline",
  title: "Check",
  content: {
    kind: "tree",
    provider: {
      getChildren(parentId, context) {
        const parent: string | null = parentId;
        void parent;
        const window = context.window;
        const instance: import("knot").ViewId = context.instance;
        void [window, instance];
        return [
          {
            id: "group", label: "Group", collapsibleState: "none", kind: "group",
            actions: [{ label: "Stage all", command: "check.stage", arguments: { id: 1 } }],
          },
          {
            id: "id", label: "item", collapsibleState: "collapsed", icon: "folder",
            statusText: "M", badge: "warning", detail: "src/item",
            command: "check.open", draggable: true, dropTarget: true,
            actions: [{ label: "Discard", command: "check.discard", arguments: { path: "a" }, multiple: true }],
          },
        ];
      },
    },
  },
  actions: [{ label: "Refresh", command: "check.refresh", arguments: {} }],
  drop: "check.drop",
  dropFiles: "check.dropFiles",
  openSelection: "check.openSelection",
  placement: { location: "leftTop", order: 1, visible: true },
});
// @ts-expect-error views are tools and live only in docks
const centered: import("knot").ViewPlacement = { location: "document" };
void centered;
const invalidation: Promise<void> = tree.invalidate(null);
const disposal: Promise<void> = tree[Symbol.asyncDispose]();
void [invalidation, disposal];
await tree.show();
await tree.hide();
await tree.focus();

// @ts-expect-error there is no text content kind
const badContent: import("knot").ViewContent = { kind: "text" };
// @ts-expect-error tree action command is required
const badAction: import("knot").TreeAction = { label: "Missing" };
void [badContent, badAction];
const checkCompletion: import("knot").CompletionProvider = {
  async provideCompletions(request, context) {
    const document: import("knot").DocumentInfo | null = await documents.get(request.document);
    await document?.buffer.snapshot();
    void context.window;
    context.signal.addEventListener("abort", () => {});
    const language: string | null = request.languageId;
    const trigger = request.trigger.kind === "character" ? request.trigger.character : null;
    void [language, trigger];
    return {
      items: [{ label: request.prefix, insertText: request.prefix, kind: "word", detail: "check", filterText: request.prefix }],
      incomplete: true,
    };
  },
};
await completionContract.serve(checkCompletion);
await pasteContract("markdown").serve({ providePaste: (request) => (request.text === "" ? null : request.selectedText) });
const keyResult: void = keymaps.bind("cmd-k", { name: "check", arguments: null }, { view: "editor" });
keymaps.unbind("cmd-k", null);
void keyResult;
const knotPreset = await keymaps.getPreset("knot");
const preset = await keymaps.registerPreset({
  name: "check",
  title: "Check",
  bindings: [
    ...(knotPreset?.bindings ?? []),
    { key: platform === "macos" ? "cmd-g" : "ctrl-g", command: "check", view: "editor" },
    { key: "ctrl-k", command: null },
  ],
});
const presetNames: readonly string[] = (await keymaps.listPresets()).map((info) => info.name);
await preset[Symbol.asyncDispose]();
void presetNames;
// @ts-expect-error unknown platform names are not part of the union
const otherPlatform: typeof platform = "beos";
void otherPlatform;

// @ts-expect-error command arguments must be JSON-compatible
await commands.invoke("check", () => {});
// @ts-expect-error numeric command names are invalid
await commands.invoke(42);
// @ts-expect-error completion item requires insertText
const badCompletion: import("knot").CompletionProvider = { provideCompletions: () => ({ items: [{ label: "bad" }] }) };
// @ts-expect-error a completion kind is one of the fixed names
const badKind: import("knot").CompletionItem = { label: "bad", insertText: "bad", kind: "widget" };
void badKind;
void badCompletion;
// @ts-expect-error tree content requires a provider
await workbench.registerView({ id: "check.bad", title: "Bad", content: { kind: "tree" } });
// @ts-expect-error tree item requires collapsibleState
await workbench.registerView({ id: "check.bad", title: "Bad", content: { kind: "tree", provider: { getChildren: () => [{ id: "bad", label: "bad" }] } } });
// @ts-expect-error decorations are objects, not bare color keys
const token: import("knot").EditorContribution = { range: { startByteOffset: 0, endByteOffset: 1 }, decoration: "error" };
// @ts-expect-error decorations need a style
const unstyled: import("knot").EditorContribution = { range: { startByteOffset: 0, endByteOffset: 1 }, decoration: { color: "error" } };
// @ts-expect-error decoration styles are a closed set
const dotted: import("knot").EditorContribution = { range: { startByteOffset: 0, endByteOffset: 1 }, decoration: { color: "error", style: "dotted" } };
const styled: import("knot").EditorContribution[] = (["background", "line", "underline", "wavy"] as const).map((style) => ({
  range: { startByteOffset: 0, endByteOffset: 1 },
  decoration: { color: "diff.add", style },
}));
const weighted: import("knot").Decoration = { color: "search.match", style: "text", fontWeight: 700, fontStyle: "italic" };
// @ts-expect-error bold is a font weight, not a decoration style
const bold: import("knot").Decoration = { color: "error", style: "bold" };
const pieces: import("knot").TreeItem = {
  id: "pieces", collapsibleState: "none",
  label: [{ text: "fix " }, { text: "bug", fontWeight: 700, color: "text.accent", underline: true }],
};
const title: import("knot").CompositeControlLabel = { type: "label", text: "Knot", size: 3, fontWeight: 300 };
const version: import("knot").CompositeControlLabel = { type: "label", text: "Knot 1.0", selectable: true };
const appIcon: import("knot").CompositeControlIcon = { type: "icon", icon: "knot", size: 64 };
const centeredRow: import("knot").CompositeControls = { type: "controls", align: "center", items: [appIcon] };
// @ts-expect-error a row aligns to its start or center
const endRow: import("knot").CompositeControls = { type: "controls", align: "end", items: [] };
// @ts-expect-error an icon has a size
const sizeless: import("knot").CompositeControlIcon = { type: "icon", icon: "knot" };
// @ts-expect-error clipboard requires text
await workbench.writeClipboardText(null);
// @ts-expect-error contextual targets cannot be null
await editor.activeBuffer(null);

import { completion, documents, history, files, windows, workspaces } from "knot";
import type { DocumentId, WindowTarget, PaneTarget, ViewTarget } from "knot";
for (const document of await documents.list()) {
  const id: DocumentId = document.id;
  const current = await documents.get(id);
  if (current) await current.buffer.snapshot();
  const language: string = document.language;
  await documents.setLanguage(id, language === "plaintext" ? "rust" : null);
  // @ts-expect-error returning to detection is an explicit null
  await documents.setLanguage(id);
}

import { languages } from "knot";
import type { LanguageInfo } from "knot";
const grammarIds: readonly string[] = await languages.grammars();
const rust = await languages.register({
  id: "rust",
  name: "Rust",
  grammar: grammarIds[0] ?? "rust",
  fileExtensions: ["rs"],
  interpreters: ["rust-script"],
  queries: { highlights: "(identifier) @variable", injections: "" },
});
const registered: readonly LanguageInfo[] = await languages.list();
void registered;
const detected: string = await languages.forFile("file:///a.rs");
void detected;
await rust[Symbol.asyncDispose]();
// @ts-expect-error a highlights query is required
await languages.register({ id: "bad", name: "Bad", grammar: "rust", queries: {} });
import type { BracketPair, LanguageComments, LanguageDefinition } from "knot";
const comments: LanguageComments = { line: ["//", "///"], block: ["/*", "*/"] };
const quotes: BracketPair = { open: "\"", close: "\"", autoClose: true, newline: false, notIn: ["string"] };
await languages.register({
  id: "edited", name: "Edited", grammar: "python", queries: { highlights: "" },
  comments, brackets: [{ open: "(", close: ")" }, quotes], autoCloseBefore: ";:.,=}])>",
});
const effective: LanguageDefinition | null = await languages.get("edited");
if (effective) await languages.register({ ...effective, comments: { line: ["#"] } });
// @ts-expect-error a block comment is a pair
await languages.register({ id: "bad", name: "Bad", grammar: "rust", queries: { highlights: "" }, comments: { block: ["/*"] } });
// @ts-expect-error notIn names syntax families
await languages.register({ id: "bad", name: "Bad", grammar: "rust", queries: { highlights: "" }, brackets: [{ open: "(", close: ")", notIn: ["code"] }] });
for (const window of await windows.list()) {
  const target: WindowTarget = window.target;
  await windows.get(target);
  await workspaces.get(target);
  const pane: PaneTarget | undefined = window.panes[0]?.target;
  const view: ViewTarget | null = window.currentTarget;
  if (view) {
    const parent: WindowTarget = view.window;
    void parent;
    // @ts-expect-error live view targets have no command invocation authority
    await editor.activeBuffer(view);
  }
  // @ts-expect-error live targets cannot be fabricated
  const forgedWindow: WindowTarget = {};
  // @ts-expect-error panes cannot be used as windows
  await windows.get(pane);
  // @ts-expect-error command targets cannot be used as live windows
  await windows.get({} as CommandTarget);
  void forgedWindow;
}
const opened: import("knot").DocumentPresentation = await documents.open("file:///tmp/document.txt");
await documents.open("file:///tmp/document.txt", { target: opened.presentation.target });
const openedWindow = await windows.get(opened.presentation.target.window);
const openedPane: PaneTarget = windows.findView(openedWindow!, opened.presentation.target)!.pane.target;
// @ts-expect-error a tab moves between panes, so its target names none
void opened.presentation.target.pane;
await documents.open("file:///tmp/document.txt", { target: openedPane });
await documents.open("file:///tmp/document.txt", { target: opened.presentation.target.window });
await documents.open("file:///tmp/document.txt", { preview: true });
// @ts-expect-error preview is a boolean
await documents.open("file:///tmp/document.txt", { preview: "yes" });
// @ts-expect-error invocation targets do not grant discoverable live authority
await documents.open("file:///tmp/document.txt", { target: {} as CommandTarget });
// @ts-expect-error URI must be text
await documents.open(42);
// @ts-expect-error options cannot fabricate a live target
await documents.open("file:///tmp/document.txt", { target: {} });

const untitled = await documents.createUntitled({ target: openedPane });
await documents.present(untitled.document.id, { target: opened.presentation.target.window });
await documents.reload(untitled.document.id);
await documents.save(untitled.document.id);
await documents.save(untitled.document.id, { uri: "file:///tmp/s.txt" });
// @ts-expect-error the save target is a URI text
await documents.save(untitled.document.id, { uri: 1 });
// @ts-expect-error untitled options need live destinations
await documents.createUntitled({ target: {} as CommandTarget });
const workspace: import("knot").WorkspaceInfo = await workspaces.openFolder("file:///tmp", { target: opened.presentation.target.window });
await workspaces.replaceRoots([], { target: workspace.window });
await workspaces.replaceRoots(["file:///tmp"]);
await workspaces.replaceRoots([...workspace.roots.map((root) => root.uri), "file:///var"], { target: workspace.window });
// @ts-expect-error folder destinations require a window, not a pane
await workspaces.openFolder("file:///tmp", { target: openedPane });
// @ts-expect-error root replacement accepts URI strings, not root metadata
await workspaces.replaceRoots(workspace.roots);
// @ts-expect-error root collections must be arrays
await workspaces.replaceRoots("file:///tmp");

const closed: import("knot").PresentationCloseOutcome = await workbench.close(opened.presentation.target);
const closedKind: "closed" | "cancelled" = closed.kind;
// @ts-expect-error closure requires an exact view, not a window
await workbench.close(workspace.window);
// @ts-expect-error command targets cannot close live presentations
await workbench.close({} as CommandTarget);
void closedKind;

// Transient interactions resolve typed selection, acceptance and dismissal.
const picked: import("knot").PickerResult = await workbench.showPicker({
  title: "Pick",
  items: [{ id: "a", label: "A", description: null, detail: "second line", hint: "⌘A" }],
  onHighlight: async (id: string | null) => {
    void id;
  },
});
if (picked.kind === "selected") {
  const id: string = picked.id;
  void id;
}
await workbench.showPicker({
  title: "Query",
  onQuery: async (query: string) => [
    { id: query, label: "A", description: "dir", labelMatches: [[0, 1]], descriptionMatches: null },
  ],
  onHighlight: (id) => void id,
});
await workbench.showPicker({
  title: "Tabs",
  tabs: [{ id: "all", label: "All" }],
  onQuery: (query: string, tab: string | null) => [{ id: `${tab}:${query}`, label: "A" }],
});
await workbench.showPicker({
  title: "Tabs",
  tabs: [{ id: "all", label: "All" }],
  items: [{ id: "a", label: "A", tabs: ["all"] }],
});
await workbench.showPicker({
  title: "Streamed",
  onQuery: async function* (query: string) {
    yield [{ id: query, label: "A" }];
    yield { rows: [{ id: query, label: "A" }], footer: "1 match" };
  },
});
await workbench.showPicker({
  title: "Nested",
  path: ["a"],
  items: [{ id: "a", label: "A", opens: true }],
  onHighlight: (id: string | null, path: readonly string[]) => void [id, path],
  onCommand: async (id: string, path: readonly string[]) => void [id, path],
  onOpen: async (path: readonly string[]) => ({
    title: path.join("/"),
    onQuery: (query: string) => [{ id: query, label: query, opens: true }],
    actions: [{ id: "go", label: "Go" }],
  }),
});
const nested: import("knot").PickerResult = await workbench.showPicker({ title: "Nested", items: [] });
if (nested.kind === "selected") {
  const path: readonly string[] = nested.path;
  void path;
}
// @ts-expect-error onOpen receives the path of opened rows
await workbench.showPicker({ title: "Bad", items: [], onOpen: (path: string) => ({ title: path, items: [] }) });
// @ts-expect-error a level needs a title
await workbench.showPicker({ title: "Bad", items: [], onOpen: () => ({ items: [] }) });
const typed: import("knot").InputResult = await workbench.showInput({
  title: "Name", value: "seed", target: opened.presentation.target.window,
});
if (typed.kind === "accepted") {
  const value: string = typed.value;
  void value;
}
await workbench.showInput({
  title: "Word",
  onChange: (value) => ({
    message: value,
    items: [{ label: "alpha", value: "alpha", detail: "word", matches: [[0, 2]] }],
  }),
});
const matched: readonly import("knot").CompletionMatch[] = await completion.match("al", ["alpha"], {
  styles: ["prefix"],
});
void matched[0]?.ranges[0]?.[0];
const ordered: readonly { readonly id: string }[] = await history.order("things", [{ id: "a" }]);
void ordered;
const byUri: readonly { readonly uri: string }[] = await history.order("files", [{ uri: "u" }], (file) => file.uri);
void byUri;
await history.record("things", "a");
// @ts-expect-error items without an id need a key function
await history.order("things", [{ uri: "u" }]);
// @ts-expect-error a match query is text
await completion.match(1, []);
// @ts-expect-error a completion needs the value that replaces the field
await workbench.showInput({ title: "Bad", onChange: () => ({ items: [{ label: "alpha" }] }) });
const confirmed: import("knot").ConfirmationResult = await workbench.showConfirmation({
  title: "Sure?", message: "detail", confirmLabel: "Yes", cancelLabel: "No",
});
if (confirmed.kind === "confirmed") {
  // Confirmation carries no payload.
}
const fileText: string = await files.readText("file:///tmp/a.txt");
void fileText;
const fileEntries: readonly import("knot").FileEntry[] = await files.list("file:///tmp");
const entryKind: import("knot").FileKind = fileEntries[0].kind;
void entryKind;
const entryIgnored: boolean = fileEntries[0].ignored;
void entryIgnored;
const ignoredByPolicy: boolean = await files.isIgnored("file:///tmp/a.txt");
void ignoredByPolicy;
const fileStat: import("knot").FileStat | null = await files.stat("file:///tmp/a.txt");
void fileStat;
const fileVersion: string | null | undefined = fileStat?.version;
void fileVersion;
const createdFile: string = await files.createFile("file:///tmp/new/a.txt");
const createdDirectory: string = await files.createDirectory("file:///tmp/new/dir");
const renamedTo: string = await files.rename(createdFile, "file:///tmp/b.txt");
const copiedTo: string = await files.copy(renamedTo, "file:///tmp/c.txt");
await files.reveal(copiedTo);
await files.delete(renamedTo);
await files.delete(createdDirectory, { permanent: true });
void createdFile;
// @ts-expect-error permanent is a boolean
await files.delete("file:///tmp/b.txt", { permanent: "yes" });
// @ts-expect-error file kinds are file or directory only
const badKind: import("knot").FileKind = "symlink";
void badKind;
const written: string = await files.writeText("file:///tmp/w.txt", "text");
void written;
// @ts-expect-error written text is text
await files.writeText("file:///tmp/w.txt", 1);
const pickedFolder: import("knot").FolderPickerResult = await workspaces.pickFolder();
if (pickedFolder.kind === "selected") {
  const uri: string = pickedFolder.uri;
  void uri;
}
// @ts-expect-error folder picker results are selected or dismissed only
void pickedFolder.value;
// @ts-expect-error target options accept a live window target, not a string
await workspaces.pickFolder({ target: "window" });
const raised: number = await workbench.showNotice({
  message: "body",
  title: "Notice",
  severity: "warning",
  autoDismiss: false,
  actions: [{ title: "Open Log", command: { name: "app.open-log" } }],
});
await workbench.markNotificationsRead([raised]);
await workbench.dismissNotification(raised);
await workbench.clearNotifications();
await workbench.showMessage("Pushed main.");
const messageTarget: WindowTarget = {} as WindowTarget;
await workbench.showMessage("Pushed main.", { target: messageTarget });
// @ts-expect-error a message is text
await workbench.showMessage(1);
// @ts-expect-error a notice needs a message
await workbench.showNotice({ title: "No message" });
// @ts-expect-error severity is one of three names
await workbench.showNotice({ message: "body", severity: "fatal" });
// @ts-expect-error picker items require an id
await workbench.showPicker({ title: "Bad", items: [{ label: "missing" }] });
// @ts-expect-error onQuery receives the query text
await workbench.showPicker({ title: "Bad", onQuery: (query: number) => [{ id: String(query), label: "A" }] });
// @ts-expect-error onQuery rows need an ID
await workbench.showPicker({ title: "Bad", onQuery: () => [{ label: "A" }] });
// @ts-expect-error onHighlight receives an item ID
await workbench.showPicker({ title: "Bad", items: [], onHighlight: (id: number) => void id });
// @ts-expect-error input title is required
await workbench.showInput({ value: "no title" });
// @ts-expect-error command targets are not live window targets
await workbench.showNotice({ message: "body", target: {} as CommandTarget });

// @ts-expect-error plain URIs are not document identities
await documents.present("file:///tmp/document.txt");

// @ts-expect-error plain URIs are not document identities
await documents.get("file:///tmp/document.txt");

const observation = await workbench.observe(async (event) => {
  const sequence: number = event.sequence;
  if (event.type === "documentMoved") {
    const from: string | null = event.from;
    void from;
  }
  if (event.type === "documentOpened" || event.type === "documentChanged") {
    const documentId: DocumentId = event.document.id;
    await documents.get(documentId);
  }
  if (event.type === "launched") {
    // @ts-expect-error the launch event carries no window
    void event.window;
  }
  if (event.type === "notificationsChanged") {
    const unread: number = event.notifications.filter((notice) => !notice.read).length;
    void unread;
  }
  if (event.type === "viewStateChanged") {
    const settled: import("knot").WindowLayout = await workbench.captureLayout(event.window);
    void settled;
  }
  // @ts-expect-error application event payloads are immutable
  event.sequence = sequence + 1;
});
const watermark: number = observation.watermark;
const observedWindows: readonly import("knot").WindowInfo[] = observation.snapshot.windows;
const launchedAlready: boolean = observation.snapshot.launched;
const observedNotices: readonly import("knot").Notice[] = observation.snapshot.notifications;
void launchedAlready;
await observation[Symbol.asyncDispose]();
void [watermark, observedWindows];
// @ts-expect-error an application observer requires a listener
await workbench.observe();


import { storage } from "knot";
import type { JsonValue, StorageRead } from "knot";
const stored: StorageRead = await storage.read("settings");
if (stored.found) {
  const value: JsonValue = stored.value;
  void value;
} else {
  // @ts-expect-error missing results have no value
  void stored.value;
}
await storage.write("settings", { schema: 1, optional: null });
await storage.write("null", null);
await storage.delete("absent");
const storageKeys: readonly string[] = await storage.list();
void storageKeys;
// @ts-expect-error keys are strings
await storage.read(1);
// @ts-expect-error writes require a value
await storage.write("missing");
// @ts-expect-error JSON data excludes undefined
await storage.write("undefined", undefined);
// @ts-expect-error JSON data excludes functions
await storage.write("function", () => {});

import { recovery } from "knot";
import type { CaptureId, RecoveryRestore, RetainedCapture } from "knot";
const [openDocument] = await documents.list();
if (openDocument) {
  const capture: RetainedCapture = await recovery.retain(openDocument.id);
  const persisted: string = capture.id;
  const captureKind: "untitled" | "destination" | "persisted" = capture.kind;
  const capturedAt: number = capture.capturedAt;
  void [persisted, captureKind, capturedAt];
  const restored: RecoveryRestore = await recovery.restore(capture.id);
  if (restored.outcome === "restored") {
    const resource: "untitled" | "unchanged" | "missing" | "changed" = restored.resource;
    void resource;
  } else {
    const liveOwner: import("knot").DocumentId | null = restored.owner;
    void liveOwner;
  }
  const restoredDocument: import("knot").DocumentInfo = restored.document;
  void restoredDocument;
  const released: boolean = await recovery.release(capture.id);
  void released;
  // @ts-expect-error captures are immutable
  capture.title = "renamed";
}
const captures: readonly RetainedCapture[] = await recovery.list();
void captures;
// @ts-expect-error capture IDs are opaque and cannot be fabricated
await recovery.release("forged");
// @ts-expect-error retain takes a document identity, not a URI
await recovery.retain(1);
// @ts-expect-error no owner can be supplied
await recovery.list("@other/package");
void (null as unknown as CaptureId);

import type { LayoutNode, LayoutTab, ReplaceWindowsResult, SessionEntryOutcome, WindowLayout } from "knot";
const [sourceWindow] = await windows.list();
if (sourceWindow && openDocument) {
  await windows.focus(sourceWindow.target);
  const kept = await recovery.retain(openDocument.id);
  const layout: WindowLayout = await workbench.captureLayout(sourceWindow.target);
  const version: 3 = layout.version;
  const describeNode = (node: LayoutNode): number => node.kind === "split"
    ? describeNode(node.first) + describeNode(node.second)
    : node.tabs.filter((tab: LayoutTab) => tab.kind === "document" && tab.view.caret >= 0).length;
  void [
    version,
    layout.geometry?.state,
    layout.center === null ? 0 : describeNode(layout.center),
    layout.tools.map((tool) => [tool.slot, tool.shown, tool.root === null ? 0 : describeNode(tool.root)]),
  ];
  // Layouts are JSON data, so a session record can store them verbatim.
  await storage.write("session", { layout });
  // @ts-expect-error layouts are read-only snapshots
  layout.focused = 0;
  const replaced: ReplaceWindowsResult = await workbench.replaceWindows({
    suspend: [{ document: openDocument.id, capture: kept.id }],
    windows: [
      { roots: ["file:///project/"], selected: 0, layout,
        entries: [{ uri: "file:///project/a.txt" }, { document: openDocument.id, capture: kept.id }] },
      { roots: ["file:///project/", "file:///notes/"], entries: [], layout: null },
    ],
    release: [sourceWindow.target],
    focus: 0,
  });
  const protectedText: boolean = replaced.protected;
  for (const window of replaced.windows) {
    const target: import("knot").WindowTarget = window.window;
    for (const outcome of window.entries) {
      const entry: SessionEntryOutcome = outcome;
      if (entry.kind === "restored") {
        const resource: "untitled" | "unchanged" | "missing" | "changed" = entry.resource;
        void resource;
      } else if (entry.kind === "failed") {
        const code: HostErrorCode = entry.code;
        void code;
      } else if (entry.kind !== "missing") {
        const document: import("knot").DocumentId = entry.document;
        void document;
      }
    }
    const applied: "applied" | "ignored" | null = window.layout;
    void [target, applied];
  }
  void protectedText;
  // @ts-expect-error every suspended document states its capture, even when null
  await workbench.replaceWindows({ suspend: [{ document: openDocument.id }], windows: [] });
  // @ts-expect-error window targets are opaque and cannot be fabricated
  await workbench.replaceWindows({ suspend: [], windows: [], release: ["1"] });
  // @ts-expect-error destination windows are always created, never reused
  await workbench.replaceWindows({ suspend: [], windows: [{ target: sourceWindow.target, roots: [], entries: [] }] });
  // @ts-expect-error captureLayout takes a live window target
  await workbench.captureLayout("1");
  // @ts-expect-error captures are opaque identities
  await workbench.replaceWindows({ suspend: [], windows: [{ roots: [], entries: [{ capture: "forged" }] }] });
  // @ts-expect-error focus takes a live window target
  await windows.focus("1");
  const opened: import("knot").WindowInfo = await windows.open({ roots: ["file:///project"] });
  await windows.focus(opened.target);
  await windows.open();
  // @ts-expect-error roots are URI strings
  await windows.open({ roots: [opened.target] });
}
// @ts-expect-error invalid-argument helper requires a string
commands.invalidArguments(1);
// @ts-expect-error no application namespace is declared
import { application } from "knot";
void [token, unstyled, dotted, styled, application];

function handleError(error: HostError) {
  const code: HostErrorCode = error.code;
  const message: string = error.message;
  const details: import("knot").JsonValue | undefined = error.details;
  // @ts-expect-error structured diagnostics are read-only
  error.details = null;
  // @ts-expect-error error codes are a closed union
  const unsupported: HostErrorCode = "Anything";
  void [code, message, details, unsupported];
}
void handleError;

import { settings } from "knot";
import type { SettingKey, SettingsScope } from "knot";
declare module "knot" {
  interface Settings {
    "check.timeout": number;
  }
}
await settings.define({ key: "check.timeout", type: "integer", default: 52, description: "Timeout" });
await settings.set("editor.tabSize", 2, { language: "rust" });
await settings.set({ "editor.tabSize": 4, "check.timeout": 10 }, { view: "editor", language: "rust" });
const facts: SettingsScope = { language: "rust", view: "editor" };
const tabSize: number | undefined = await settings.get("editor.tabSize", facts);
void tabSize;
await settings.reset("editor.tabSize", { language: "rust" });
const watch: Disposable = await settings.observe("check.timeout", (key: SettingKey) => {
  void key;
});
await watch[Symbol.asyncDispose]();
// @ts-expect-error values follow the declared key type
await settings.set("editor.tabSize", "2");
// @ts-expect-error undeclared keys are not settings
await settings.get("check.missing");
// @ts-expect-error the default follows the declared key type
await settings.define({ key: "check.timeout", type: "integer", default: "52", description: "Timeout" });
const association: Disposable = await languages.associate("markdown", { fileExtensions: ["mdx"], fileNames: ["NOTES"] });
await association[Symbol.asyncDispose]();
// @ts-expect-error patterns are lists
await languages.associate("markdown", { fileExtensions: "mdx" });

import { defineContract, s } from "knot/contract";
import type { ContractCallContext, ContractClient, ContractImplementation, Infer } from "knot/contract";

const row = s.object({
  label: s.string(),
  detail: s.optional(s.nullable(s.string())),
  kind: s.enum(["file", "buffer"]),
  score: s.int(),
  position: s.tuple([s.int(), s.number()]),
  tag: s.literal("row"),
  extra: s.record(s.json()),
  either: s.union([s.boolean(), s.null()]),
});
type Row = Infer<typeof row>;
const fullRow: Row = {
  label: "a", detail: null, kind: "file", score: 1, position: [1, 0.5], tag: "row", extra: { any: [1] }, either: null,
};
const sparseRow: Row = { label: "a", kind: "buffer", score: 1, position: [0, 0], tag: "row", extra: {}, either: true };
void [fullRow, sparseRow];
// @ts-expect-error label is required
const missingLabel: Row = { kind: "file", score: 1, position: [0, 0], tag: "row", extra: {}, either: true };
// @ts-expect-error an optional field is absent, not undefined
const undefinedDetail: Row = { ...sparseRow, detail: undefined };
// @ts-expect-error kind is one of the enum values
const badKind: Row = { ...sparseRow, kind: "folder" };
// @ts-expect-error a tuple has its declared length
const badPosition: Row = { ...sparseRow, position: [0] };
// @ts-expect-error the literal is exact
const badTag: Row = { ...sparseRow, tag: "column" };
void [missingLabel, undefinedDetail, badKind, badPosition, badTag];
// @ts-expect-error optional is only an object field
s.array(s.optional(s.string()));
// @ts-expect-error void is only a method argument or result
s.array(s.void());
// @ts-expect-error a method schema is not a value schema
s.array(s.fn(s.void(), s.void()));
// @ts-expect-error an enum has at least one value
s.enum([]);

const rowsContract = defineContract("rows", {
  files: s.fn(s.string(), s.array(row)),
  refresh: s.fn(s.void(), s.void()),
});
const rowsName: string = rowsContract.name;
void rowsName;
declare const rowsClient: ContractClient<typeof rowsContract.methods>;
const clientRows: readonly Row[] = await rowsClient.files("query");
const refreshed: void = await rowsClient.refresh();
void [clientRows, refreshed];
// @ts-expect-error the argument is a string
await rowsClient.files(1);
// @ts-expect-error refresh takes no argument
await rowsClient.refresh("now");
const rowsImplementation: ContractImplementation<typeof rowsContract.methods> = {
  files: async (query) => [{ ...sparseRow, label: query }],
  refresh: () => {},
};
void rowsImplementation;
const wrongImplementation: ContractImplementation<typeof rowsContract.methods> = {
  // @ts-expect-error a row needs its fields
  files: (query: string) => [{ label: query }],
  refresh: () => {},
};
void wrongImplementation;
const jobsContract = defineContract("jobs", {
  define: s.fn(
    s.object({ command: s.callback(s.string(), s.string()), done: s.optional(s.callback(s.void(), s.void())) }),
    s.disposable(),
  ),
});
declare const jobsClient: ContractClient<typeof jobsContract.methods>;
const jobHandle: Disposable = await jobsClient.define({ command: (line) => line.toUpperCase() });
await jobsClient.define({ command: async (line) => line, done: () => {} });
void jobHandle;
await jobsClient.define({ command: (line, context: ContractCallContext) => `${line} ${context.window === null}` });
// @ts-expect-error the context is a ContractCallContext
await jobsClient.define({ command: (line, context: number) => `${line} ${context}` });
// @ts-expect-error the callback takes the declared argument
await jobsClient.define({ command: (line: number) => `${line}` });
// @ts-expect-error the callback returns the declared result
await jobsClient.define({ command: () => 1 });
const jobsImplementation: ContractImplementation<typeof jobsContract.methods> = {
  define: async ({ command, done }) => {
    const line: string = await command("make");
    await done?.();
    void line;
    return { [Symbol.asyncDispose]: async () => {} };
  },
};
void jobsImplementation;
// @ts-expect-error a method is an s.fn schema
defineContract("bad", { files: s.string() });
