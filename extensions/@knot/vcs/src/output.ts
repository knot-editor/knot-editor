// The Version Control output tool window: a log of what backends ran on the
// user's behalf, with each command line, its output, and its result, kept to
// its last `LIMIT` characters and showing its end.
import { buffers, commands, icons, settings, workbench } from "knot";
import type { Disposable, ViewRegistration } from "knot";
import { block, stamp, trimmed, type LogEntry } from "./outputText.js";

export const OUTPUT_VIEW = "vcs.output";
export const SHOW_OUTPUT = "vcs.showOutput";
export const TOGGLE_OUTPUT = "vcs.toggleOutput";

export type Output = Disposable & {
  /** Appends the block of a command. */
  append(entry: LogEntry): Promise<void>;
  /** Appends a timestamped line about `repository` when the `vcs.debug` setting is on. */
  trace(source: string, repository: string, message: string): Promise<void>;
};

declare module "knot" {
  interface Settings {
    /** Log timestamped debug lines in the Version Control output. */
    "vcs.debug": boolean;
  }
}

export const DEBUG = "vcs.debug";

export async function createOutput(): Promise<Output> {
  let text = "";
  let writing: Promise<unknown> = Promise.resolve();
  await icons.define(OUTPUT_VIEW, { lucide: "scroll-text" });
  await icons.define(`tool.${OUTPUT_VIEW}`, { lucide: "scroll-text" });
  const buffer = await buffers.create({ readOnly: true });
  const view: ViewRegistration = await workbench.registerView({
    id: OUTPUT_VIEW,
    title: "Version Control",
    content: { kind: "layout" },
    placement: { location: "bottomRight", visible: false },
  });
  await settings.set("editor.gutter", false, { view: OUTPUT_VIEW });
  await settings.set("editor.renderWhitespace", "none", { view: OUTPUT_VIEW });
  await view.update({ layout: { type: "column", children: [{ type: "editor", buffer, follow: true }] } });
  const command = await commands.register(
    SHOW_OUTPUT,
    ({ target }) => view.focus(target.windowTarget),
    { title: "Show Version Control Output", description: "Show what version control ran on your behalf." },
  );
  const toggle = await commands.register(
    TOGGLE_OUTPUT,
    ({ target }) => view.toggle(target.windowTarget),
    { title: "Toggle Version Control Output", description: "Show or hide what version control ran on your behalf." },
  );
  await settings.define({
    key: DEBUG,
    type: "boolean",
    default: false,
    description: "Log timestamped debug lines about repository watching and status in the Version Control output.",
  });
  const write = (addition: string) => {
    text = trimmed(text + addition);
    const pushed = text;
    const done = writing.then(async () => buffer.setText(pushed));
    writing = done.catch(() => {});
    return done;
  };
  return {
    append: (entry) => write(block(entry)),
    async trace(source, repository, message) {
      if ((await settings.get(DEBUG)) !== true) return;
      await write(`${stamp(new Date())} [${source}] ${repository} ${message}\n`);
    },
    async [Symbol.asyncDispose]() {
      await command[Symbol.asyncDispose]().catch(() => {});
      await toggle[Symbol.asyncDispose]().catch(() => {});
      await view[Symbol.asyncDispose]().catch(() => {});
      await Promise.resolve(buffer[Symbol.asyncDispose]()).catch(() => {});
    },
  };
}
