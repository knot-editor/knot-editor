//! Composite views: opening, the view tree, tab updates, and closing.
use super::*;
use crate::app::commands::dispatch::CLOSE_TAB_COMMAND;
use crate::app::view_layout::Toggled;
use crate::test_support::settle;
use knot_model::workbench::TabSurfaceId;
use knot_protocol::SurfaceKind;

const SOURCE: &str = r#"
import { buffers, commands, documents, workbench } from "knot";
const check = (condition, message) => { if (!condition) throw new Error(message); };
const expectCode = async (operation, code) => {
  try { await operation(); } catch (error) { if (error.code === code) return; throw error; }
  throw new Error(`expected ${code}`);
};
let registration;
let instance;
let other;
await commands.register("composite.open", async () => {
  if (registration === undefined) {
    registration = await workbench.registerComposite({ id: "example.view" });
    await expectCode(() => workbench.registerComposite({ id: "example.view" }), "ViewIdInUse");
    await expectCode(() => workbench.registerComposite({ id: "knot.view" }), "InvalidViewId");
  }
  const buffer = await buffers.create({ text: "one\ntwo\n", language: "plaintext" });
  instance = await registration.open({
    title: "Example",
    icon: "file",
    layout: { type: "row", children: [{ type: "editor", buffer }] },
  });
});
// A column of an editor and a row whose editors have fixed and weighted sizes;
// the layout names the last editor as focused.
await commands.register("composite.open-nested", async () => {
  const kind = registration ?? (registration = await workbench.registerComposite({ id: "example.view" }));
  const [a, b, c] = await Promise.all(["a\n", "b\n", "c\n"].map((text) => buffers.create({ text })));
  instance = await kind.open({
    title: "Nested",
    layout: {
      type: "column",
      children: [
        { type: "editor", buffer: a, size: { weight: 2 } },
        {
          type: "row",
          size: { pixels: 120 },
          children: [
            { type: "editor", buffer: b },
            { type: "editor", buffer: c, size: { pixels: 200 }, focused: true },
          ],
        },
      ],
    },
  });
});
// The same shape without a `focused` member.
await commands.register("composite.open-default", async () => {
  const kind = registration ?? (registration = await workbench.registerComposite({ id: "example.view" }));
  const [a, b, c] = await Promise.all(["a\n", "b\n", "c\n"].map((text) => buffers.create({ text })));
  instance = await kind.open({
    title: "Default",
    layout: {
      type: "column",
      children: [
        { type: "row", children: [{ type: "editor", buffer: a }, { type: "editor", buffer: b }] },
        { type: "editor", buffer: c },
      ],
    },
  });
});
// A tree beside tabs of an editor and a read-only log editor;
// the layout names the log tab as focused when `which` says so.
let embedded;
const openViews = async (focusLog) => {
  const kind = registration ?? (registration = await workbench.registerComposite({ id: "example.view" }));
  if (embedded === undefined) {
    const tree = await workbench.registerView({
      id: "example.files",
      title: "Files",
      embedded: true,
      content: {
        kind: "tree",
        provider: { getChildren: () => [
          { id: "a", label: "Alpha", collapsibleState: "none" },
          { id: "b", label: "Beta", collapsibleState: "none" },
        ] },
      },
    });
    embedded = { tree };
  }
  const buffer = await buffers.create({ text: "code\n" });
  const log = await buffers.create({ text: "log text\n", readOnly: true });
  instance = await kind.open({
    title: "Views",
    layout: {
      type: "row",
      children: [
        { type: "tree", view: embedded.tree, size: { pixels: 160 } },
        {
          type: "tabs",
          children: [
            { type: "editor", title: "Code", buffer },
            { type: "editor", title: "Log", buffer: log, focused: focusLog },
          ],
        },
      ],
    },
  });
};
await commands.register("composite.open-views", () => openViews(false));
await commands.register("composite.open-views-log", () => openViews(true));
// Focuses the editor member `index` of the composite through a handle.
const focusMember = (index) => async () => {
  const { snapshot } = await workbench.observe(() => {});
  const tab = snapshot.windows[0].panes.flatMap((pane) => pane.tabs).find((tab) => tab.kind === "composite");
  const editors = [];
  const collect = (node) => { if (node.kind === "editor") editors.push(node); node.children.forEach(collect); };
  collect(tab.root);
  await (await workbench.editor(editors[index].target)).focus();
};
await commands.register("composite.focus-member-0", focusMember(0));
await commands.register("composite.focus-member-1", focusMember(1));
await commands.register("composite.capture", async (context) => {
  check(context.editor !== null && context.buffer !== null, "editor and buffer captured");
  check(context.target.focusedView !== null, "focused view");
});
// A toolbar whose buttons run a command that records what it was given; the
// second button is disabled.
const button = { label: "Press", icon: "arrow-down", command: "composite.toolbar-press", arguments: { n: 1 } };
let pressed = [];
await commands.register("composite.toolbar-press", async (context) => {
  pressed.push(
    context.editor !== null && context.target.viewChain.length === 1 && context.arguments.n === 1,
  );
});
await commands.register("composite.toolbar-expect-one", async () => {
  check(pressed.length === 1 && pressed[0], `one press with the composite as target: ${pressed}`);
});
await commands.register("composite.toolbar-expect-none", async () => {
  check(pressed.length === 0, `no press: ${pressed}`);
});
await commands.register("composite.open-toolbar", async () => {
  const kind = registration ?? (registration = await workbench.registerComposite({ id: "example.view" }));
  const buffer = await buffers.create({ text: "one\n" });
  instance = await kind.open({
    title: "Toolbar",
    layout: { type: "row", children: [{ type: "editor", buffer }] },
    toolbar: [button, { ...button, label: "Off", icon: "lock", disabled: true }],
  });
});
await commands.register("composite.toolbar-toggle", async () => {
  await instance.update({ toolbar: [{ ...button, toggled: true }] });
});
// A button whose command needs an application key context.
await commands.register("composite.toolbar-gated", async () => { pressed.push(true); }, { when: ["toolbar.on"] });
await commands.register("composite.toolbar-gate", () => workbench.setKeyContext("toolbar.on", true));
await commands.register("composite.open-gated-toolbar", async () => {
  const kind = registration ?? (registration = await workbench.registerComposite({ id: "example.view" }));
  const buffer = await buffers.create({ text: "one\n" });
  instance = await kind.open({
    title: "Gated",
    layout: { type: "row", children: [{ type: "editor", buffer }] },
    toolbar: [{ ...button, command: "composite.toolbar-gated" }],
  });
});
await commands.register("composite.toolbar-clear", async () => {
  await instance.update({ toolbar: [] });
});
// Editors on the first document, twice.
await commands.register("composite.open-document", async () => {
  const kind = registration ?? (registration = await workbench.registerComposite({ id: "example.view" }));
  const [document] = await documents.list();
  instance = await kind.open({
    title: "Document",
    layout: { type: "row", children: [
      { type: "editor", document: document.id },
      { type: "editor", document: document.id },
    ] },
  });
});
// Layout updates: a member named by a key keeps its view.
let keyed;
const keyedKind = async () => registration ?? (registration = await workbench.registerComposite({ id: "example.view" }));
await commands.register("composite.open-keyed", async () => {
  const kind = await keyedKind();
  const [a, b, c, d] = await Promise.all(["a\n", "b\n", "c\n", "d\n"].map((text) => buffers.create({ text })));
  keyed = { a, b, c, d };
  instance = await kind.open({
    title: "Keyed",
    layout: { type: "column", children: [
      { type: "editor", key: "a", buffer: a },
      { type: "row", key: "pair", children: [
        { type: "editor", key: "b", buffer: b },
        { type: "editor", key: "c", buffer: c, focused: true },
      ] },
    ] },
  });
});
// `a` and `c` stay in new places, `pair` stays as a column, `b` goes and `d`
// is new; `d` asks for focus, which stays where it was.
await commands.register("composite.relayout", async () => {
  const { a, c, d } = keyed;
  await instance.update({ layout: { type: "row", children: [
    { type: "editor", key: "c", buffer: c },
    { type: "column", key: "pair", children: [
      { type: "editor", key: "a", buffer: a },
      { type: "editor", key: "d", buffer: d, focused: true },
    ] },
  ] } });
});
// The focused `c` goes; `d` is the layout's initial focus.
await commands.register("composite.relayout-drop-focused", async () => {
  const { a, d } = keyed;
  await instance.update({ layout: { type: "row", children: [
    { type: "editor", key: "a", buffer: a },
    { type: "editor", key: "d", buffer: d, focused: true },
  ] } });
});
await commands.register("composite.relayout-drop-focused-default", async () => {
  const { a, d } = keyed;
  await instance.update({ layout: { type: "row", children: [
    { type: "editor", key: "d", buffer: d },
    { type: "editor", key: "a", buffer: a },
  ] } });
});
// `a` keeps its key and shows another buffer; nothing else has a key.
await commands.register("composite.relayout-replace", async () => {
  const { b, d } = keyed;
  await instance.update({ layout: { type: "row", children: [
    { type: "editor", key: "a", buffer: d },
    { type: "editor", buffer: b },
  ] } });
});
await commands.register("composite.relayout-invalid", async () => {
  const { a, b } = keyed;
  const rejected = async (children, message) => {
    try { await instance.update({ layout: { type: "row", children } }); } catch (error) {
      check(error instanceof TypeError, message);
      return;
    }
    throw new Error(message);
  };
  await rejected([{ type: "editor", key: "x", buffer: a }, { type: "editor", key: "x", buffer: b }], "duplicate key");
  await rejected([{ type: "editor", key: "", buffer: a }], "empty key");
  await rejected([{ type: "editor", key: 1, buffer: a }], "key not text");
  await rejected([{ type: "row", key: "g", children: [{ type: "editor", key: "g", buffer: a }] }], "group key reused");
  await rejected([{ type: "row", children: [] }], "no view");
});
// Tabs `x` and `y`, of which `y` is shown after a click; reordered.
await commands.register("composite.open-keyed-tabs", async () => {
  const kind = await keyedKind();
  const [a, b] = await Promise.all(["x\n", "y\n"].map((text) => buffers.create({ text })));
  keyed = { a, b };
  instance = await kind.open({
    title: "Keyed tabs",
    layout: { type: "row", children: [{ type: "tabs", key: "t", children: [
      { type: "editor", key: "x", title: "X", buffer: a },
      { type: "editor", key: "y", title: "Y", buffer: b },
    ] }] },
  });
});
await commands.register("composite.relayout-tabs", async () => {
  const { a, b } = keyed;
  await instance.update({ layout: { type: "row", children: [{ type: "tabs", key: "t", children: [
    { type: "editor", key: "y", title: "Y", buffer: b },
    { type: "editor", key: "x", title: "X", buffer: a },
  ] }] } });
});
// Tabs of the editors named, each closable but `x`, which log what the user
// does to them.
let tabEvents = [];
const closable = (names, selected) => ({ type: "row", children: [{
  type: "tabs", key: "t", selected, change: { command: "composite.tab-changed", arguments: { from: "test" } },
  children: names.map((name) => ({
    type: "editor", key: name, title: name, buffer: keyed[name],
    ...(name === "x" ? {} : { close: { command: "composite.tab-closed", arguments: name } }),
  })),
}] });
let tabNames = [];
await commands.register("composite.open-closable", async () => {
  const kind = await keyedKind();
  const [x, y, z] = await Promise.all(["x", "y", "z"].map((text) => buffers.create({ text })));
  keyed = { x, y, z };
  tabNames = ["x", "y", "z"];
  instance = await kind.open({ title: "Closable", layout: closable(tabNames, "y") });
});
await commands.register("composite.tab-changed", async ({ arguments: args }) => {
  tabEvents.push(`${args.from} shows ${args.choice}`);
});
await commands.register("composite.tab-closed", async ({ arguments: name }) => {
  tabEvents.push(`close ${name}`);
  tabNames = tabNames.filter((other) => other !== name);
  await instance.update({ layout: closable(tabNames) });
});
await commands.register("composite.select-z", () => instance.update({ layout: closable(tabNames, "z") }));
await commands.register("composite.show-events", () => workbench.writeClipboardText(tabEvents.join(", ")));
// A tree and a read-only editor; the update keeps the tree, drops the log
// editor, and adds another editor.
await commands.register("composite.open-keyed-views", async () => {
  const kind = await keyedKind();
  const tree = await workbench.registerView({
    id: "example.keyed-files", title: "Files", embedded: true,
    content: { kind: "tree", provider: { getChildren: () => [{ id: "a", label: "Alpha", collapsibleState: "none" }] } },
  });
  const log = await buffers.create({ text: "log\n", readOnly: true });
  const buffer = await buffers.create({ text: "code\n" });
  keyed = { tree, log, buffer };
  instance = await kind.open({
    title: "Keyed views",
    layout: { type: "row", children: [
      { type: "tree", key: "files", view: tree },
      { type: "editor", key: "log", buffer: log },
    ] },
  });
});
await commands.register("composite.relayout-views", async () => {
  const { tree, buffer } = keyed;
  await instance.update({ layout: { type: "column", children: [
    { type: "editor", buffer },
    { type: "tree", key: "files", view: tree },
  ] } });
});
await commands.register("composite.invalid-layouts", async () => {
  const kind = registration ?? (registration = await workbench.registerComposite({ id: "example.view" }));
  const buffer = await buffers.create();
  const editor = { type: "editor", buffer };
  const rejected = async (layout, message) => {
    try { await kind.open({ title: "x", layout }); } catch (error) {
      check(error instanceof TypeError, message);
      return;
    }
    throw new Error(message);
  };
  await rejected(undefined, "missing layout");
  await rejected(editor, "root editor");
  await rejected({ type: "row", children: [] }, "no editor");
  await rejected({ type: "row", children: [{ type: "column", children: [] }] }, "no editor deep");
  await rejected({ type: "row", children: [{ ...editor, focused: true }, { ...editor, focused: true }] }, "two focused");
  await rejected({ type: "row", children: [{ ...editor, size: { weight: 0 } }] }, "zero weight");
  await rejected({ type: "row", children: [{ ...editor, size: { weight: 1, pixels: 1 } }] }, "two size kinds");
  await rejected({ type: "grid", children: [editor] }, "unknown type");
  await rejected({ type: "tabs", children: [{ ...editor, title: "A" }] }, "root tabs");
  await rejected({ type: "row", children: [{ type: "tabs", children: [editor] }] }, "tab without title");
  await rejected({ type: "row", children: [{ ...editor, title: "A" }] }, "title outside tabs");
  const close = { command: "example.close" };
  await rejected({ type: "row", children: [{ ...editor, close }] }, "close outside tabs");
  await rejected({ type: "row", selected: "a", children: [editor] }, "a row with a selected member");
  const tabs = { type: "tabs", children: [{ ...editor, title: "A", key: "a" }] };
  await rejected({ type: "row", children: [{ ...tabs, selected: "b" }] }, "no member selected");
  await rejected({ type: "row", children: [{ ...tabs, change: { ...close, arguments: "a" } }] }, "change arguments not an object");
  await rejected({ type: "row", children: [{ ...tabs, change: close, children: [{ ...editor, title: "A" }] }] }, "change without keys");
  const plain = await workbench.registerView({
    id: "example.plain", title: "Plain",
    content: { kind: "tree", provider: { getChildren: () => [] } },
  });
  await rejected({ type: "row", children: [{ type: "tree", view: plain }] }, "view not embedded");
  await rejected({ type: "row", children: [{ type: "text", view: plain }] }, "text member");
  await rejected({ type: "row", children: [{ type: "editor", buffer: {} }] }, "foreign buffer");
  const [document] = await documents.list();
  const scratch = await buffers.create({ text: "x" });
  await rejected({ type: "row", children: [{ type: "editor", buffer: scratch, document: document.id }] }, "buffer and document");
  await rejected({ type: "row", children: [{ type: "editor", document: 5 }] }, "document not an ID");
  await rejected({ type: "row", children: [{ ...editor, placeholder: 5 }] }, "placeholder not text");
  const controls = { type: "controls", items: [{ type: "button", label: "Go", command: "composite.control-run" }] };
  await rejected({ type: "row", children: [editor, { ...controls, key: "c" }] }, "controls key");
  await rejected({ type: "row", children: [editor, { ...controls, size: { weight: 1 } }] }, "controls size");
  await rejected({ type: "row", children: [editor, { ...controls, focused: true }] }, "controls focus");
  await rejected({ type: "row", children: [{ type: "tabs", children: [{ ...controls, title: "C" }] }] }, "controls in tabs");
  await rejected({ type: "row", children: [editor, { type: "controls", items: [{ type: "slider" }] }] }, "unknown control");
  await rejected({ type: "row", children: [editor, { type: "controls", items: [{ type: "button", label: "Go" }] }] }, "control without command");
  await rejected({ type: "row", children: [editor, { type: "controls", items: [{ type: "button", label: "Go", command: "x", checked: true }] }] }, "button checked");
  await rejected({ type: "row", children: [editor, { type: "controls", items: [{ type: "checkbox", label: "Go", command: "x", checked: "yes" }] }] }, "checked not boolean");
  await rejected({ type: "row", children: [controls] }, "only controls");
  await expectCode(
    () => kind.open({ title: "x", layout: { type: "row", children: [{ type: "editor", document: "nope" }] } }),
    "DocumentNotFound",
  );
});
// An editor with a placeholder over controls whose commands record a click.
let clicks = [];
await commands.register("composite.control-run", async (context) => {
  clicks.push(context.editor !== null ? context.arguments : "no editor");
});
await commands.register("composite.control-expect-none", async () => {
  check(clicks.length === 0, `no click: ${JSON.stringify(clicks)}`);
});
await commands.register("composite.control-expect-box-go", async () => {
  check(JSON.stringify(clicks) === '["box","go"]', `clicks: ${JSON.stringify(clicks)}`);
});
const controlItems = (checked) => [
  { type: "checkbox", label: "Box", checked, command: "composite.control-run", arguments: "box", tooltip: "Tick" },
  { type: "button", label: "Go", primary: true, command: "composite.control-run", arguments: "go" },
  { type: "button", label: "Off", disabled: true, command: "composite.control-run", arguments: "off" },
];
await commands.register("composite.open-controls", async () => {
  const kind = registration ?? (registration = await workbench.registerComposite({ id: "example.view" }));
  const buffer = await buffers.create();
  instance = await kind.open({
    title: "Controls",
    layout: { type: "column", children: [
      { type: "editor", key: "message", buffer, placeholder: "Message" },
      { type: "controls", items: controlItems(false) },
    ] },
  });
  keyed = { buffer };
});
// A form: a text field over a checkbox and a button that has focus on open.
let formPresses = [];
await commands.register("composite.form-run", async (context) => { formPresses.push(context.arguments); });
await commands.register("composite.form-expect-box-go", async () => {
  check(JSON.stringify(formPresses) === '["box","go"]', `pressed: ${JSON.stringify(formPresses)}`);
});
await commands.register("composite.open-form", async () => {
  const kind = registration ?? (registration = await workbench.registerComposite({ id: "example.view" }));
  const buffer = await buffers.create();
  instance = await kind.open({
    title: "Form",
    layout: { type: "column", children: [
      { type: "editor", key: "name", buffer, frame: true },
      { type: "controls", items: [
        { type: "label", text: "Options" },
        { type: "checkbox", label: "Box", command: "composite.form-run", arguments: "box" },
        { type: "button", label: "Go", primary: true, focused: true, command: "composite.form-run", arguments: "go" },
      ] },
    ] },
  });
});
await commands.register("composite.controls-update", async () => {
  await instance.update({ layout: { type: "column", children: [
    { type: "editor", key: "message", buffer: keyed.buffer, placeholder: "Changed" },
    { type: "controls", items: controlItems(true) },
  ] } });
});
await commands.register("composite.update", async () => {
  await instance.update({ title: "Renamed", resource: "file:///a.txt" });
  await expectCode(() => instance.update({ resource: "not a uri" }), "InvalidUri");
});
await commands.register("composite.clear", async () => {
  await instance.update({ icon: null, resource: null });
});
await commands.register("composite.close", async () => {
  check((await instance.close()).kind === "closed", "closed");
  check((await instance.close()).kind === "closed", "closed again");
  await expectCode(() => instance.update({ title: "Late" }), "InvalidTarget");
});
// Two editors of a hundred lines, the second with ten more at line 10, linked.
const hundred = (from, to) => Array.from({ length: to - from }, (_, line) => `line ${from + line}\n`).join("");
// An invalid link is a TypeError, which has no code, or a host error with one.
const expectLinkError = async (operation, code) => {
  try { await operation(); } catch (error) {
    if (code === undefined ? error instanceof TypeError : error.code === code) return;
    throw error;
  }
  throw new Error(`expected ${code ?? "TypeError"}`);
};
const insertion = [{ first: { start: 10, end: 10 }, second: { start: 10, end: 20 } }];
await commands.register("composite.open-linked", async () => {
  const kind = await keyedKind();
  const first = await buffers.create({ text: hundred(0, 100) });
  const second = await buffers.create({ text: hundred(0, 10) + hundred(200, 210) + hundred(10, 100) });
  keyed = { first, second };
  instance = await kind.open({
    title: "Linked",
    layout: { type: "row", children: [
      { type: "editor", key: "first", buffer: first },
      { type: "column", key: "group", children: [{ type: "editor", key: "second", buffer: second }] },
    ] },
    scrollLink: { first: "first", second: "second", map: insertion },
  });
});
await commands.register("composite.open-leading-insertion", async () => {
  const kind = await keyedKind();
  const first = await buffers.create({ text: hundred(0, 100) });
  const second = await buffers.create({ text: hundred(200, 210) + hundred(0, 100) });
  keyed = { first, second };
  instance = await kind.open({
    title: "Leading",
    layout: { type: "row", children: [
      { type: "editor", key: "first", buffer: first },
      { type: "editor", key: "second", buffer: second },
    ] },
    scrollLink: { first: "first", second: "second", map: [{ first: { start: 0, end: 0 }, second: { start: 0, end: 10 } }] },
  });
});
await commands.register("composite.open-growing", async () => {
  const kind = await keyedKind();
  const first = await buffers.create({ text: "" });
  const second = await buffers.create({ text: hundred(0, 100) });
  keyed = { first, second };
  instance = await kind.open({
    title: "Growing",
    layout: { type: "row", children: [
      { type: "editor", key: "first", buffer: first },
      { type: "editor", key: "second", buffer: second },
    ] },
    scrollLink: { first: "first", second: "second", map: [{ first: { start: 0, end: 0 }, second: { start: 0, end: 100 } }] },
  });
});
await commands.register("composite.grow-first", async () => {
  await keyed.first.setText(hundred(0, 100));
  await instance.update({ scrollLink: { first: "first", second: "second", map: [] } });
});
await commands.register("composite.link-map", async () => {
  await instance.update({ scrollLink: { first: "first", second: "second", map: [] } });
});
await commands.register("composite.unlink", async () => {
  await instance.update({ scrollLink: null });
});
await commands.register("composite.link-kept-by-other-updates", async () => {
  await instance.update({ title: "Renamed" });
});
await commands.register("composite.invalid-links", async () => {
  const link = (first, second, map = []) => ({ first, second, map });
  const bad = async (scrollLink, code) => {
    await expectLinkError(() => instance.update({ scrollLink }), code);
  };
  await bad(link("first", "first"), undefined);
  await bad(link("first", "nope"), "InvalidTarget");
  await bad(link("first", "second", [{ first: { start: 3, end: 2 }, second: { start: 0, end: 1 } }]), undefined);
  await bad(link("first", "second", [
    { first: { start: 0, end: 5 }, second: { start: 0, end: 5 } },
    { first: { start: 4, end: 6 }, second: { start: 5, end: 6 } },
  ]), undefined);
  // The group's key names a member that is not an editor.
  await bad(link("first", "group"), "InvalidTarget");
  // A layout without a linked key is refused while the link stays.
  const scratch = await buffers.create();
  await expectLinkError(() => instance.update({ layout: { type: "row", children: [
    { type: "editor", key: "first", buffer: keyed.first },
    { type: "editor", buffer: scratch },
  ] } }), "InvalidTarget");
});
// Two editors with a connector between them.
const connected = (links) => ({ type: "row", children: [
  { type: "editor", key: "left", buffer: keyed.left },
  { type: "connector", first: "left", second: "right", links },
  { type: "editor", key: "right", buffer: keyed.right },
] });
const modified = { first: { start: 1, end: 2 }, second: { start: 1, end: 4 }, color: "diff.modified.background" };
await commands.register("composite.open-connected", async () => {
  const kind = await keyedKind();
  const [left, right] = await Promise.all([buffers.create({ text: "a\nb\n" }), buffers.create({ text: "a\nx\ny\nz\n" })]);
  keyed = { left, right };
  instance = await kind.open({ title: "Connected", layout: connected([modified]) });
});
// A connector whose band has an arrow at each edge, whose clicks record their arguments.
let strip = [];
await commands.register("composite.strip-run", async (context) => { strip.push(context.arguments); });
await commands.register("composite.open-connected-actions", async () => {
  const kind = await keyedKind();
  const [left, right] = await Promise.all([buffers.create({ text: "a\nb\n" }), buffers.create({ text: "a\nx\ny\nz\n" })]);
  keyed = { left, right };
  strip = [];
  const actions = [
    { edge: "first", icon: "file", label: "Right", command: "composite.strip-run", arguments: { to: "right" } },
    { edge: "second", icon: "file", label: "Left", command: "composite.strip-run", arguments: { to: "left" } },
  ];
  instance = await kind.open({ title: "Connected", layout: connected([{ ...modified, actions }]) });
});
await commands.register("composite.strip-expect-none", async () => {
  check(strip.length === 0, `strip: ${JSON.stringify(strip)}`);
});
await commands.register("composite.strip-expect-right-left", async () => {
  check(JSON.stringify(strip) === '[{"to":"right"},{"to":"left"}]', `strip: ${JSON.stringify(strip)}`);
});
await commands.register("composite.reconnect", async () => {
  await instance.update({ layout: connected([modified, { ...modified, color: "diff.added.background" }]) });
});
await commands.register("composite.invalid-connectors", async () => {
  const editors = [
    { type: "editor", key: "left", buffer: keyed.left },
    { type: "editor", key: "right", buffer: keyed.right },
  ];
  const bad = async (layout) => {
    await expectLinkError(() => instance.update({ layout: { type: "row", children: layout } }), undefined);
  };
  const connector = (first, second, extra = {}) => ({ type: "connector", first, second, links: [], ...extra });
  await bad([...editors, connector("left", "left")]);
  await bad([...editors, connector("left", "nope")]);
  await bad([...editors, connector("left", "right", { key: "strip" })]);
  await bad([...editors, connector("left", "right", { focused: true })]);
  await bad([{ type: "tabs", children: [
    { type: "editor", key: "left", title: "L", buffer: keyed.left },
    { type: "editor", key: "right", title: "R", buffer: keyed.right },
    connector("left", "right", { title: "C" }),
  ] }]);
  await bad([...editors, { ...connector("left", "right"), links: [{ first: { start: 2, end: 1 }, second: { start: 0, end: 1 }, color: "x" }] }]);
  await bad([...editors, { ...connector("left", "right"), links: [{ first: { start: 0, end: 1 }, second: { start: 0, end: 1 } }] }]);
  const action = { edge: "first", icon: "file", label: "Go", command: "x" };
  await bad([...editors, { ...connector("left", "right"), links: [{ ...modified, actions: [action, action] }] }]);
  await bad([...editors, { ...connector("left", "right"), links: [{ ...modified, actions: [{ ...action, edge: "middle" }] }] }]);
});
// Preview composites: each opens as the pane's preview, and the instances
// stay in `previews` to see which the next one replaced.
let previews = [];
await commands.register("composite.preview-open", async () => {
  const kind = registration ?? (registration = await workbench.registerComposite({ id: "example.view" }));
  const buffer = await buffers.create({ text: "preview\n" });
  previews.push(await kind.open({
    title: `Preview ${previews.length}`,
    preview: true,
    layout: { type: "row", children: [{ type: "editor", buffer }] },
  }));
});
// A preview composite on a document only it shows.
await commands.register("composite.preview-document", async () => {
  const kind = registration ?? (registration = await workbench.registerComposite({ id: "example.view" }));
  const made = await documents.createUntitled();
  previews.push(await kind.open({
    title: `Preview ${previews.length}`,
    preview: true,
    layout: { type: "row", children: [{ type: "editor", document: made.document.id }] },
  }));
  await workbench.close(made.presentation.target);
});
await commands.register("composite.preview-keep", async () => {
  await previews[previews.length - 1].keep();
  await previews[previews.length - 1].keep();
});
await commands.register("composite.expect-open-after-move", async () => {
  const instance = previews[0];
  if ((await instance.currentTarget()) === null) throw new Error("closed by the move");
  await instance.update({ title: "Moved" });
  await instance.keep();
});
await commands.register("composite.expect-closed", async () => {
  const instance = previews[0];
  const outcome = await instance.close();
  if (outcome.kind !== "closed") throw new Error("outcome " + outcome.kind);
  await expectCode(() => instance.keep(), "InvalidTarget");
  if ((await instance.currentTarget()) !== null) throw new Error("still open");
});
await commands.register("composite.preview-activate", async () => {
  await previews[0].activate();
});
await commands.register("composite.preview-expect-replaced", async () => {
  await expectCode(() => previews[0].update({ title: "Late" }), "InvalidTarget");
  await previews[1].update({ title: "Current" });
  await expectCode(() => previews[0].keep(), "InvalidTarget");
  const buffer = await buffers.create({ text: "x\n" });
  try {
    await registration.open({ title: "Bad", preview: "yes", layout: { type: "row", children: [{ type: "editor", buffer }] } });
    throw new Error("accepted");
  } catch (error) { if (!(error instanceof TypeError)) throw error; }
});
await commands.register("composite.dispose-registration", async () => {
  await registration[Symbol.asyncDispose]();
  registration = undefined;
});
"#;

fn load(
    cx: &mut TestAppContext,
) -> (
    Entity<crate::app::extensions::host::ProductExtensionHost>,
    knot_protocol::ExtensionKey,
) {
    use knot_protocol::{ExtensionId, ExtensionKey, ExtensionLifecycleId};
    let host = cx.update(crate::app::extensions::host::install);
    let key = ExtensionKey::new(ExtensionId::new(731), ExtensionLifecycleId::new(1));
    host.update(cx, |host, cx| {
        let execution = host.load_test_source(key, SOURCE).unwrap();
        cx.spawn(async move |_, _| execution.await.unwrap())
            .detach();
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve("composite.dispose-registration")
            .is_ok()
    });
    (host, key)
}

fn run(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    name: &'static str,
    cx: &mut TestAppContext,
) {
    let execution = dispatch_product_command(window, native_window, name, cx);
    assert_eq!(
        wait_for_command(execution, cx),
        CommandOutcome::Completed,
        "{name}"
    );
    settle(cx);
}

/// Run `name` from the document's tab and then select the composite's, as an
/// update that removes the view a command ran in would leave that command's
/// target gone.
fn run_elsewhere(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    name: &'static str,
    cx: &mut TestAppContext,
) {
    focus_document_tab(window, cx);
    run(window, native_window, name, cx);
    window.update(cx, |window, cx| {
        window.workbench.update(cx, |workbench, _| {
            let pane = workbench.focused_pane_id().unwrap();
            let composite = workbench
                .tabs()
                .find(|tab| matches!(tab.surface_id(), TabSurfaceId::Composite(_)))
                .unwrap()
                .id();
            workbench.activate_tab(pane, composite);
        });
        window.focus_active_surface(cx);
    });
    settle(cx);
}

fn focus_document_tab(window: &Entity<KnotWindow>, cx: &mut TestAppContext) {
    window.update(cx, |window, cx| {
        window.workbench.update(cx, |workbench, _| {
            let pane = workbench.focused_pane_id().unwrap();
            let first = workbench.tabs().next().unwrap().id();
            workbench.activate_tab(pane, first);
        });
        window.focus_active_surface(cx);
    });
}

fn active_tab_is_composite(window: &Entity<KnotWindow>, cx: &TestAppContext) -> bool {
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let pane = workbench
            .center_pane()
            .and_then(|pane| workbench.pane(pane))
            .unwrap();
        pane.tabs()
            .iter()
            .find(|tab| tab.id() == pane.active_tab_id())
            .is_some_and(|tab| matches!(tab.surface_id(), TabSurfaceId::Composite(_)))
    })
}

fn composite_tabs(window: &Entity<KnotWindow>, cx: &TestAppContext) -> usize {
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        workbench
            .tabs()
            .filter(|tab| matches!(tab.surface_id(), TabSurfaceId::Composite(_)))
            .count()
    })
}

/// The shown tab of the first composite view.
fn tab_state(
    window: &Entity<KnotWindow>,
    cx: &TestAppContext,
) -> crate::app::composite_view::CompositeTab {
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench
            .tabs()
            .find(|tab| matches!(tab.surface_id(), TabSurfaceId::Composite(_)))
            .unwrap();
        workbench
            .composite_view(tab)
            .unwrap()
            .read(cx)
            .tab()
            .clone()
    })
}

pub(super) fn info(window: &Entity<KnotWindow>, cx: &TestAppContext) -> knot_protocol::WindowInfo {
    cx.read(|cx| {
        window.read(cx).application_window(
            window.entity_id(),
            &std::collections::HashMap::new(),
            cx,
        )
    })
}

fn window_with_extension(
    cx: &mut TestAppContext,
) -> (
    Entity<KnotWindow>,
    gpui::AnyWindowHandle,
    Entity<crate::app::extensions::host::ProductExtensionHost>,
    knot_protocol::ExtensionKey,
) {
    let documents = install_globals(cx);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    let (host, key) = load(cx);
    (window, native_window, host, key)
}

#[gpui::test]
fn an_extension_opens_a_composite_with_an_editor_in_its_view_tree(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open", cx);
    assert_eq!(composite_tabs(&window, cx), 1);

    let info = info(&window, cx);
    let tab = info
        .panes
        .iter()
        .flat_map(|pane| &pane.tabs)
        .find(|tab| tab.kind == SurfaceKind::Composite)
        .unwrap();
    assert_eq!(tab.root.kind, "composite");
    assert_eq!(tab.root.children.len(), 1);
    let editor = &tab.root.children[0];
    assert_eq!(editor.kind, "editor");
    assert_eq!(editor.document, None);
    assert_eq!(editor.read_only, Some(false));
    // The new tab has focus, so the editor is the focused and status view.
    assert_eq!(info.focused_view.as_ref(), Some(&editor.target));
    assert_eq!(info.status_view, info.focused_view);

    let text = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench.focused_pane().unwrap().active_tab();
        let composite = workbench.composite_view(tab).unwrap();
        composite.read(cx).leaves()[0]
            .editor()
            .unwrap()
            .read(cx)
            .model()
            .read(cx)
            .text()
    });
    assert_eq!(text, "one\ntwo\n");
}

#[gpui::test]
fn an_extension_opens_editors_on_a_document_and_the_composite_is_one_view_of_it(
    cx: &mut TestAppContext,
) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-document", cx);
    let document = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        workbench.tabs().next().unwrap().document_id().unwrap()
    });
    cx.read(|cx| {
        assert_eq!(window.read(cx).workbench.read(cx).view_count(document), 2);
    });
    let info = info(&window, cx);
    let tab = info
        .panes
        .iter()
        .flat_map(|pane| &pane.tabs)
        .find(|tab| tab.kind == SurfaceKind::Composite)
        .unwrap();
    assert_eq!(tab.root.children.len(), 2);
    for editor in &tab.root.children {
        assert_eq!(editor.kind, "editor");
        assert!(editor.document.is_some());
        assert_eq!(editor.read_only, Some(false));
    }
}

#[gpui::test]
async fn closing_the_final_dirty_view_of_a_document_through_its_composite_prompts(
    cx: &mut TestAppContext,
) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-document", cx);
    let (document, model) = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let document = workbench.tabs().next().unwrap().document_id().unwrap();
        let model = KnotWindow::documents(cx)
            .read(cx)
            .get(document)
            .unwrap()
            .model()
            .clone();
        (document, model)
    });
    model.update(cx, |model, _| model.replace(0..0, "one\n").unwrap());
    // Close the document's own tab first: the composite still views it.
    focus_document_tab(&window, cx);
    let execution = dispatch_product_command(&window, native_window, CLOSE_TAB_COMMAND, cx);
    assert_eq!(
        execution.completion.await.unwrap(),
        CommandOutcome::Completed
    );
    assert!(!cx.has_pending_prompt());
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        assert_eq!(workbench.view_count(document), 1);
        assert!(
            workbench
                .focused_pane()
                .unwrap()
                .active_tab()
                .document_id()
                .is_none()
        );
    });

    // Closing the composite, the last view, asks about the dirty document.
    let execution = dispatch_product_command(&window, native_window, CLOSE_TAB_COMMAND, cx);
    settle(cx);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    assert_eq!(
        execution.completion.await.unwrap(),
        CommandOutcome::Cancelled
    );
    let execution = dispatch_product_command(&window, native_window, CLOSE_TAB_COMMAND, cx);
    settle(cx);
    cx.simulate_prompt_answer("Don't Save");
    assert_eq!(
        execution.completion.await.unwrap(),
        CommandOutcome::Completed
    );
    cx.read(|cx| {
        assert!(KnotWindow::documents(cx).read(cx).get(document).is_none());
    });
}

#[gpui::test]
fn the_tab_title_icon_and_resource_follow_updates(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open", cx);
    let shown = tab_state(&window, cx);
    assert_eq!(shown.title, "Example");
    assert_eq!(
        shown.icon,
        Some(knot_protocol::IconRef::Name("file".into()))
    );
    assert_eq!(shown.resource, None);

    run(&window, native_window, "composite.update", cx);
    let shown = tab_state(&window, cx);
    assert_eq!(shown.title, "Renamed");
    assert_eq!(
        shown.icon,
        Some(knot_protocol::IconRef::Name("file".into()))
    );
    assert_eq!(
        shown.resource.as_ref().map(ToString::to_string).as_deref(),
        Some("file:///a.txt")
    );

    run(&window, native_window, "composite.clear", cx);
    let shown = tab_state(&window, cx);
    assert_eq!((shown.icon, shown.resource), (None, None));
}

#[gpui::test]
fn closing_disposing_and_unloading_end_the_tab(cx: &mut TestAppContext) {
    let (window, native_window, host, key) = window_with_extension(cx);
    run(&window, native_window, "composite.open", cx);
    // A tab the package closes itself, from the document's tab since a
    // command captured in the composite would end with it.
    focus_document_tab(&window, cx);
    run(&window, native_window, "composite.close", cx);
    assert_eq!(composite_tabs(&window, cx), 0);

    // Disposing the registration closes its instances and frees the kind.
    run(&window, native_window, "composite.open", cx);
    assert_eq!(composite_tabs(&window, cx), 1);
    focus_document_tab(&window, cx);
    run(&window, native_window, "composite.dispose-registration", cx);
    assert_eq!(composite_tabs(&window, cx), 0);

    run(&window, native_window, "composite.open", cx);
    assert_eq!(composite_tabs(&window, cx), 1);
    host.update(cx, |host, cx| host.unload(key, cx).unwrap());
    settle(cx);
    assert_eq!(composite_tabs(&window, cx), 0);
}

fn document_count(cx: &TestAppContext) -> usize {
    cx.read(|cx| {
        cx.global::<ApplicationDocuments>()
            .0
            .read(cx)
            .documents()
            .count()
    })
}

#[gpui::test]
fn a_preview_composite_is_replaced_by_the_next_preview_and_released(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run_elsewhere(&window, native_window, "composite.preview-open", cx);
    run_elsewhere(&window, native_window, "composite.preview-open", cx);
    assert_eq!(composite_tabs(&window, cx), 1);
    assert_eq!(tab_state(&window, cx).title, "Preview 1");
    // The first instance's owner sees its tab closed.
    focus_document_tab(&window, cx);
    run(
        &window,
        native_window,
        "composite.preview-expect-replaced",
        cx,
    );

    // A document preview replaces it in turn.
    cx.update(|cx| {
        window.update(cx, |window, cx| {
            let document = window
                .workbench
                .read(cx)
                .tabs()
                .next()
                .unwrap()
                .document_id();
            let model = KnotWindow::documents(cx)
                .read(cx)
                .get(document.unwrap())
                .unwrap()
                .model()
                .clone();
            window.workbench.update(cx, |workbench, cx| {
                let (_, _, replaced) =
                    workbench.open_preview_in_center(document.unwrap(), model, cx);
                assert!(matches!(replaced, Some(TabSurfaceId::Composite(_))));
            });
        })
    });
    assert_eq!(composite_tabs(&window, cx), 0);
}

#[gpui::test]
fn replacing_a_preview_composite_closes_the_documents_only_it_showed(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run_elsewhere(&window, native_window, "composite.preview-document", cx);
    assert_eq!(document_count(cx), 2);
    run_elsewhere(&window, native_window, "composite.preview-open", cx);
    assert_eq!(composite_tabs(&window, cx), 1);
    assert_eq!(document_count(cx), 1);
}

#[gpui::test]
fn editing_through_a_preview_composite_keeps_it(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run_elsewhere(&window, native_window, "composite.preview-document", cx);
    let model = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench
            .tabs()
            .find(|tab| matches!(tab.surface_id(), TabSurfaceId::Composite(_)))
            .unwrap();
        let document = workbench.shown_documents(tab)[0];
        cx.global::<ApplicationDocuments>()
            .0
            .read(cx)
            .get(document)
            .unwrap()
            .model()
            .clone()
    });
    model.update(cx, |model, cx| {
        model.replace(0..0, "edited ").unwrap();
        cx.notify();
    });
    let leaf = leaf_of(&window, 0, cx);
    cx.update(|cx| {
        let editor = leaf.editor().unwrap().read(cx).editor().clone();
        editor.update(cx, |_, cx| cx.notify());
    });
    settle(cx);
    run_elsewhere(&window, native_window, "composite.preview-open", cx);
    assert_eq!(composite_tabs(&window, cx), 2);
}

#[gpui::test]
fn keep_makes_a_preview_composite_regular(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run_elsewhere(&window, native_window, "composite.preview-open", cx);
    focus_document_tab(&window, cx);
    run(&window, native_window, "composite.preview-keep", cx);
    run_elsewhere(&window, native_window, "composite.preview-open", cx);
    assert_eq!(composite_tabs(&window, cx), 2);
}

#[gpui::test]
fn activate_shows_a_composite_tab_behind_the_active_one(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run_elsewhere(&window, native_window, "composite.preview-open", cx);
    focus_document_tab(&window, cx);
    assert_eq!(tab_state(&window, cx).title, "Preview 0");
    assert!(!active_tab_is_composite(&window, cx));
    run(&window, native_window, "composite.preview-activate", cx);
    assert!(active_tab_is_composite(&window, cx));
}

#[gpui::test]
fn a_composite_instance_follows_its_tab_to_another_pane(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run_elsewhere(&window, native_window, "composite.preview-open", cx);
    focus_document_tab(&window, cx);
    run(&window, native_window, "composite.preview-activate", cx);
    run(&window, native_window, "workbench.move-tab-left", cx);
    assert_eq!(tab_state(&window, cx).title, "Preview 0");
    run(
        &window,
        native_window,
        "composite.expect-open-after-move",
        cx,
    );
    assert_eq!(tab_state(&window, cx).title, "Moved");
    window.update(cx, |window, cx| {
        window.workbench.update(cx, |workbench, _| {
            let pane = workbench
                .panes()
                .iter()
                .find(|pane| {
                    pane.tabs()
                        .iter()
                        .any(|tab| matches!(tab.surface_id(), TabSurfaceId::Document(_)))
                })
                .unwrap()
                .id();
            workbench.focus_pane(pane);
        });
        window.focus_active_surface(cx);
    });
    settle(cx);
    run(&window, native_window, "composite.expect-closed", cx);
    assert_eq!(composite_tabs(&window, cx), 0);
}

#[gpui::test]
fn previews_off_opens_regular_composite_tabs(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    let mut settings = crate::app::settings::SettingsStore::default();
    settings
        .set(
            crate::app::settings::WORKBENCH_PREVIEW_TABS,
            false.into(),
            Default::default(),
        )
        .unwrap();
    cx.set_global(crate::app::settings::ApplicationSettings(settings));
    run_elsewhere(&window, native_window, "composite.preview-open", cx);
    run_elsewhere(&window, native_window, "composite.preview-open", cx);
    assert_eq!(composite_tabs(&window, cx), 2);
}

fn composite_root(info: &knot_protocol::WindowInfo) -> &knot_protocol::ViewNodeInfo {
    &info
        .panes
        .iter()
        .flat_map(|pane| &pane.tabs)
        .find(|tab| tab.kind == SurfaceKind::Composite)
        .unwrap()
        .root
}

/// Move focus into the `index`th editor of the focused composite, as a click
/// in it would: the test window has no platform to report focus.
fn focus_leaf(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    index: usize,
    cx: &mut TestAppContext,
) {
    let view = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench.focused_pane().unwrap().active_tab();
        workbench.composite_view(tab).unwrap().clone()
    });
    let handle = cx.read(|cx| view.read(cx).leaves()[index].focus_handle(cx));
    view.update(cx, |view, cx| view.set_focused_leaf(index, cx));
    cx.update_window(native_window, |_, native_window, cx| {
        handle.focus(native_window, cx);
        focus_view(&handle, native_window, cx);
    })
    .unwrap();
    settle(cx);
}

/// The text of the editor that commands act on in the focused tab.
fn command_text(window: &Entity<KnotWindow>, cx: &TestAppContext) -> String {
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        match workbench.focused_command_view().unwrap() {
            crate::app::workbench::CommandView::Editor(editor) => {
                editor.read(cx).model().read(cx).text()
            }
            _ => panic!("a composite's command view is an editor"),
        }
    })
}

#[gpui::test]
fn rows_and_columns_nest_as_composite_views_and_the_layout_names_the_focus(
    cx: &mut TestAppContext,
) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-nested", cx);
    let info = info(&window, cx);
    let root = composite_root(&info);
    assert_eq!(root.kind, "composite");
    assert_eq!(root.children.len(), 2);
    assert_eq!(root.children[0].kind, "editor");
    let nested = &root.children[1];
    assert_eq!(nested.kind, "composite");
    assert_eq!(
        nested
            .children
            .iter()
            .map(|c| c.kind.as_str())
            .collect::<Vec<_>>(),
        ["editor", "editor"]
    );
    // Every view has its own identity.
    let mut identities = vec![&root.target, &root.children[0].target, &nested.target];
    identities.extend(nested.children.iter().map(|c| &c.target));
    for (index, identity) in identities.iter().enumerate() {
        assert!(!identities[..index].contains(identity));
    }
    // The layout names the last editor, which is where the caret is.
    assert_eq!(info.focused_view.as_ref(), Some(&nested.children[1].target));
    assert_eq!(command_text(&window, cx), "c\n");
}

#[gpui::test]
fn focusing_a_composite_editor_selects_its_tab_and_makes_it_the_focused_member(
    cx: &mut TestAppContext,
) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-nested", cx);
    focus_document_tab(&window, cx);
    assert!(!active_tab_is_composite(&window, cx));
    run(&window, native_window, "composite.focus-member-1", cx);
    assert!(active_tab_is_composite(&window, cx));
    let now = info(&window, cx);
    assert_eq!(
        now.focused_view.as_ref(),
        Some(&composite_root(&now).children[1].children[0].target)
    );
    assert_eq!(command_text(&window, cx), "b\n");

    focus_document_tab(&window, cx);
    run(&window, native_window, "composite.focus-member-0", cx);
    let now = info(&window, cx);
    assert_eq!(
        now.focused_view.as_ref(),
        Some(&composite_root(&now).children[0].target)
    );
    assert_eq!(command_text(&window, cx), "a\n");
}

#[gpui::test]
fn the_window_follows_the_document_of_the_focused_editor(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-nested", cx);
    let followed = |window: &Entity<KnotWindow>, cx: &TestAppContext| {
        cx.read(|cx| {
            let window = window.read(cx);
            let documents = cx.global::<ApplicationDocuments>().0.read(cx);
            let document = |text: &str| {
                documents
                    .documents()
                    .find(|document| document.model().read(cx).text() == text)
                    .map(|document| document.identity())
            };
            (window.focus_document, document("a\n"), document("b\n"))
        })
    };
    focus_leaf(&window, native_window, 1, cx);
    let (focused, _, b) = followed(&window, cx);
    assert_eq!(focused, b);
    focus_leaf(&window, native_window, 0, cx);
    let (focused, a, _) = followed(&window, cx);
    assert_eq!(focused, a);
}

#[gpui::test]
fn the_first_editor_has_focus_when_the_layout_names_none(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-default", cx);
    let info = info(&window, cx);
    let first = &composite_root(&info).children[0].children[0];
    assert_eq!(first.kind, "editor");
    assert_eq!(info.focused_view.as_ref(), Some(&first.target));
    assert_eq!(command_text(&window, cx), "a\n");
}

#[gpui::test]
fn focus_moves_between_editors_and_reselecting_the_tab_restores_the_last(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-nested", cx);
    focus_leaf(&window, native_window, 1, cx);
    let info_now = info(&window, cx);
    let root = composite_root(&info_now);
    assert_eq!(
        info_now.focused_view.as_ref(),
        Some(&root.children[1].children[0].target)
    );
    assert_eq!(command_text(&window, cx), "b\n");
    // A command captures the focused editor, as find needs.
    run(&window, native_window, "composite.capture", cx);

    focus_leaf(&window, native_window, 0, cx);
    let info_now = info(&window, cx);
    assert_eq!(
        info_now.focused_view.as_ref(),
        Some(&composite_root(&info_now).children[0].target)
    );

    // Leave the tab and select it again.
    focus_document_tab(&window, cx);
    assert_ne!(command_text(&window, cx), "a\n");
    window.update(cx, |window, cx| {
        window.workbench.update(cx, |workbench, _| {
            let pane = workbench.focused_pane_id().unwrap();
            let composite = workbench
                .tabs()
                .find(|tab| matches!(tab.surface_id(), TabSurfaceId::Composite(_)))
                .unwrap()
                .id();
            workbench.activate_tab(pane, composite);
        });
        window.focus_active_surface(cx);
    });
    settle(cx);
    let info_now = info(&window, cx);
    assert_eq!(
        info_now.focused_view.as_ref(),
        Some(&composite_root(&info_now).children[0].target)
    );
    assert_eq!(command_text(&window, cx), "a\n");
}

#[gpui::test]
fn a_layout_that_is_not_valid_is_a_type_error(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.invalid-layouts", cx);
    assert_eq!(composite_tabs(&window, cx), 0);
}

/// The focused composite's view of the `index`th leaf in layout order.
fn leaf_of(
    window: &Entity<KnotWindow>,
    index: usize,
    cx: &TestAppContext,
) -> crate::app::view_layout::Leaf {
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench.focused_pane().unwrap().active_tab();
        workbench.composite_view(tab).unwrap().read(cx).leaves()[index].clone()
    })
}

/// Show the `index`th member of the composite's only tabs group and move
/// focus into it, as clicking its title would.
fn select_tab(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    index: usize,
    cx: &mut TestAppContext,
) {
    // The tabs follow the tree and the editor in layout order.
    select_tab_in(window, native_window, 0, index, cx);
}

/// Show the `index`th member of the composite's `group`th tabs group and move
/// focus into it; the group's members are the first views in layout order,
/// after `group`'s... one view when the group follows a tree.
fn select_tab_in(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    group: usize,
    index: usize,
    cx: &mut TestAppContext,
) {
    let view = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench.focused_pane().unwrap().active_tab();
        workbench.composite_view(tab).unwrap().clone()
    });
    view.update(cx, |view, cx| view.select_tab(group, index, cx))
        .unwrap();
    let before = if group == 0 && cx.read(|cx| view.read(cx).leaves().len()) > 2 {
        1
    } else {
        0
    };
    focus_leaf(window, native_window, before + index, cx);
}

fn command_view_kind(window: &Entity<KnotWindow>, cx: &TestAppContext) -> &'static str {
    use crate::app::workbench::{CommandView, ExtensionView};
    cx.read(|cx| {
        match window
            .read(cx)
            .workbench
            .read(cx)
            .focused_command_view()
            .unwrap()
        {
            CommandView::Editor(_) => "editor",
            CommandView::Extension(ExtensionView::Tree(_)) => "tree",
            CommandView::Extension(ExtensionView::Layout(..)) => "layout",
            CommandView::Terminal(_) => "terminal",
            CommandView::Web(_) => "web",
            CommandView::Controls(_) => "controls",
        }
    })
}

#[gpui::test]
fn trees_and_editors_are_views_beside_tabs_of_views(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-views", cx);
    // An embedded view has no tool window.
    assert!(
        cx.read(crate::app::extensions::host::view_definitions)
            .is_empty()
    );

    let info = info(&window, cx);
    let root = composite_root(&info);
    assert_eq!(root.children[0].kind, "tree");
    let tabs = &root.children[1];
    assert_eq!(tabs.kind, "composite");
    assert_eq!(
        tabs.children
            .iter()
            .map(|c| c.kind.as_str())
            .collect::<Vec<_>>(),
        ["editor", "editor"]
    );
    // The first view has focus, and it is not an editor.
    assert_eq!(info.focused_view.as_ref(), Some(&root.children[0].target));
    assert_eq!(info.status_view, None);
    assert_eq!(command_view_kind(&window, cx), "tree");

    // The provider filled the tree, and the log editor has its text.
    let crate::app::view_layout::Leaf::Tree(tree) = leaf_of(&window, 0, cx) else {
        panic!("the first view is a tree");
    };
    assert_eq!(
        cx.read(|cx| tree.read(cx).visible_labels()),
        ["Alpha", "Beta"]
    );
    let crate::app::view_layout::Leaf::Editor(log) = leaf_of(&window, 2, cx) else {
        panic!("the third view is an editor");
    };
    assert_eq!(
        cx.read(|cx| log.read(cx).model().read(cx).text()),
        "log text\n"
    );
}

#[gpui::test]
fn selecting_a_tab_shows_its_member_and_moves_focus_into_it(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-views", cx);

    select_tab(&window, native_window, 1, cx);
    let info_now = info(&window, cx);
    let tabs = &composite_root(&info_now).children[1];
    assert_eq!(
        info_now.focused_view.as_ref(),
        Some(&tabs.children[1].target)
    );
    assert_eq!(command_view_kind(&window, cx), "editor");

    select_tab(&window, native_window, 0, cx);
    let info_now = info(&window, cx);
    let tabs = &composite_root(&info_now).children[1];
    assert_eq!(
        info_now.focused_view.as_ref(),
        Some(&tabs.children[0].target)
    );
    assert_eq!(info_now.status_view, info_now.focused_view);
    assert_eq!(command_view_kind(&window, cx), "editor");
    assert_eq!(command_text(&window, cx), "code\n");

    // A command captures the editor it ran in.
    run(&window, native_window, "composite.capture", cx);
}

#[gpui::test]
fn a_focused_member_of_tabs_is_shown_and_has_focus_on_open(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-views-log", cx);
    let info = info(&window, cx);
    let tabs = &composite_root(&info).children[1];
    assert_eq!(info.focused_view.as_ref(), Some(&tabs.children[1].target));
    assert_eq!(command_view_kind(&window, cx), "editor");
}

#[gpui::test]
fn clicking_a_tab_title_shows_its_member_and_focuses_it(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-views", cx);
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    let title = visual.debug_bounds("composite-tab-1").unwrap().center();
    visual.simulate_mouse_down(title, gpui::MouseButton::Left, gpui::Modifiers::default());
    visual.simulate_mouse_up(title, gpui::MouseButton::Left, gpui::Modifiers::default());
    settle(cx);
    cx.refresh().unwrap();
    // The log tab shows its text, and its focus handle has focus.
    let text = leaf_of(&window, 2, cx);
    let focused = cx
        .update_window(native_window, |_, native_window, cx| {
            text.focus_handle(cx).is_focused(native_window)
        })
        .unwrap();
    assert!(focused);
}

fn shown_text(window: &Entity<KnotWindow>, cx: &mut TestAppContext) -> String {
    settle(cx);
    command_text(window, cx)
}

fn tab_events(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    cx: &mut TestAppContext,
) -> String {
    run(window, native_window, "composite.show-events", cx);
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .unwrap_or_default()
}

#[gpui::test]
fn a_package_shows_a_tab_and_is_told_when_the_user_shows_another(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-closable", cx);
    assert_eq!(shown_text(&window, cx), "y");

    click_toolbar_button(native_window, "composite-tab-0", cx);
    click_toolbar_button(native_window, "composite-tab-0", cx);
    let shown = leaf_of(&window, 0, cx);
    let focused = cx
        .update_window(native_window, |_, native_window, cx| {
            shown.focus_handle(cx).is_focused(native_window)
        })
        .unwrap();
    assert!(focused);
    let editors = leaf_ids(&window, cx);
    run(&window, native_window, "composite.select-z", cx);
    assert_eq!(shown_text(&window, cx), "z");
    assert_eq!(leaf_ids(&window, cx), editors);
    // Only the user's own change is told, once.
    assert_eq!(tab_events(&window, native_window, cx), "test shows x");
}

#[gpui::test]
fn closing_a_tab_runs_its_command_and_keeps_the_others(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-closable", cx);
    let editors = leaf_ids(&window, cx);
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    assert!(visual.debug_bounds("composite-tab-close-0").is_none());

    // A tab that is not shown leaves the shown one as it is.
    click_toolbar_button(native_window, "composite-tab-close-2", cx);
    assert_eq!(shown_text(&window, cx), "y");
    assert_eq!(leaf_ids(&window, cx), editors[..2]);

    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    let tab = visual.debug_bounds("composite-tab-1").unwrap().center();
    visual.simulate_mouse_down(tab, gpui::MouseButton::Middle, gpui::Modifiers::default());
    visual.simulate_mouse_up(tab, gpui::MouseButton::Middle, gpui::Modifiers::default());
    settle(cx);
    assert_eq!(shown_text(&window, cx), "x");
    assert_eq!(leaf_ids(&window, cx), editors[..1]);
    assert_eq!(tab_events(&window, native_window, cx), "close z, close y");
}

/// Click the toolbar button of the debug selector `selector`.
pub(super) fn click_toolbar_button(
    native_window: gpui::AnyWindowHandle,
    selector: &'static str,
    cx: &mut TestAppContext,
) {
    cx.refresh().unwrap();
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    let button = visual.debug_bounds(selector).unwrap().center();
    visual.simulate_mouse_down(button, gpui::MouseButton::Left, gpui::Modifiers::default());
    visual.simulate_mouse_up(button, gpui::MouseButton::Left, gpui::Modifiers::default());
    settle(cx);
}

#[gpui::test]
fn a_toolbar_button_runs_its_command_with_the_composite_as_target(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-toolbar", cx);
    let toolbar = tab_state(&window, cx).toolbar;
    assert_eq!(toolbar.len(), 2);
    assert!(toolbar[1].disabled && toolbar[0].toggled == Toggled::Fixed(false));

    click_toolbar_button(native_window, "composite-toolbar-1", cx);
    run(&window, native_window, "composite.toolbar-expect-none", cx);
    click_toolbar_button(native_window, "composite-toolbar-0", cx);
    run(&window, native_window, "composite.toolbar-expect-one", cx);
}

#[gpui::test]
fn a_toolbar_button_is_disabled_while_its_commands_condition_is_false(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-gated-toolbar", cx);
    let view = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench.focused_pane().unwrap().active_tab();
        workbench.composite_view(tab).unwrap().clone()
    });
    let unavailable = |cx: &mut TestAppContext| {
        cx.refresh().unwrap();
        settle(cx);
        cx.read(|cx| view.read(cx).unavailable_for_test().clone())
    };
    assert!(unavailable(cx).contains("composite.toolbar-gated"));
    click_toolbar_button(native_window, "composite-toolbar-0", cx);
    run(&window, native_window, "composite.toolbar-expect-none", cx);

    run(&window, native_window, "composite.toolbar-gate", cx);
    assert!(!unavailable(cx).contains("composite.toolbar-gated"));
    click_toolbar_button(native_window, "composite-toolbar-0", cx);
    run(&window, native_window, "composite.toolbar-expect-one", cx);
}

#[gpui::test]
fn a_toolbar_button_targets_its_composite_when_focus_is_elsewhere(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-toolbar", cx);
    let view = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench.focused_pane().unwrap().active_tab();
        workbench.composite_view(tab).unwrap().clone()
    });
    focus_document_tab(&window, cx);
    let button = tab_state(&window, cx).toolbar[0].clone();
    cx.update(|cx| {
        crate::app::product::run_toolbar_command(
            native_window,
            view,
            knot_protocol::Command {
                name: button.command.as_str().into(),
                arguments: button.arguments,
            },
            cx,
        );
    });
    settle(cx);
    run(&window, native_window, "composite.toolbar-expect-one", cx);
}

/// The placeholder of the focused composite's first editor.
fn placeholder(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Option<String> {
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench.focused_pane().unwrap().active_tab();
        let leaves = workbench.composite_view(tab).unwrap().read(cx).leaves();
        let editor = leaves[0].editor().unwrap().read(cx);
        editor.placeholder().map(str::to_owned)
    })
}

#[gpui::test]
fn controls_run_their_commands_with_the_composite_as_target(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-controls", cx);
    assert_eq!(placeholder(&window, cx).as_deref(), Some("Message"));

    // A disabled button does nothing.
    click_toolbar_button(native_window, "control-2", cx);
    run(&window, native_window, "composite.control-expect-none", cx);
    click_toolbar_button(native_window, "control-0", cx);
    click_toolbar_button(native_window, "control-1", cx);
    run(
        &window,
        native_window,
        "composite.control-expect-box-go",
        cx,
    );
}

#[gpui::test]
fn an_update_changes_the_controls_and_the_placeholder_and_keeps_the_editor(
    cx: &mut TestAppContext,
) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-controls", cx);
    let before = leaf_ids(&window, cx);
    run(&window, native_window, "composite.controls-update", cx);
    assert_eq!(leaf_ids(&window, cx), before);
    assert_eq!(placeholder(&window, cx).as_deref(), Some("Changed"));
}

#[gpui::test]
fn an_update_replaces_the_toolbar_and_other_updates_keep_it(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-toolbar", cx);
    run(&window, native_window, "composite.update", cx);
    assert_eq!(tab_state(&window, cx).toolbar.len(), 2);
    run(&window, native_window, "composite.toolbar-toggle", cx);
    let toolbar = tab_state(&window, cx).toolbar;
    assert_eq!(toolbar.len(), 1);
    assert_eq!(toolbar[0].toggled, Toggled::Fixed(true));
    run(&window, native_window, "composite.toolbar-clear", cx);
    assert!(tab_state(&window, cx).toolbar.is_empty());
}

/// The focused composite's views in layout order, by identity.
fn leaf_ids(window: &Entity<KnotWindow>, cx: &TestAppContext) -> Vec<gpui::EntityId> {
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench.focused_pane().unwrap().active_tab();
        workbench
            .composite_view(tab)
            .unwrap()
            .read(cx)
            .leaves()
            .iter()
            .map(crate::app::view_layout::Leaf::entity_id)
            .collect()
    })
}

/// The group views beneath the focused composite's root, by identity.
fn group_ids(info: &knot_protocol::WindowInfo) -> Vec<String> {
    fn walk(node: &knot_protocol::ViewNodeInfo, ids: &mut Vec<String>) {
        for child in &node.children {
            if child.kind == "composite" {
                ids.push(format!("{:?}", child.target));
            }
            walk(child, ids);
        }
    }
    let mut ids = Vec::new();
    walk(composite_root(info), &mut ids);
    ids
}

#[gpui::test]
fn an_update_keeps_the_views_of_kept_children_and_replaces_the_rest(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-keyed", cx);
    let [a, b, c] = leaf_ids(&window, cx)[..] else {
        panic!("three views");
    };
    let crate::app::view_layout::Leaf::Editor(view) = leaf_of(&window, 1, cx) else {
        panic!("the second view is an editor");
    };
    let weak_b = view.downgrade();
    drop(view);
    let groups = group_ids(&info(&window, cx));
    assert_eq!(groups.len(), 1);

    run(&window, native_window, "composite.relayout", cx);
    let now = leaf_ids(&window, cx);
    assert_eq!(now.len(), 3);
    // `c` and `a` kept their views in their new places; `d` is new.
    assert_eq!((now[0], now[1]), (c, a));
    assert!(!now.contains(&b) && now[2] != b);
    // `b` is gone.
    assert!(weak_b.upgrade().is_none());
    // The kept group is the same view, now holding two editors.
    assert_eq!(group_ids(&info(&window, cx)), groups);
    let info = info(&window, cx);
    let root = composite_root(&info);
    assert_eq!(
        root.children
            .iter()
            .map(|c| c.kind.as_str())
            .collect::<Vec<_>>(),
        ["editor", "composite"]
    );
    assert_eq!(root.children[1].children.len(), 2);
    // The buffers are the kept ones.
    let crate::app::view_layout::Leaf::Editor(new) = leaf_of(&window, 2, cx) else {
        panic!("the third view is an editor");
    };
    assert_eq!(cx.read(|cx| new.read(cx).model().read(cx).text()), "d\n");
}

#[gpui::test]
fn an_update_keeps_the_focus_where_it_was(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-keyed", cx);
    // `c` had focus on open, and the new layout's `d` asks for it.
    assert_eq!(command_text(&window, cx), "c\n");
    run(&window, native_window, "composite.relayout", cx);
    assert_eq!(command_text(&window, cx), "c\n");
    let info = info(&window, cx);
    assert_eq!(
        info.focused_view.as_ref(),
        Some(&composite_root(&info).children[0].target)
    );

    // Focus moved by the user is the focus kept.
    focus_leaf(&window, native_window, 1, cx);
    assert_eq!(command_text(&window, cx), "a\n");
    run(
        &window,
        native_window,
        "composite.relayout-drop-focused-default",
        cx,
    );
    assert_eq!(command_text(&window, cx), "a\n");
}

#[gpui::test]
fn removing_the_focused_child_moves_focus_to_the_layouts_initial_one(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-keyed", cx);
    assert_eq!(command_text(&window, cx), "c\n");
    run_elsewhere(
        &window,
        native_window,
        "composite.relayout-drop-focused",
        cx,
    );
    assert_eq!(command_text(&window, cx), "d\n");
    let info = info(&window, cx);
    assert_eq!(
        info.focused_view.as_ref(),
        Some(&composite_root(&info).children[1].target)
    );

    // Without a focused member the first view in layout order has it.
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-keyed", cx);
    run_elsewhere(
        &window,
        native_window,
        "composite.relayout-drop-focused-default",
        cx,
    );
    assert_eq!(command_text(&window, cx), "d\n");
}

#[gpui::test]
fn a_key_that_shows_another_buffer_and_unkeyed_members_are_new_views(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-keyed", cx);
    let before = leaf_ids(&window, cx);
    run_elsewhere(&window, native_window, "composite.relayout-replace", cx);
    let after = leaf_ids(&window, cx);
    assert_eq!(after.len(), 2);
    assert!(after.iter().all(|id| !before.contains(id)));
}

#[gpui::test]
fn an_invalid_update_changes_nothing(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-keyed", cx);
    let before = leaf_ids(&window, cx);
    run(&window, native_window, "composite.relayout-invalid", cx);
    assert_eq!(leaf_ids(&window, cx), before);
}

#[gpui::test]
fn tabs_keep_the_member_they_show_when_the_members_move(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-keyed-tabs", cx);
    let [x, y] = leaf_ids(&window, cx)[..] else {
        panic!("two views");
    };
    select_tab_in(&window, native_window, 0, 1, cx);
    assert_eq!(command_text(&window, cx), "y\n");
    run(&window, native_window, "composite.relayout-tabs", cx);
    assert_eq!(leaf_ids(&window, cx), [y, x]);
    // `y` is still the shown member and has focus.
    assert_eq!(command_text(&window, cx), "y\n");
    let info = info(&window, cx);
    let tabs = &composite_root(&info).children[0];
    assert_eq!(info.focused_view.as_ref(), Some(&tabs.children[0].target));
}

#[gpui::test]
fn contributed_views_are_kept_dropped_and_unbound_by_an_update(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-keyed-views", cx);
    let tree = leaf_of(&window, 0, cx);
    let crate::app::view_layout::Leaf::Editor(log) = leaf_of(&window, 1, cx) else {
        panic!("the second view is an editor");
    };
    let weak_log = log.downgrade();
    drop(log);
    run(&window, native_window, "composite.relayout-views", cx);
    let now = leaf_ids(&window, cx);
    assert_eq!(now.len(), 2);
    assert_eq!(now[1], tree.entity_id());
    assert!(weak_log.upgrade().is_none());
}

mod documents {
    //! Editors on documents make the composite a view of them.
    use super::*;
    use crate::app::commands::dispatch::CLOSE_TAB_COMMAND;
    use crate::app::composite_view::CompositeTab;
    use crate::app::documents::DocumentId;
    use crate::app::view_layout::{Arrangement, ContentSpec, GroupSpec, LayoutSize, MemberSpec};

    fn dirty(document: DocumentId, cx: &mut TestAppContext) {
        let model = cx.read(|cx| {
            KnotWindow::documents(cx)
                .read(cx)
                .get(document)
                .unwrap()
                .model()
                .clone()
        });
        model.update(cx, |model, cx| {
            model.replace(0..0, "text").unwrap();
            cx.notify();
        });
    }

    /// A window whose first tab shows document `a`, and a composite of
    /// editors on `a`, `a` again, and `b`, focused beside it.
    fn window_with_composite(
        cx: &mut TestAppContext,
    ) -> (
        Entity<KnotWindow>,
        gpui::AnyWindowHandle,
        DocumentId,
        DocumentId,
    ) {
        let documents = install_globals(cx);
        let a = cx.update(|cx| create_untitled_document(&documents, cx));
        let b = cx.update(|cx| create_untitled_document(&documents, cx));
        let model = |document: DocumentId, cx: &TestAppContext| {
            cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone())
        };
        let (a_model, b_model) = (model(a, cx), model(b, cx));
        let (window, native_window) = product_window(a, a_model.clone(), cx);
        let editor = |document, buffer: &Entity<crate::app::model::Buffer>| MemberSpec {
            key: None,
            size: LayoutSize::default(),
            focused: false,
            title: None,
            close: None,
            limit: None,
            resize: None,
            content: ContentSpec::Editor {
                buffer: buffer.clone(),
                document: Some(document),
                placeholder: None,
                view: None,
                frame: false,
                follow: false,
            },
        };
        window.update(cx, |window, cx| {
            window.workbench.update(cx, |workbench, cx| {
                workbench.open_composite_in_center(
                    CompositeTab::default(),
                    GroupSpec {
                        arrangement: Arrangement::Row,
                        max_width: None,
                        continuous: false,
                        dividers: true,
                        tabs: Default::default(),
                        members: vec![
                            editor(a, &a_model),
                            editor(a, &a_model),
                            editor(b, &b_model),
                        ],
                    },
                    false,
                    None,
                    "window",
                    cx,
                );
            });
            window.focus_active_surface(cx);
        });
        settle(cx);
        (window, native_window, a, b)
    }

    fn marker(window: &Entity<KnotWindow>, cx: &TestAppContext) -> bool {
        cx.read(|cx| {
            let workbench = window.read(cx).workbench.read(cx);
            let tab = workbench
                .tabs()
                .find(|tab| matches!(tab.surface_id(), TabSurfaceId::Composite(_)))
                .unwrap();
            crate::app::product::render::composite_asks_on_close(workbench, tab, cx)
        })
    }

    #[gpui::test]
    fn a_composite_is_one_view_of_each_document_however_many_editors_it_holds(
        cx: &mut TestAppContext,
    ) {
        let (window, _, a, b) = window_with_composite(cx);
        cx.read(|cx| {
            let workbench = window.read(cx).workbench.read(cx);
            assert_eq!(workbench.view_count(a), 2);
            assert_eq!(workbench.view_count(b), 1);
        });
    }

    #[gpui::test]
    fn the_marker_shows_exactly_when_closing_the_tab_would_ask(cx: &mut TestAppContext) {
        let (window, native_window, a, b) = window_with_composite(cx);
        assert!(!marker(&window, cx));

        // `a` is dirty but its own tab is another view; `b` has only the
        // composite.
        dirty(a, cx);
        assert!(!marker(&window, cx));
        dirty(b, cx);
        assert!(marker(&window, cx));

        // Closing the document's tab leaves the composite its last view.
        focus_document_tab(&window, cx);
        let execution = dispatch_product_command(&window, native_window, CLOSE_TAB_COMMAND, cx);
        settle(cx);
        assert!(!cx.has_pending_prompt());
        drop(execution);
        assert!(marker(&window, cx));
    }

    #[gpui::test]
    async fn closing_a_composite_asks_about_each_dirty_document_it_shows_last(
        cx: &mut TestAppContext,
    ) {
        let (window, native_window, a, b) = window_with_composite(cx);
        dirty(a, cx);
        dirty(b, cx);
        // The document's tab closes without asking: the composite shows it.
        focus_document_tab(&window, cx);
        let execution = dispatch_product_command(&window, native_window, CLOSE_TAB_COMMAND, cx);
        assert_eq!(
            execution.completion.await.unwrap(),
            CommandOutcome::Completed
        );
        assert!(!cx.has_pending_prompt());

        // Closing the composite asks once per document, not per editor.
        let execution = dispatch_product_command(&window, native_window, CLOSE_TAB_COMMAND, cx);
        settle(cx);
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("Cancel");
        assert_eq!(
            execution.completion.await.unwrap(),
            CommandOutcome::Cancelled
        );
        assert_eq!(composite_tabs(&window, cx), 1);

        let execution = dispatch_product_command(&window, native_window, CLOSE_TAB_COMMAND, cx);
        settle(cx);
        cx.simulate_prompt_answer("Don't Save");
        settle(cx);
        cx.simulate_prompt_answer("Don't Save");
        assert_eq!(
            execution.completion.await.unwrap(),
            CommandOutcome::Completed
        );
        assert!(!cx.has_pending_prompt());
        assert_eq!(composite_tabs(&window, cx), 0);
        cx.read(|cx| {
            let documents = KnotWindow::documents(cx).read(cx);
            assert!(documents.get(a).is_none() && documents.get(b).is_none());
        });
    }

    #[gpui::test]
    async fn closing_a_composite_keeps_a_document_another_tab_shows(cx: &mut TestAppContext) {
        let (window, native_window, a, b) = window_with_composite(cx);
        dirty(a, cx);
        let execution = dispatch_product_command(&window, native_window, CLOSE_TAB_COMMAND, cx);
        settle(cx);
        // `b` is clean, and `a` still has its tab: nothing asks.
        assert!(!cx.has_pending_prompt());
        assert_eq!(
            execution.completion.await.unwrap(),
            CommandOutcome::Completed
        );
        cx.read(|cx| {
            let documents = KnotWindow::documents(cx).read(cx);
            assert!(documents.get(a).is_some());
            assert!(documents.get(b).is_none());
        });
    }

    /// `update_composite` with a layout of editors on `documents`, which
    /// need not be the composite's.
    fn relayout(
        window: &Entity<KnotWindow>,
        documents: &[DocumentId],
        cx: &mut TestAppContext,
    ) -> Result<(), crate::app::extensions::host::handlers::OpenError> {
        let target = window.update(cx, |window, cx| {
            let (pane, tab) = window
                .workbench
                .read(cx)
                .tabs()
                .find_map(|tab| {
                    matches!(tab.surface_id(), TabSurfaceId::Composite(_)).then(|| {
                        (
                            window.workbench.read(cx).focused_pane_id().unwrap(),
                            tab.id(),
                        )
                    })
                })
                .unwrap();
            crate::app::product::OpenTarget::at(cx.weak_entity(), &window.workbench, pane, tab, cx)
                .public_target()
        });
        let layout = GroupSpec {
            arrangement: Arrangement::Row,
            max_width: None,
            continuous: false,
            dividers: true,
            tabs: Default::default(),
            members: documents
                .iter()
                .map(|&document| {
                    let buffer = cx.read(|cx| {
                        KnotWindow::documents(cx)
                            .read(cx)
                            .get(document)
                            .unwrap()
                            .model()
                            .clone()
                    });
                    MemberSpec {
                        key: None,
                        size: LayoutSize::default(),
                        focused: false,
                        title: None,
                        close: None,
                        limit: None,
                        resize: None,
                        content: ContentSpec::Editor {
                            buffer,
                            document: Some(document),
                            placeholder: None,
                            view: None,
                            frame: false,
                            follow: false,
                        },
                    }
                })
                .collect(),
        };
        let result = cx.update(|cx| {
            crate::app::product::operations::update_composite(
                &target,
                CompositeTab::default(),
                Some(layout),
                cx,
            )
        });
        settle(cx);
        result.map(|_| ())
    }

    #[gpui::test]
    fn an_update_that_drops_the_final_view_of_a_document_with_changes_is_refused(
        cx: &mut TestAppContext,
    ) {
        use crate::app::extensions::host::handlers::OpenError;
        let (window, _, a, b) = window_with_composite(cx);
        dirty(b, cx);
        assert!(matches!(
            relayout(&window, &[a], cx),
            Err(OpenError::DocumentUnsaved)
        ));
        // Nothing changed: the composite still shows `b`.
        cx.read(|cx| {
            let workbench = window.read(cx).workbench.read(cx);
            assert_eq!(workbench.view_count(b), 1);
            assert!(KnotWindow::documents(cx).read(cx).get(b).is_some());
        });
    }

    #[gpui::test]
    fn an_update_closes_a_clean_document_it_drops_the_final_view_of_and_keeps_shared_ones(
        cx: &mut TestAppContext,
    ) {
        let (window, _, a, b) = window_with_composite(cx);
        // `a` also has its own tab, so dropping it from the layout keeps it.
        relayout(&window, &[b], cx).unwrap();
        cx.read(|cx| {
            let workbench = window.read(cx).workbench.read(cx);
            assert_eq!(workbench.view_count(a), 1);
            assert_eq!(workbench.view_count(b), 1);
        });
        relayout(&window, &[a], cx).unwrap();
        cx.read(|cx| {
            let documents = KnotWindow::documents(cx).read(cx);
            assert!(documents.get(a).is_some());
            assert!(documents.get(b).is_none());
            assert_eq!(window.read(cx).workbench.read(cx).view_count(a), 2);
        });
    }
}

/// The linked editors' scroll lines.
fn linked_scrolls(window: &Entity<KnotWindow>, cx: &TestAppContext) -> [f32; 2] {
    [0, 1].map(|index| {
        let crate::app::view_layout::Leaf::Editor(view) = leaf_of(window, index, cx) else {
            panic!("an editor");
        };
        cx.read(|cx| view.read(cx).editor().read(cx).scroll_line())
    })
}

fn scroll_linked(window: &Entity<KnotWindow>, index: usize, line: f32, cx: &mut TestAppContext) {
    let crate::app::view_layout::Leaf::Editor(view) = leaf_of(window, index, cx) else {
        panic!("an editor");
    };
    let editor = cx.read(|cx| view.read(cx).editor().clone());
    editor.update(cx, |editor, cx| editor.scroll_to_line(line, cx));
    settle(cx);
}

#[gpui::test]
fn linked_editors_scroll_together_through_the_package_map(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-linked", cx);
    // Ten lines are inserted at line 10 of the second editor, at any depth.
    scroll_linked(&window, 0, 50., cx);
    assert_eq!(linked_scrolls(&window, cx), [50., 60.]);
    scroll_linked(&window, 1, 30., cx);
    assert_eq!(linked_scrolls(&window, cx), [20., 30.]);
    scroll_linked(&window, 1, 4., cx);
    assert_eq!(linked_scrolls(&window, cx), [4., 4.]);
    scroll_linked(&window, 1, 15., cx);
    assert_eq!(linked_scrolls(&window, cx), [10., 15.]);
}

#[gpui::test]
fn a_link_opens_with_the_original_aligned_to_the_modified_side(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(
        &window,
        native_window,
        "composite.open-leading-insertion",
        cx,
    );
    assert_eq!(linked_scrolls(&window, cx), [0., 0.]);
}

#[gpui::test]
fn a_new_map_brings_the_second_editor_in_line_with_the_first(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-linked", cx);
    scroll_linked(&window, 0, 50., cx);
    run(&window, native_window, "composite.link-map", cx);
    assert_eq!(linked_scrolls(&window, cx), [50., 50.]);
    // Other updates keep the link.
    run(
        &window,
        native_window,
        "composite.link-kept-by-other-updates",
        cx,
    );
    scroll_linked(&window, 1, 30., cx);
    assert_eq!(linked_scrolls(&window, cx), [30., 30.]);
}

#[gpui::test]
fn a_side_that_grows_scrolls_with_the_new_map(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-growing", cx);
    run(&window, native_window, "composite.grow-first", cx);
    scroll_linked(&window, 1, 50., cx);
    assert_eq!(linked_scrolls(&window, cx), [50., 50.]);
    scroll_linked(&window, 0, 20., cx);
    assert_eq!(linked_scrolls(&window, cx), [20., 20.]);
}

#[gpui::test]
fn removing_the_link_lets_the_editors_scroll_apart(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-linked", cx);
    run(&window, native_window, "composite.unlink", cx);
    scroll_linked(&window, 0, 50., cx);
    assert_eq!(linked_scrolls(&window, cx), [50., 0.]);
}

#[gpui::test]
fn a_link_that_does_not_join_two_editors_is_refused_and_changes_nothing(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-linked", cx);
    run(&window, native_window, "composite.invalid-links", cx);
    scroll_linked(&window, 0, 50., cx);
    assert_eq!(linked_scrolls(&window, cx), [50., 60.]);
}

/// The editors each connector of the shown composite joins, by entity.
fn connected_editors(
    window: &Entity<KnotWindow>,
    cx: &TestAppContext,
) -> Vec<Option<[gpui::EntityId; 2]>> {
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench.focused_pane().unwrap().active_tab();
        workbench
            .composite_view(tab)
            .unwrap()
            .read(cx)
            .connected_editors(cx)
    })
}

#[gpui::test]
fn a_connector_joins_two_editors_and_is_not_a_view(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-connected", cx);
    let editors = [0, 1].map(|index| leaf_of(&window, index, cx).entity_id());
    assert_eq!(connected_editors(&window, cx), vec![Some(editors)]);

    // The tree holds the two editors and no node for the strip.
    let info = info(&window, cx);
    let tab = info
        .panes
        .iter()
        .flat_map(|pane| &pane.tabs)
        .find(|tab| tab.kind == SurfaceKind::Composite)
        .unwrap();
    assert_eq!(tab.root.children.len(), 2);

    // A new layout joins the same editors again with the new links.
    run(&window, native_window, "composite.reconnect", cx);
    assert_eq!(connected_editors(&window, cx), vec![Some(editors)]);
    assert_eq!(
        [0, 1].map(|index| leaf_of(&window, index, cx).entity_id()),
        editors
    );
}

#[gpui::test]
fn a_connector_that_does_not_join_two_editors_by_key_is_refused(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-connected", cx);
    run(&window, native_window, "composite.invalid-connectors", cx);
    assert_eq!(connected_editors(&window, cx).len(), 1);
}

#[test]
fn a_band_spans_both_editors_and_is_skipped_when_both_ends_are_off_screen() {
    use super::super::super::view_layout::band;
    let (above, below) = ((px(-60.), px(-40.)), (px(500.), px(520.)));
    let (a, b) = ((px(10.), px(30.)), (px(20.), px(80.)));
    let x = (px(100.), px(132.));
    let visible = (px(0.), px(400.));
    let corners = band(a, b, x, visible).unwrap();
    assert_eq!(
        corners,
        [
            gpui::point(px(100.), px(10.)),
            gpui::point(px(132.), px(20.)),
            gpui::point(px(132.), px(80.)),
            gpui::point(px(100.), px(30.)),
        ]
    );
    // One end on screen is enough; both ends on one side is not.
    assert!(band(a, above, x, visible).is_some());
    assert!(band(above, above, x, visible).is_none());
    assert!(band(below, below, x, visible).is_none());
    assert!(band(above, below, x, visible).is_some());
}

#[test]
fn a_link_button_is_a_full_size_target_at_its_edge_even_for_an_empty_span() {
    use super::super::super::view_layout::{ConnectorEdge, action_bounds};
    let x = (px(100.), px(172.));
    let spans = ((px(40.), px(80.)), (px(60.), px(60.)));
    // The hit area reaches 4 px past the 24 px button, 8 px from the edge.
    let first = action_bounds(spans, Some(ConnectorEdge::First), x);
    assert_eq!(first.origin, gpui::point(px(104.), px(36.)));
    assert_eq!(first.size, gpui::size(px(32.), px(32.)));
    // A pure removal's empty side centers its button on the boundary.
    let second = action_bounds(spans, Some(ConnectorEdge::Second), x);
    assert_eq!(second.right(), px(168.));
    assert_eq!((second.top(), second.bottom()), (px(44.), px(76.)));
    // The two hit areas meet without overlapping.
    assert_eq!(first.right(), second.left());
    // A link's only button sits in the middle, at the band's middle top.
    let alone = action_bounds(spans, None, x);
    assert_eq!(alone.origin, gpui::point(px(120.), px(46.)));
}

#[test]
fn only_the_link_under_the_pointer_shows_its_buttons() {
    use super::super::super::view_layout::{LinkShape, hovered_link};
    let corners = |top: f32, bottom: f32| {
        [
            gpui::point(px(100.), px(top)),
            gpui::point(px(146.), px(top)),
            gpui::point(px(146.), px(bottom)),
            gpui::point(px(100.), px(bottom)),
        ]
    };
    let button =
        |top: f32| gpui::Bounds::new(gpui::point(px(102.), px(top)), gpui::size(px(20.), px(20.)));
    let shapes = [
        LinkShape {
            link: 0,
            corners: corners(10., 50.),
            buttons: vec![(0, button(10.))],
        },
        // A removal: no lines on either side here, so only its button hovers.
        LinkShape {
            link: 1,
            corners: corners(100., 100.),
            buttons: vec![(0, button(90.))],
        },
    ];
    assert_eq!(
        hovered_link(&shapes, gpui::point(px(130.), px(30.))),
        Some(0)
    );
    assert_eq!(
        hovered_link(&shapes, gpui::point(px(110.), px(95.))),
        Some(1)
    );
    assert_eq!(hovered_link(&shapes, gpui::point(px(130.), px(95.))), None);
    assert_eq!(hovered_link(&shapes, gpui::point(px(130.), px(70.))), None);
}

#[test]
fn a_connector_link_reads_its_actions() {
    use super::super::super::view_layout::{ConnectorEdge, ConnectorLink};
    let link: ConnectorLink = serde_json::from_str(
        r#"{ "first": { "start": 0, "end": 1 }, "second": { "start": 0, "end": 0 }, "color": "c",
             "actions": [{ "edge": "second", "icon": "file", "label": "Go", "command": "x", "arguments": { "a": 1 } }] }"#,
    )
    .unwrap();
    assert_eq!(link.actions[0].edge, ConnectorEdge::Second);
    assert_eq!(link.actions[0].command, "x");
    assert_eq!(
        link.actions[0].arguments,
        serde_json::from_str(r#"{ "a": 1 }"#).unwrap()
    );
    let bare: ConnectorLink = serde_json::from_str(
        r#"{ "first": { "start": 0, "end": 1 }, "second": { "start": 0, "end": 0 }, "color": "c" }"#,
    )
    .unwrap();
    assert!(bare.actions.is_empty());
}

/// The first connector's links as it last laid them out.
fn connector_shapes(
    window: &Entity<KnotWindow>,
    cx: &TestAppContext,
) -> Vec<crate::app::view_layout::LinkShape> {
    cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench.focused_pane().unwrap().active_tab();
        workbench
            .composite_view(tab)
            .unwrap()
            .read(cx)
            .connector_shapes(cx)
    })
}

#[gpui::test]
fn a_link_button_shows_on_hover_and_runs_its_command_on_a_click_in_place(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton};
    let (window, native_window, _, _) = window_with_extension(cx);
    run(
        &window,
        native_window,
        "composite.open-connected-actions",
        cx,
    );
    cx.refresh().unwrap();
    let shapes = connector_shapes(&window, cx);
    let corners = shapes[0].corners;
    let inside = gpui::point(
        (corners[0].x + corners[1].x) / 2.,
        (corners[0].y + corners[3].y) / 2.,
    );
    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    // Nothing shows until the pointer is over the band.
    assert!(visual.debug_bounds("connector-action-0-0").is_none());
    visual.simulate_mouse_move(inside, None, Modifiers::default());
    let right = visual
        .debug_bounds("connector-action-0-0")
        .unwrap()
        .center();
    let left = visual
        .debug_bounds("connector-action-0-1")
        .unwrap()
        .center();

    // A drag that starts on a button, and a press released after a scroll,
    // do nothing.
    visual.simulate_mouse_down(right, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(
        right + gpui::point(px(0.), px(8.)),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    visual.simulate_mouse_move(right, Some(MouseButton::Left), Modifiers::default());
    visual.simulate_mouse_up(right, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_down(right, MouseButton::Left, Modifiers::default());
    visual.simulate_event(gpui::ScrollEvent {
        position: right,
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(1.))),
        ..Default::default()
    });
    visual.simulate_mouse_up(right, MouseButton::Left, Modifiers::default());
    // A press on one button released on the other does nothing either.
    visual.simulate_mouse_down(right, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_up(left, MouseButton::Left, Modifiers::default());
    settle(cx);
    run(&window, native_window, "composite.strip-expect-none", cx);

    let mut visual = gpui::VisualTestContext::from_window(native_window, cx);
    visual.simulate_mouse_move(inside, None, Modifiers::default());
    visual.simulate_click(right, Modifiers::default());
    visual.simulate_click(left, Modifiers::default());
    settle(cx);
    run(
        &window,
        native_window,
        "composite.strip-expect-right-left",
        cx,
    );
}

#[gpui::test]
async fn save_in_a_composite_saves_the_document_of_the_focused_editor(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    let (filesystems, provider) = memory_filesystems_with_provider();
    cx.set_global(ApplicationFileSystems(filesystems));
    let destination = ResourceUri::parse("mem://product/composite.txt").unwrap();
    cx.set_global(ApplicationSaveDialog(Arc::new(FixedSaveDialog(
        SaveDialogOutcome::Selected(destination.clone()),
    ))));
    run(&window, native_window, "composite.open-document", cx);
    assert!(active_tab_is_composite(&window, cx));
    let document = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        workbench.tabs().next().unwrap().document_id().unwrap()
    });
    let model = cx.read(|cx| {
        KnotWindow::documents(cx)
            .read(cx)
            .get(document)
            .unwrap()
            .model()
            .clone()
    });
    model.update(cx, |model, _| model.replace(0..0, "one\n").unwrap());

    run(&window, native_window, SAVE_COMMAND, cx);

    assert_eq!(provider.read(destination).await.unwrap().bytes, b"one\n");
    cx.read(|cx| {
        use crate::app::documents::DocumentDirty;
        let document = KnotWindow::documents(cx).read(cx).get(document).unwrap();
        assert!(matches!(document.state(), DocumentState::Persisted { .. }));
        assert!(!document.is_dirty(cx));
    });
}

#[gpui::test]
fn save_in_a_composite_editor_without_a_document_is_unavailable(cx: &mut TestAppContext) {
    let (window, native_window, _, _) = window_with_extension(cx);
    run(&window, native_window, "composite.open-keyed", cx);
    assert!(active_tab_is_composite(&window, cx));

    let execution = dispatch_product_command(&window, native_window, SAVE_COMMAND, cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Unavailable);
}

/// What has focus in the focused composite: its editor, or the index of the
/// focused control.
fn focused_stop(window: &Entity<KnotWindow>, cx: &TestAppContext) -> String {
    use crate::app::workbench::CommandView;
    cx.read(
        |cx| match window.read(cx).focused_command_view(cx).unwrap() {
            CommandView::Editor(_) => "editor".to_owned(),
            CommandView::Controls(view) => format!("control-{}", view.read(cx).selected()),
            _ => "other".to_owned(),
        },
    )
}

fn press(
    window: &Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    keys: &str,
    cx: &mut TestAppContext,
) {
    cx.refresh().unwrap();
    cx.simulate_keystrokes(native_window, keys);
    crate::app::product::driver::settle_window(window, cx);
}

#[gpui::test]
fn tab_moves_through_a_forms_field_and_controls_which_space_and_enter_press(
    cx: &mut TestAppContext,
) {
    let (window, native_window, _, _) = window_with_extension(cx);
    cx.update(crate::app::commands::keymaps::install);
    run(&window, native_window, "composite.open-form", cx);
    // The button the layout marks has focus; the label is no stop.
    assert_eq!(focused_stop(&window, cx), "control-2");
    press(&window, native_window, "tab", cx);
    assert_eq!(focused_stop(&window, cx), "editor");
    // Tab in the text field moves on rather than inserting a tab.
    press(&window, native_window, "tab", cx);
    assert_eq!(focused_stop(&window, cx), "control-1");
    press(&window, native_window, "shift-tab", cx);
    assert_eq!(focused_stop(&window, cx), "editor");
    press(&window, native_window, "shift-tab", cx);
    assert_eq!(focused_stop(&window, cx), "control-2");
    press(&window, native_window, "shift-tab", cx);
    assert_eq!(focused_stop(&window, cx), "control-1");

    // Enter does not toggle a checkbox; Space does, and Enter presses a button.
    press(&window, native_window, "enter", cx);
    press(&window, native_window, "space", cx);
    press(&window, native_window, "tab enter", cx);
    run(&window, native_window, "composite.form-expect-box-go", cx);
    let text = cx.read(|cx| {
        let workbench = window.read(cx).workbench.read(cx);
        let tab = workbench.focused_pane().unwrap().active_tab();
        let leaves = workbench.composite_view(tab).unwrap().read(cx).leaves();
        leaves[0]
            .editor()
            .unwrap()
            .read(cx)
            .editor()
            .read(cx)
            .model()
            .read(cx)
            .text()
    });
    assert_eq!(text, "");
}
