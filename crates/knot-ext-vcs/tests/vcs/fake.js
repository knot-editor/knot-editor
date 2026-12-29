// A version control backend for the tests, `fake`, held in memory. Hidden
// `test.vcs.*` commands script it: `test.vcs.set` declares a repository with
// its files' baselines and its status, and `test.vcs.calls` puts on the
// clipboard, as JSON, every call it received that changes something, and
// `test.vcs.asked` every `refs` and `log` one, and `test.vcs.fetched` every
// file whose baseline it was asked for.
import { vcs } from "@knot/vcs";
import { commands, files as fileSystem, icons, workbench } from "knot";

const ID = "fake";

/** Per repository root URI: `files`, a file URI's `{ text, staged? }`, `blame`, a file URI's answer of `blame`, `status`, the answer of `status`, `refs`, the answer of `refs`, and `commits`, those of the log, newest first, each with the `message` and `files` of its details and the `texts` of its files, by file URI. */
const repositories = new Map();
const calls = [];
const asked = [];
const fetched = [];
/** What the answers of `baseline` wait on, and what lets them go. */
let held = null;
let release = () => {};

const trimmed = (uri) => uri.replace(/\/$/, "");
const inside = (uri, root) => trimmed(uri) === trimmed(root) || uri.startsWith(`${trimmed(root)}/`);
const stateOf = (repository) => repositories.get(trimmed(repository));

const client = () => vcs.client();
const changed = async (repository) => (await client()).changed({ backend: ID, repository });

const backend = {
  id: ID,
  repositories: (root) => [...repositories.keys()].filter((repository) => inside(root, repository) || inside(repository, root)),
  repositoryOf: (file) =>
    [...repositories.keys()].filter((repository) => inside(file, repository)).sort((a, b) => b.length - a.length)[0] ?? null,
  baseline: async ({ repository, file }) => {
    fetched.push(file);
    await held;
    return stateOf(repository)?.files[file] ?? null;
  },
  blame: ({ repository, file }) => stateOf(repository)?.blame[file] ?? null,
  status: (repository) => ({ ref: null, ...(stateOf(repository)?.status ?? { files: [], groups: [] }) }),
  discard: ({ repository, path }) => {
    calls.push({ call: "discard", repository, path });
  },
  async stage({ repository, path, text }) {
    calls.push({ call: "stage", repository, path, text });
    const files = stateOf(repository).files;
    if ((files[path]?.staged ?? files[path]?.text) === text) return false;
    files[path] = { text: files[path]?.text ?? "", staged: text };
    await changed(repository);
    return true;
  },
  async unstage({ repository, path }) {
    calls.push({ call: "unstage", repository, path });
    const files = stateOf(repository).files;
    if (files[path]?.staged === undefined) return false;
    files[path] = { text: files[path].text };
    await changed(repository);
    return true;
  },
  commitOptions: () => [{ id: "amend", label: "Amend" }, { id: "signoff", label: "Sign-off" }],
  commitMessage: ({ options }) => (options.includes("amend") ? "previous message" : null),
  commit: ({ repository, message, options }) => {
    calls.push({ call: "commit", repository, message, options });
    return { summary: message };
  },
  hunkActions: () => [
    { label: "Stage Hunk", icon: "test.vcs.stageHunk", command: "test.vcs.stageHunk", on: ["unstaged"] },
    { label: "Unstage Hunk", icon: "test.vcs.unstageHunk", command: "test.vcs.unstageHunk", on: ["staged"] },
  ],
  refs: (repository) => {
    asked.push("refs");
    return stateOf(repository)?.refs ?? { head: null, refs: [] };
  },
  log: ({ repository, ref, file, message, author, cursor, count }) => {
    asked.push("log");
    const { refs, commits } = stateOf(repository);
    const reached = new Set(ref === undefined ? commits.map(({ id }) => id) : [refs.refs.find(({ id }) => id === ref).commit]);
    const has = (text, part) => part === undefined || text.toLowerCase().includes(part.toLowerCase());
    let listed = commits
      .filter(({ id, parents }) => reached.has(id) && parents.every((parent) => reached.add(parent)))
      .filter((commit) => has(commit.message, message) && has(commit.author, author));
    if (file !== undefined) {
      let name = file;
      listed = listed.flatMap((commit) => {
        const change = commit.files.find((each) => each.file === name);
        if (change === undefined) return [];
        name = change.oldFile ?? name;
        return [{ ...commit, file: change.file }];
      });
    }
    const start = Number(cursor ?? 0);
    const page = listed.slice(start, start + count).map(({ message, files, texts, ...commit }) => commit);
    return { commits: page, cursor: start + count < listed.length ? String(start + count) : null };
  },
  commitDetails: ({ repository, commit }) => {
    const { parents, message, files } = stateOf(repository).commits.find(({ id }) => id === commit);
    return { message, parent: parents[0] ?? null, files };
  },
  textAt: ({ repository, commit, file }) => stateOf(repository).commits.find(({ id }) => id === commit)?.texts?.[file] ?? null,
};
await icons.define("test.vcs.stageHunk", { lucide: "plus" });
await icons.define("test.vcs.unstageHunk", { lucide: "minus" });

const hidden = { palette: false };
/** `{ repository, files?, blame?, status?, refs?, commits?, quiet? }`: declares the repository, replacing what it is given, and reports the change unless `quiet`. */
await commands.register(
  "test.vcs.set",
  async ({ arguments: { repository, files, blame, status, refs, commits, quiet } }) => {
    const known = stateOf(repository);
    const state = known ?? { files: {}, blame: {}, status: { files: [], groups: [] }, refs: { head: null, refs: [] }, commits: [] };
    // Command arguments are frozen; stage and unstage replace entries.
    if (files !== undefined) state.files = { ...files };
    if (blame !== undefined) state.blame = { ...blame };
    if (status !== undefined) state.status = status;
    if (refs !== undefined) state.refs = refs;
    if (commits !== undefined) state.commits = commits;
    repositories.set(trimmed(repository), state);
    if (known === undefined) await (await client()).repositoriesChanged({ backend: ID });
    if (quiet !== true) await changed(trimmed(repository));
  },
  hidden,
);
await commands.register("test.vcs.calls", () => workbench.writeClipboardText(JSON.stringify(calls)), hidden);
await commands.register("test.vcs.fetched", () => workbench.writeClipboardText(JSON.stringify(fetched)), hidden);
await commands.register("test.vcs.asked", () => workbench.writeClipboardText(JSON.stringify(asked)), hidden);
// The commands a test's group and hunk actions run: they only record their arguments.
for (const name of ["act", "stageHunk", "unstageHunk"]) {
  await commands.register(`test.vcs.${name}`, ({ arguments: given }) => void calls.push({ call: name, ...given }), hidden);
}
await commands.register("test.vcs.hold", () => void (held = new Promise((resolve) => (release = resolve))), hidden);
await commands.register("test.vcs.release", () => release(), hidden);
await commands.register("test.vcs.rename", async ({ arguments: { from, to } }) => void (await fileSystem.rename(from, to)), hidden);
/** Reports `{ backend, repository, command, output, failed }` as a command that backend ran. */
await commands.register("test.vcs.log", async ({ arguments: entry }) => (await client()).log(entry), hidden);
await commands.register("test.vcs.trace", async ({ arguments: line }) => (await client()).trace(line), hidden);
/** The registrations not withdrawn, oldest first: another one takes the ID over from those before it. */
const registrations = [];
const register = async () => void registrations.push(await (await client()).register(backend));
await commands.register("test.vcs.register", register, hidden);
await commands.register("test.vcs.withdraw", () => registrations.shift()[Symbol.asyncDispose](), hidden);
await register();
