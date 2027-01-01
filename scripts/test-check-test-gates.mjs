// Checks which test gates check-test-gates.mjs rejects.
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { check, checkSource } from "./check-test-gates.mjs";

const BODY = "test gate inside a function body or expression";
const NEGATED = "negated test gate";
const MACRO = "`cfg!` of a test gate";

const messages = (source) => checkSource(source).violations.map((v) => v.message);

const bad = {
  statement: "fn f() { #[cfg(test)] count(); }",
  "test-support statement": 'fn f() { #[cfg(feature = "test-support")] count(); }',
  "block in a method": "impl A { fn f(&self) { #[cfg(test)] { count(); } } }",
  "match arm": "fn f() { match x { #[cfg(test)] A => {} B => {} } }",
  "struct literal field": "fn f() -> A { A { #[cfg(test)] count: 0 } }",
  "static initializer": "static A: B = B { #[cfg(test)] count: 0 };",
  "array in a static": "static A: &[u8] = &[#[cfg(test)] 1];",
  expression: "fn f() { let a = [#[cfg(test)] 1, 2]; }",
  parameter: "fn f(#[cfg(test)] a: u8) {}",
  "any combination": 'fn f() { #[cfg(any(test, feature = "test-support"))] a(); }',
  "all combination": "fn f() { #[cfg(all(unix, test))] a(); }",
  "multi-line attribute": 'fn f() {\n    #[cfg(any(\n        test,\n        feature = "test-support",\n    ))]\n    a();\n}',
  "cfg_attr": "fn f() { #[cfg_attr(test, allow(unused))] let a = 1; }",
  "inner attribute": "fn f() { #![cfg(test)] }",
  "item in a body": "fn f() { #[cfg(test)] fn g() {} }",
  "after a pointer type": "type F = fn(); fn f() -> impl Fn() { #[cfg(test)] a(); }",
  "after a gated last field": "struct A { #[cfg(test)] a: u8 }\nimpl A { fn f() { #[cfg(test)] a(); } }",
  "after a gated static": "#[cfg(test)]\nstatic A: [u8; 1] = [0];\nfn f() { #[cfg(test)] a(); }",
};

const good = {
  "module items": '#[cfg(test)]\nfn a() {}\n#[cfg(feature = "test-support")]\npub use b::C;',
  "impl method": "impl A { #[cfg(test)] pub fn count(&self) -> u8 { 0 } }",
  "struct field and variant": "struct A<T = u8> { #[cfg(test)] a: T }\nenum B { #[cfg(test)] C { a: u8 }, D { #[cfg(test)] b: u8 } }",
  "test module": "#[cfg(test)]\nmod tests { fn f() { #[cfg(test)] a(); let _ = cfg!(test); } }",
  "gated test module": "#[cfg(all(test, unix))]\nmod tests { fn f() { #[cfg(test)] a(); } }",
  "test file": "#![cfg(test)]\nfn f() { #[cfg(test)] a(); }",
  comments: "fn f() { // #[cfg(test)]\n /* /* cfg!(test) */ #[cfg(test)] */ }",
  strings: 'fn f() { let a = ("#[cfg(test)]", r#"cfg!(test) "quoted""#, \'"\', b\'{\'); }',
  "other predicates": 'fn f<\'a>() { #[cfg(unix)] a(); let _ = cfg!(windows); #[cfg(not(feature = "test"))] b(); }',
  "test attribute": "#[test]\nfn f() {}",
};

test("rejects gates in bodies", () => {
  for (const [name, source] of Object.entries(bad)) {
    assert.deepEqual(messages(source), [BODY], name);
  }
});

test("rejects paired items and cfg!", () => {
  assert.deepEqual(messages("#[cfg(test)]\nconst A: u8 = 1;\n#[cfg(not(test))]\nconst A: u8 = 2;"), [NEGATED]);
  assert.deepEqual(messages('#[cfg_attr(not(any(test, feature = "test-support")), allow(dead_code))]\nfn f() {}'), [NEGATED]);
  assert.deepEqual(messages("const A: bool = cfg!(test);"), [MACRO]);
  assert.deepEqual(messages('fn f() { if cfg!(any(unix, feature = "test-support")) {} }'), [MACRO]);
});

test("accepts gated items, test code, comments, and strings", () => {
  for (const [name, source] of Object.entries(good)) {
    assert.deepEqual(messages(source), [], name);
  }
});

test("skips the files of test modules", (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "test-gates-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const write = (file, content) => {
    fs.mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
    fs.writeFileSync(path.join(root, file), content);
  };
  const gated = "fn f() { #[cfg(test)] a(); }";

  write("Cargo.toml", "");
  write("src/lib.rs", '#[cfg(test)]\nmod testing;\n#[cfg(test)]\n#[path = "elsewhere.rs"]\nmod other;\nmod a;');
  write("src/a.rs", "#[cfg(test)]\nmod tests;\nmod inline { #[cfg(test)] mod deep; }\nmod b;");
  for (const file of ["src/testing.rs", "src/testing/child.rs", "src/elsewhere.rs", "src/a/tests.rs", "src/a/inline/deep.rs", "tests/app.rs"]) {
    write(file, gated);
  }
  write("src/a/b.rs", gated);

  assert.deepEqual(check(root), [`src/a/b.rs:1: ${BODY}`]);
});
