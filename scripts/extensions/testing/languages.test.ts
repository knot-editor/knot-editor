// Checks the languages every bundled language package registers, together.
import assert from "node:assert/strict";
import { test } from "node:test";
import { LANGUAGES as c } from "../../../extensions/@knot/language-c/src/languages.js";
import { LANGUAGES as cpp } from "../../../extensions/@knot/language-cpp/src/languages.js";
import { LANGUAGES as css } from "../../../extensions/@knot/language-css/src/languages.js";
import { LANGUAGES as dockerfile } from "../../../extensions/@knot/language-dockerfile/src/languages.js";
import { LANGUAGES as go } from "../../../extensions/@knot/language-go/src/languages.js";
import { LANGUAGES as html } from "../../../extensions/@knot/language-html/src/languages.js";
import { LANGUAGES as ini } from "../../../extensions/@knot/language-ini/src/languages.js";
import { LANGUAGES as java } from "../../../extensions/@knot/language-java/src/languages.js";
import { LANGUAGES as json } from "../../../extensions/@knot/language-json/src/languages.js";
import { LANGUAGES as just } from "../../../extensions/@knot/language-just/src/languages.js";
import { LANGUAGES as kotlin } from "../../../extensions/@knot/language-kotlin/src/languages.js";
import { LANGUAGES as lua } from "../../../extensions/@knot/language-lua/src/languages.js";
import { LANGUAGES as make } from "../../../extensions/@knot/language-make/src/languages.js";
import { LANGUAGES as markdown } from "../../../extensions/@knot/language-markdown/src/languages.js";
import { LANGUAGES as python } from "../../../extensions/@knot/language-python/src/languages.js";
import { LANGUAGES as ruby } from "../../../extensions/@knot/language-ruby/src/languages.js";
import { LANGUAGES as rust } from "../../../extensions/@knot/language-rust/src/languages.js";
import { LANGUAGES as shellscript } from "../../../extensions/@knot/language-shellscript/src/languages.js";
import { LANGUAGES as sql } from "../../../extensions/@knot/language-sql/src/languages.js";
import { LANGUAGES as swift } from "../../../extensions/@knot/language-swift/src/languages.js";
import { LANGUAGES as toml } from "../../../extensions/@knot/language-toml/src/languages.js";
import { LANGUAGES as typescript } from "../../../extensions/@knot/language-typescript/src/languages.js";
import { LANGUAGES as xml } from "../../../extensions/@knot/language-xml/src/languages.js";
import { LANGUAGES as yaml } from "../../../extensions/@knot/language-yaml/src/languages.js";
import { testLanguageSet } from "./languages.js";

testLanguageSet([...c, ...cpp, ...css, ...dockerfile, ...go, ...html, ...ini, ...java, ...json, ...just, ...kotlin, ...lua, ...make, ...markdown, ...python, ...ruby, ...rust, ...shellscript, ...sql, ...swift, ...toml, ...typescript, ...xml, ...yaml]);

const bundled = [...c, ...cpp, ...css, ...dockerfile, ...go, ...html, ...ini, ...java, ...json, ...just, ...kotlin, ...lua, ...make, ...markdown, ...python, ...ruby, ...rust, ...shellscript, ...sql, ...swift, ...toml, ...typescript, ...xml, ...yaml];

test("common file names, extensions, and interpreters are claimed", () => {
  const claimed = (key: "fileNames" | "fileExtensions" | "interpreters", value: string) =>
    bundled.find((language) => language[key]?.includes(value))?.id;
  const cases: [string, "fileNames" | "fileExtensions" | "interpreters", string][] = [
    ["json", "fileExtensions", "geojson"],
    ["json", "fileNames", "flake.lock"],
    ["jsonc", "fileExtensions", "code-workspace"],
    ["jsonc", "fileNames", ".swcrc"],
    ["shellscript", "fileNames", ".envrc"],
    ["shellscript", "fileNames", ".env"],
    ["shellscript", "fileNames", "PKGBUILD"],
    ["ini", "fileNames", ".editorconfig"],
    ["ini", "fileNames", "setup.cfg"],
    ["ini", "fileExtensions", "cfg"],
    ["yaml", "fileNames", ".clang-format"],
    ["dockerfile", "fileNames", "Containerfile"],
    ["make", "fileNames", "GNUmakefile"],
    ["make", "fileExtensions", "mk"],
    ["toml", "fileNames", "uv.lock"],
    ["toml", "fileNames", "rust-toolchain"],
    ["python", "interpreters", "uv"],
    ["python", "interpreters", "pypy3"],
    ["ruby", "fileNames", "Gemfile"],
    ["ruby", "fileExtensions", "rake"],
    ["kotlin", "fileExtensions", "kts"],
    ["markdown", "fileExtensions", "mkdn"],
    ["xml", "fileExtensions", "csproj"],
    ["xml", "fileExtensions", "svg"],
    ["dtd", "fileExtensions", "dtd"],
    ["html", "fileExtensions", "xhtml"],
  ];
  for (const [id, key, value] of cases) assert.equal(claimed(key, value), id, `${key} ${value}`);
});
