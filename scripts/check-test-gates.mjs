// Fails on test gates that fork the code that ships. A test gate is
// `cfg(test)`, `cfg(feature = "test-support")`, or a `cfg_attr` or `cfg!` of
// either. Outside test code:
// - no gate inside a function body or any other expression;
// - no negated gate anywhere, which is how two versions of an item are paired;
// - no `cfg!` of a gate anywhere.
// Test code is a module or item that only test builds compile, the files of
// such a module, and a package's `tests` directory.
//
// Usage: node check-test-gates.mjs [root]
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

// Comments and whitespace, then raw strings, strings, char literals, lifetimes,
// identifiers, and single characters.
const TOKEN =
  /(\s+|\/\/[^\n]*)|(\/\*)|([bc]?r(#*)"[\s\S]*?"\4)|([bc]?"(?:\\[\s\S]|[^"\\])*")|(b?'(?:\\[^\n][^'\n]*|[^'\\\n])')|('[\p{ID_Continue}]+)|((?:r#)?[\p{ID_Continue}]+)|([\s\S])/uy;

function tokenize(source) {
  const tokens = [];
  let line = 1;
  TOKEN.lastIndex = 0;
  while (TOKEN.lastIndex < source.length) {
    const start = TOKEN.lastIndex;
    const match = TOKEN.exec(source);
    let text = match[0];
    if (match[2]) {
      // Block comments nest.
      const edge = /\/\*|\*\//g;
      edge.lastIndex = start + 2;
      for (let depth = 1, found; depth > 0 && (found = edge.exec(source)); ) {
        depth += found[0] === "/*" ? 1 : -1;
        TOKEN.lastIndex = edge.lastIndex;
      }
      text = source.slice(start, TOKEN.lastIndex);
    } else if (!match[1]) {
      tokens.push({ text, line });
    }
    line += text.split("\n").length - 1;
  }
  return tokens;
}

const OPEN = { "(": ")", "[": "]", "{": "}" };

/** The index of the token that closes the one at `open`. */
function closing(tokens, open) {
  let depth = 0;
  for (let i = open; i < tokens.length; i += 1) {
    if (Object.hasOwn(OPEN, tokens[i].text)) depth += 1;
    else if (Object.values(OPEN).includes(tokens[i].text)) depth -= 1;
    if (depth === 0) return i;
  }
  return tokens.length - 1;
}

/** Parses comma-separated predicates, such as the inside of `any(...)`. */
function predicates(tokens) {
  const list = [];
  for (let i = 0; i < tokens.length; i += 1) {
    const name = tokens[i].text;
    if (name === ",") continue;
    const node = { name, args: [], value: undefined };
    if (tokens[i + 1]?.text === "(") {
      const end = closing(tokens, i + 1);
      node.args = predicates(tokens.slice(i + 2, end));
      i = end;
    } else if (tokens[i + 1]?.text === "=") {
      node.value = tokens[i + 2]?.text;
      i += 2;
    }
    list.push(node);
  }
  return list;
}

const isTest = (p) => p.name === "test" || (p.name === "feature" && p.value === '"test-support"');
const mentions = (p) => isTest(p) || p.args.some(mentions);
const negates = (p) => (p.name === "not" && mentions(p)) || p.args.some(negates);
/** Whether only test builds satisfy the predicate. */
const testOnly = (p) =>
  isTest(p) ||
  (p.name === "all" && p.args.some(testOnly)) ||
  (p.name === "any" && p.args.length > 0 && p.args.every(testOnly));

/** The predicates a `cfg` or `cfg_attr` attribute tests. */
function conditions([attribute]) {
  if (!attribute) return [];
  if (attribute.name === "cfg") return attribute.args;
  if (attribute.name !== "cfg_attr") return [];
  const [condition, ...applied] = attribute.args;
  return [...(condition ? [condition] : []), ...applied.flatMap((a) => conditions([a]))];
}

const CONTAINERS = ["mod", "impl", "trait", "struct", "enum", "union", "extern", "use"];

/**
 * Whether the group opened after `header` holds items or fields, not
 * expressions. Groups inside expressions never do.
 */
function holdsItems(open, header) {
  const words = header.map((t) => t.text);
  // `fn(` is a function pointer type.
  if (words.some((word, i) => word === "fn" && words[i + 1] !== "(")) return false;
  if (open !== "{") return !((words.includes("const") || words.includes("static")) && words.includes("="));
  // A macro invoked in item position, such as `thread_local!`.
  if (words.at(-1) === "!" && !words.includes("=")) return true;
  return words.some((word) => CONTAINERS.includes(word));
}

/**
 * Returns the violations in one file, and the module paths, relative to the
 * file, that it declares for test builds only.
 */
export function checkSource(source) {
  const tokens = tokenize(source);
  const violations = [];
  const testModules = [];
  const report = (line, message) => violations.push({ line, message });

  // One frame per open group. `header` is what precedes the next group or item
  // terminator at this level.
  const root = { items: true, header: [], name: undefined };
  const stack = [root];
  // The depth of the test-only item whose body is still to come, or 0.
  let testItem = 0;
  let pathAttribute;

  for (let i = 0; i < tokens.length; i += 1) {
    const { text, line } = tokens[i];
    const frame = stack.at(-1);
    const inner = tokens[i + 1]?.text === "!";
    const bracket = i + (inner ? 2 : 1);

    if (text === "#" && tokens[bracket]?.text === "[") {
      const end = closing(tokens, bracket);
      const attribute = predicates(tokens.slice(bracket + 1, end));
      const tested = conditions(attribute);
      if (tested.some(mentions)) {
        if (!frame.items) report(line, "test gate inside a function body or expression");
        if (tested.some(negates)) report(line, "negated test gate");
        if (attribute[0].name === "cfg" && tested.some(testOnly)) {
          if (inner && stack.length === 1) return { violations: [], testModules: ["."] };
          testItem = stack.length;
        }
      }
      if (attribute[0]?.name === "path") pathAttribute = attribute[0].value?.slice(1, -1);
      i = end;
      continue;
    }

    if (text === "cfg" && inner && Object.hasOwn(OPEN, tokens[i + 2]?.text)) {
      const end = closing(tokens, i + 2);
      const tested = predicates(tokens.slice(i + 3, end));
      if (tested.some(mentions)) report(line, "`cfg!` of a test gate");
    }

    if (Object.hasOwn(OPEN, text)) {
      const items = frame.items && holdsItems(text, frame.header);
      const words = frame.header.map((t) => t.text);
      const module = words.includes("mod") ? words[words.indexOf("mod") + 1] : undefined;
      if (testItem === stack.length && text === "{" && stack.every((f) => f.items)) {
        // The body of a test-only item is test code.
        i = closing(tokens, i);
        testItem = 0;
        pathAttribute = undefined;
        frame.header = [];
        continue;
      }
      // Fields and variants nest groups that still hold fields.
      const fields = frame.fields || words.includes("struct") || words.includes("enum") || words.includes("union") || words.includes("use");
      stack.push({ items: items || (frame.fields && frame.items), fields, header: [], name: module });
      continue;
    }

    if (Object.values(OPEN).includes(text)) {
      if (stack.length > 1) stack.pop();
      // A gated last field or variant ends with its group.
      if (testItem > stack.length) testItem = 0;
      if (text === "}") stack.at(-1).header = [];
      continue;
    }

    if (text === ";" || (text === "," && frame.fields)) {
      const words = frame.header.map((t) => t.text);
      const declared = words.indexOf("mod");
      // A `;` inside a nested group, as in `[u8; 2]`, ends no item.
      if (testItem && testItem < stack.length) {
        frame.header = [];
        continue;
      }
      if (testItem && declared >= 0) {
        const parents = stack.map((f) => f.name).filter(Boolean);
        testModules.push(pathAttribute ?? path.posix.join("*", ...parents, words[declared + 1]));
      }
      frame.header = [];
      testItem = 0;
      pathAttribute = undefined;
      continue;
    }

    frame.header.push(tokens[i]);
  }
  return { violations, testModules };
}

function rustFiles(root, directory = "") {
  return fs.readdirSync(path.join(root, directory), { withFileTypes: true }).flatMap((entry) => {
    const file = path.posix.join(directory, entry.name);
    if (entry.isDirectory()) {
      const skipped =
        entry.name.startsWith(".") ||
        entry.name === "target" ||
        entry.name === "node_modules" ||
        (entry.name === "tests" && fs.existsSync(path.join(root, directory, "Cargo.toml")));
      return skipped ? [] : rustFiles(root, file);
    }
    return entry.name.endsWith(".rs") ? [file] : [];
  });
}

/** Returns every violation under `root`, as `file:line: message`. */
export function check(root) {
  const results = rustFiles(root).map((file) => ({
    file,
    ...checkSource(fs.readFileSync(path.join(root, file), "utf8")),
  }));

  const testPaths = results.flatMap(({ file, testModules }) => {
    const directory = path.posix.dirname(file);
    const stem = path.posix.basename(file, ".rs");
    const own = ["lib", "main", "mod"].includes(stem) ? directory : path.posix.join(directory, stem);
    return testModules.map((module) => {
      if (module === ".") return file.replace(/(\/mod)?\.rs$/, "");
      // `*` stands for the directory of the file's child modules; a `path`
      // attribute is relative to the file's own directory.
      if (module.startsWith("*/")) return path.posix.join(own, module.slice(2));
      return path.posix.join(directory, module).replace(/(\/mod)?\.rs$/, "");
    });
  });
  const isTestFile = (file) =>
    testPaths.some((test) => file === `${test}.rs` || file.startsWith(`${test}/`));

  return results
    .filter(({ file }) => !isTestFile(file))
    .flatMap(({ file, violations }) => violations.map((v) => `${file}:${v.line}: ${v.message}`));
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const root = process.argv[2] ?? fileURLToPath(new URL("..", import.meta.url));
  const violations = check(root);
  if (violations.length > 0) {
    console.error(violations.join("\n"));
    console.error("error: inject the behavior instead; see docs/development.md");
    process.exit(1);
  }
}
