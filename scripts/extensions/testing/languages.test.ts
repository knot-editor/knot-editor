// Checks the languages every bundled language package registers, together.
import { LANGUAGES as c } from "../../../extensions/@knot/language-c/src/languages.js";
import { LANGUAGES as css } from "../../../extensions/@knot/language-css/src/languages.js";
import { LANGUAGES as go } from "../../../extensions/@knot/language-go/src/languages.js";
import { LANGUAGES as html } from "../../../extensions/@knot/language-html/src/languages.js";
import { LANGUAGES as java } from "../../../extensions/@knot/language-java/src/languages.js";
import { LANGUAGES as json } from "../../../extensions/@knot/language-json/src/languages.js";
import { LANGUAGES as markdown } from "../../../extensions/@knot/language-markdown/src/languages.js";
import { LANGUAGES as python } from "../../../extensions/@knot/language-python/src/languages.js";
import { LANGUAGES as rust } from "../../../extensions/@knot/language-rust/src/languages.js";
import { LANGUAGES as shellscript } from "../../../extensions/@knot/language-shellscript/src/languages.js";
import { LANGUAGES as toml } from "../../../extensions/@knot/language-toml/src/languages.js";
import { LANGUAGES as query } from "../../../extensions/@knot/language-tree-sitter-query/src/languages.js";
import { LANGUAGES as typescript } from "../../../extensions/@knot/language-typescript/src/languages.js";
import { LANGUAGES as yaml } from "../../../extensions/@knot/language-yaml/src/languages.js";
import { testLanguageSet } from "./languages.js";

testLanguageSet([...c, ...css, ...go, ...html, ...java, ...json, ...markdown, ...python, ...rust, ...shellscript, ...toml, ...query, ...typescript, ...yaml]);
