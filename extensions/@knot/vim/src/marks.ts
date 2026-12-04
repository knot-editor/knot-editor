// The `:marks` listing: Vim's table of marks as the text of a read-only tab,
// where each row jumps to its mark.
import { buffers, commands, icons, windows, workbench } from "knot";
import type { CompositeInstance, CompositeRegistration, ContributionCommand, DocumentId, ViewNodeInfo, WindowTarget } from "knot";

export const JUMP_TO_MARK = "vim.jump-to-mark";

/** Where a row of the listing jumps: an offset of a file, or of a document
 * without one. */
export type MarkTarget = { readonly uri: string; readonly offset: number } | {
  readonly document: DocumentId;
  readonly offset: number;
};

/** One mark as `:marks` lists it: zero-based line and byte column, and the
 * line's text or the path of another file. */
export type MarkRow = {
  readonly name: string;
  readonly line: number;
  readonly col: number;
  readonly text: string;
  readonly target: MarkTarget;
};

/** Vim's order of marks. */
const ORDER = "'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ\"[]^<>";

export type RenderedMarks = { readonly text: string; readonly actions: (ContributionCommand | null)[] };

/** The listing of `rows` in Vim's order, or only the marks `names` names, as
 * `:marks {names}`; a message when none match. */
export function renderMarks(rows: readonly MarkRow[], names: string | null): RenderedMarks | string {
  const shown = rows
    .filter((row) => names === null || names.includes(row.name))
    .sort((a, b) => ORDER.indexOf(a.name) - ORDER.indexOf(b.name));
  if (shown.length === 0) return `E283: No marks matching "${names ?? ""}"`;
  const lines = ["mark line  col file/text"];
  const actions: (ContributionCommand | null)[] = [null];
  for (const row of shown) {
    lines.push(` ${row.name} ${String(row.line + 1).padStart(6)} ${String(row.col).padStart(4)} ${row.text}`);
    actions.push({ name: JUMP_TO_MARK, arguments: row.target });
  }
  return { text: `${lines.join("\n")}\n`, actions };
}

let registration: CompositeRegistration | null = null;
let shown: { composite: CompositeInstance; buffer: AsyncDisposable } | null = null;

export async function startMarksTab() {
  shown = null;
  await icons.define("vim.marks", { lucide: "bookmark" });
  registration = await workbench.registerComposite({ id: "vim.marks" });
}

/** Opens the listing in a tab of `window`, replacing the one `:marks` opened
 * before. */
export async function showMarks(window: WindowTarget, { text, actions }: RenderedMarks) {
  if (registration === null) throw new Error("the marks tab is not registered");
  const previous = shown;
  shown = null;
  await closeTab(previous);
  const buffer = await buffers.create({ readOnly: true });
  try {
    await buffer.setText(text, { lineActions: actions });
    const composite = await registration.open({
      target: window,
      title: "Marks",
      icon: "vim.marks",
      layout: { type: "column", children: [{ type: "editor", buffer, gutter: false }] },
    });
    shown = { composite, buffer };
    const editor = await editorOf(composite);
    editor.onDidClose(async () => {
      if (shown?.composite === composite) shown = null;
      await buffer[Symbol.asyncDispose]();
    });
  } catch (error) {
    await buffer[Symbol.asyncDispose]();
    throw error;
  }
}

async function closeTab(tab: typeof shown) {
  if (tab === null) return;
  try {
    await tab.composite[Symbol.asyncDispose]();
    await tab.buffer[Symbol.asyncDispose]();
  } catch {
    // The user closed it already.
  }
}

function editorsOf(node: ViewNodeInfo): ViewNodeInfo[] {
  return node.children.flatMap((child) => (child.kind === "editor" ? [child] : editorsOf(child)));
}

async function editorOf(composite: CompositeInstance) {
  for (const window of await windows.list()) {
    const found = windows.findView(window, composite.target);
    const view = found === null ? undefined : editorsOf(found.view)[0];
    if (view !== undefined) return workbench.editor(view.target);
  }
  throw new Error("the marks tab shows no editor");
}

/** Runs the command that jumps from a row of the listing. */
export function onJumpToMark(jump: (target: MarkTarget) => Promise<void>) {
  return commands.register(JUMP_TO_MARK, async (context) => {
    const target = context.arguments as MarkTarget | null;
    if (target === null || typeof target.offset !== "number") return commands.invalidArguments("expected a mark target");
    await jump(target);
  }, { title: "Vim: Jump to Mark", palette: false });
}
