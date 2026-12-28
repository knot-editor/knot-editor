//! Checks what the bundled language packages declare, taken together and
//! without starting the editor.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use knot_model::extensions::package::{InstalledPackage, bundled_package};
use knot_model::icons::IconColor;
use knot_model::languages::LanguageDefinition;
use knot_model::syntax::grammars::grammar_ids;
use knot_model::theme::CAPTURE_NAMES;

/// The predicates and directives the native engine evaluates; any other would
/// be ignored, so its pattern would match unconditionally.
const PREDICATES: &[&str] = &[
    "#eq?",
    "#not-eq?",
    "#any-eq?",
    "#any-not-eq?",
    "#match?",
    "#not-match?",
    "#any-match?",
    "#any-not-match?",
    "#any-of?",
    "#not-any-of?",
    "#set!",
];

/// Node predicates the indent evaluator adds to the engine's.
const INDENT_PREDICATES: &[&str] = &[
    "#has-parent?",
    "#not-has-parent?",
    "#kind-eq?",
    "#not-kind-eq?",
];

const INJECTION_CAPTURES: &[&str] = &["injection.content", "injection.language"];

const INDENT_CAPTURES: &[&str] = &[
    "indent.auto",
    "indent.begin",
    "indent.end",
    "indent.dedent",
    "indent.branch",
    "indent.ignore",
    "indent.align",
    "indent.zero",
];

fn packages() -> Vec<InstalledPackage> {
    let files = |files: &[(&str, &str)]| {
        files
            .iter()
            .map(|(path, text)| ((*path).to_owned(), Arc::from(*text)))
            .collect::<BTreeMap<_, _>>()
    };
    knot_ext_languages::PACKAGES
        .iter()
        .map(|source| {
            bundled_package(source.manifest, files(source.sources), &files(source.data)).unwrap()
        })
        .collect()
}

/// A query's source without comments and with empty string literals.
fn code(query: &str) -> String {
    let mut code = String::new();
    let mut chars = query.chars();
    while let Some(c) = chars.next() {
        match c {
            ';' => {
                chars.by_ref().find(|&c| c == '\n');
                code.push('\n');
            }
            '"' => {
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => _ = chars.next(),
                        '"' => break,
                        _ => {}
                    }
                }
                code.push_str("\"\"");
            }
            _ => code.push(c),
        }
    }
    code
}

/// The names following each `sigil` in a query's code.
fn names(query: &str, sigil: char) -> BTreeSet<String> {
    code(query)
        .split(sigil)
        .skip(1)
        .map(|rest| {
            rest.chars()
                .take_while(|&c| c.is_alphanumeric() || "_.-?!".contains(c))
                .collect()
        })
        .filter(|name: &String| !name.is_empty())
        .collect()
}

/// Every non-empty query of a language, with its kind.
fn queries(language: &LanguageDefinition) -> [(&'static str, &str); 6] {
    let queries = &language.queries;
    [
        ("highlights", &queries.highlights),
        ("injections", &queries.injections),
        ("indents", &queries.indents),
        ("folds", &queries.folds),
        ("symbols", &queries.symbols),
        ("textobjects", &queries.textobjects),
    ]
}

fn check_queries(language: &LanguageDefinition) {
    let id = &language.info.id;
    for (kind, source) in queries(language) {
        let allowed: Option<&[&str]> = match kind {
            "highlights" => Some(CAPTURE_NAMES),
            "injections" => Some(INJECTION_CAPTURES),
            "indents" => Some(INDENT_CAPTURES),
            "folds" => Some(&["fold"]),
            _ => None,
        };
        if let Some(allowed) = allowed {
            let unknown = names(source, '@')
                .into_iter()
                .filter(|name| !name.starts_with('_') && !allowed.contains(&name.as_str()))
                .collect::<Vec<_>>();
            assert!(unknown.is_empty(), "{id} {kind} captures {unknown:?}");
        }
        for name in names(source, '#') {
            let predicate = format!("#{name}");
            assert!(
                PREDICATES.contains(&predicate.as_str())
                    || (kind == "indents" && INDENT_PREDICATES.contains(&predicate.as_str())),
                "{id} {kind} uses {predicate}"
            );
        }
    }
}

fn check_editing(language: &LanguageDefinition) {
    let id = &language.info.id;
    let editing = &language.editing;
    let mut tokens = Vec::new();
    if let Some(comments) = &editing.comments {
        tokens.extend(comments.line.iter());
        tokens.extend(
            comments
                .block
                .iter()
                .flat_map(|(open, close)| [open, close]),
        );
    }
    let brackets = editing.brackets.as_deref().unwrap_or_default();
    tokens.extend(brackets.iter().flat_map(|pair| [&pair.open, &pair.close]));
    for token in tokens {
        assert!(
            !token.is_empty() && token.trim() == token,
            "{id} token {token:?}"
        );
    }
    let opens = brackets
        .iter()
        .map(|pair| &pair.open)
        .collect::<BTreeSet<_>>();
    assert_eq!(opens.len(), brackets.len(), "{id} repeats a bracket opener");
}

/// Every `file.<id>` icon names a language of its package, in a color the
/// package declares.
fn check_file_icons(package: &InstalledPackage) {
    let name = &package.manifest.name;
    let contributions = &package.contributions;
    let icons = contributions
        .icons
        .iter()
        .filter_map(|(icon, definition)| Some((icon.strip_prefix("file.")?, definition)))
        .collect::<Vec<_>>();
    assert!(!icons.is_empty(), "{name} has no file icon");
    for (id, definition) in icons {
        assert!(
            contributions.languages.iter().any(|l| l.info.id == id),
            "{name}: file.{id} has no language"
        );
        if let IconColor::Key(color) = &definition.color {
            assert!(
                contributions.colors.iter().any(|c| &c.key == color),
                "{name}: file.{id} uses undeclared {color}"
            );
        }
    }
}

/// The names after `#set! injection.language` in a query.
fn injected(query: &str) -> impl Iterator<Item = &str> {
    query
        .split("#set! injection.language \"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
}

#[test]
fn bundled_language_definitions_are_consistent() {
    let packages = packages();
    for package in &packages {
        check_file_icons(package);
    }
    let languages = packages
        .iter()
        .flat_map(|package| &package.contributions.languages)
        .collect::<Vec<_>>();
    for language in &languages {
        check_queries(language);
        check_editing(language);
    }

    let used = languages
        .iter()
        .map(|language| language.info.grammar.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(used, grammar_ids().collect(), "a grammar has no language");

    let registered = languages
        .iter()
        .flat_map(|l| std::iter::once(&l.info.id).chain(&l.info.file_extensions))
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    for language in &languages {
        for (kind, source) in queries(language) {
            for name in injected(source) {
                assert!(
                    registered.contains(name),
                    "{} {kind} injects unregistered {name}",
                    language.info.id
                );
            }
        }
    }

    let mut claims = BTreeMap::new();
    for language in &languages {
        let info = &language.info;
        for (field, patterns) in [
            ("fileNames", &info.file_names),
            ("fileExtensions", &info.file_extensions),
            ("interpreters", &info.interpreters),
        ] {
            for pattern in patterns {
                let other = claims.insert((field, pattern.to_lowercase()), info.id.as_str());
                assert_eq!(other, None, "{field} {pattern} is claimed twice");
            }
        }
    }
    for (id, field, pattern) in [
        ("json", "fileExtensions", "geojson"),
        ("json", "fileNames", "flake.lock"),
        ("jsonc", "fileExtensions", "code-workspace"),
        ("jsonc", "fileNames", ".swcrc"),
        ("shellscript", "fileNames", ".envrc"),
        ("shellscript", "fileNames", ".env"),
        ("shellscript", "fileNames", "PKGBUILD"),
        ("ini", "fileNames", ".editorconfig"),
        ("ini", "fileNames", "setup.cfg"),
        ("ini", "fileExtensions", "cfg"),
        ("yaml", "fileNames", ".clang-format"),
        ("dockerfile", "fileNames", "Containerfile"),
        ("make", "fileNames", "GNUmakefile"),
        ("make", "fileExtensions", "mk"),
        ("toml", "fileNames", "uv.lock"),
        ("toml", "fileNames", "rust-toolchain"),
        ("python", "interpreters", "uv"),
        ("python", "interpreters", "pypy3"),
        ("ruby", "fileNames", "Gemfile"),
        ("ruby", "fileExtensions", "rake"),
        ("kotlin", "fileExtensions", "kts"),
        ("markdown", "fileExtensions", "mkdn"),
        ("xml", "fileExtensions", "csproj"),
        ("xml", "fileExtensions", "svg"),
        ("dtd", "fileExtensions", "dtd"),
        ("html", "fileExtensions", "xhtml"),
    ] {
        let claimant = claims.get(&(field, pattern.to_lowercase()));
        assert_eq!(claimant, Some(&id), "{field} {pattern}");
    }

    for id in [
        "dockerfile",
        "dtd",
        "ini",
        "javascript",
        "javascriptreact",
        "just",
        "make",
        "markdown",
        "python",
        "rust",
        "sql",
        "toml",
        "typescript",
        "typescriptreact",
        "xml",
    ] {
        let language = languages.iter().find(|l| l.info.id == id).unwrap();
        let comments = language.editing.comments.as_ref();
        assert!(
            comments.is_some_and(|c| !c.line.is_empty() || c.block.is_some()),
            "{id} declares no comments"
        );
    }

    let markdown = languages.iter().find(|l| l.info.id == "markdown").unwrap();
    assert_eq!(markdown.settings["editor.softWrap"], true);
}
