//! The tree-sitter grammars compiled into Knot, named by stable grammar IDs.
//!
//! Language registrations name a grammar by ID; the grammar itself is native
//! code, so an installed package can only use grammars listed here.

use tree_sitter::Language;

/// A grammar ID and its constructor.
type Grammar = (&'static str, fn() -> Language);

/// Sorted by ID.
const GRAMMARS: &[Grammar] = &[
    ("bash", || knot_grammars::BASH.into()),
    ("c", || knot_grammars::C.into()),
    ("cpp", || knot_grammars::CPP.into()),
    ("css", || knot_grammars::CSS.into()),
    ("dockerfile", || knot_grammars::DOCKERFILE.into()),
    ("dtd", || knot_grammars::DTD.into()),
    ("go", || knot_grammars::GO.into()),
    ("html", || knot_grammars::HTML.into()),
    ("ini", || knot_grammars::INI.into()),
    ("java", || knot_grammars::JAVA.into()),
    ("javascript", || knot_grammars::JAVASCRIPT.into()),
    ("json", || knot_grammars::JSON.into()),
    ("just", || knot_grammars::JUST.into()),
    ("kotlin", || knot_grammars::KOTLIN.into()),
    ("lua", || knot_grammars::LUA.into()),
    ("make", || knot_grammars::MAKE.into()),
    ("markdown", || knot_grammars::MARKDOWN.into()),
    ("markdown_inline", || knot_grammars::MARKDOWN_INLINE.into()),
    ("python", || knot_grammars::PYTHON.into()),
    ("ruby", || knot_grammars::RUBY.into()),
    ("rust", || knot_grammars::RUST.into()),
    ("sql", || knot_grammars::SQL.into()),
    ("swift", || knot_grammars::SWIFT.into()),
    ("toml", || knot_grammars::TOML.into()),
    ("tsx", || knot_grammars::TSX.into()),
    ("typescript", || knot_grammars::TYPESCRIPT.into()),
    ("xml", || knot_grammars::XML.into()),
    ("yaml", || knot_grammars::YAML.into()),
];

/// The grammar named `id`.
pub fn grammar(id: &str) -> Option<Language> {
    GRAMMARS
        .binary_search_by_key(&id, |(known, _)| known)
        .ok()
        .map(|index| GRAMMARS[index].1())
}

/// Every compiled-in grammar ID, sorted.
pub fn grammar_ids() -> impl Iterator<Item = &'static str> {
    GRAMMARS.iter().map(|(id, _)| *id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tree_sitter::Parser;

    #[test]
    fn grammar_ids_are_sorted_and_unique() {
        let ids: Vec<_> = grammar_ids().collect();
        assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(grammar("nope").map(|_| ()), None);
    }

    /// The in-memory extension test host lists the same grammars.
    #[test]
    fn fake_host_lists_every_grammar() {
        let fake = include_str!("../../../../scripts/extensions/testing/host/native.ts")
            .split("const GRAMMARS = [")
            .nth(1)
            .unwrap()
            .split("];")
            .next()
            .unwrap()
            .split('"')
            .skip(1)
            .step_by(2)
            .collect::<Vec<_>>();
        assert_eq!(fake, grammar_ids().collect::<Vec<_>>());
    }

    /// Every grammar's ABI is accepted by the linked tree-sitter runtime and
    /// parses a representative sample without errors.
    #[test]
    fn every_grammar_loads_and_parses() {
        let samples = [
            ("bash", "if [ -n \"$x\" ]; then echo hi; fi\n"),
            ("c", "int main(void) { return 0; }\n"),
            ("cpp", "int main() { return 0; }\n"),
            ("css", "a > b { color: red; }\n"),
            ("dockerfile", "FROM rust AS build\nRUN echo hi\n"),
            ("dtd", "<!ELEMENT a (b)>\n"),
            ("go", "package main\nfunc main() {}\n"),
            ("html", "<p class=\"x\">hi</p>\n"),
            ("ini", "[section]\nkey = value\n"),
            ("java", "class A { void f() {} }\n"),
            ("javascript", "const x = <div>{1}</div>;\n"),
            ("json", "{\"a\": [1, true, null]}\n"),
            ("just", "build:\n    cargo build\n"),
            ("kotlin", "fun main() {\n    println(\"hi\")\n}\n"),
            ("lua", "local x = 1\nprint(x)\n"),
            ("make", "all: main.o\n\tcc -o app main.o\n"),
            ("markdown", "# Title\n\n- item\n"),
            ("markdown_inline", "some *emphasis* and `code`"),
            ("python", "def f(x):\n    return x\n"),
            ("ruby", "class A\n  def f\n    1\n  end\nend\n"),
            ("rust", "fn main() { let x = 1; }\n"),
            ("sql", "SELECT a, count(*) FROM t WHERE b = 1 GROUP BY a;\n"),
            (
                "swift",
                "func greet(name: String) -> String { return \"hi \\(name)\" }\n",
            ),
            ("toml", "[table]\nkey = \"value\"\n"),
            ("tsx", "const x = <A b={1} />;\n"),
            ("typescript", "let x: number = 1;\n"),
            ("xml", "<a b=\"1\">text</a>\n"),
            ("yaml", "key:\n  - value\n"),
        ];
        assert_eq!(
            samples.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            grammar_ids().collect::<Vec<_>>()
        );
        for (id, sample) in samples {
            let mut parser = Parser::new();
            parser
                .set_language(&grammar(id).unwrap())
                .unwrap_or_else(|error| panic!("{id}: {error}"));
            let tree = parser.parse(sample, None).unwrap();
            assert!(
                !tree.root_node().has_error(),
                "{id}: {}",
                tree.root_node().to_sexp()
            );
        }
    }
}
