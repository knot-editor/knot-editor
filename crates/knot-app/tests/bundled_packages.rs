//! Every bundled package together under product startup.
use gpui::TestAppContext;

use knot::test_support::TestProduct;
use knot_app::packages;

#[gpui::test]
fn bundled_packages_load_with_product_discovery(cx: &mut TestAppContext) {
    let product = TestProduct::start(packages(), cx);
    let report = product.load_report(cx);
    for name in [
        "@knot/projects",
        "@knot/find",
        "@knot/word-highlight",
        "@knot/words",
        "@knot/search-everywhere",
        "@knot/search",
        "@knot/welcome",
        "@knot/outline",
        "@knot/keymaps",
        "@knot/project-settings",
        "@knot/tasks",
        "@knot/language-c",
        "@knot/language-cpp",
        "@knot/language-css",
        "@knot/language-dockerfile",
        "@knot/language-go",
        "@knot/language-html",
        "@knot/language-ini",
        "@knot/language-java",
        "@knot/language-json",
        "@knot/language-just",
        "@knot/language-kotlin",
        "@knot/language-lua",
        "@knot/language-make",
        "@knot/language-markdown",
        "@knot/language-python",
        "@knot/language-ruby",
        "@knot/language-rust",
        "@knot/language-shellscript",
        "@knot/language-sql",
        "@knot/language-swift",
        "@knot/language-toml",
        "@knot/language-typescript",
        "@knot/language-xml",
        "@knot/language-yaml",
        "@knot/themes",
        "@knot/vim",
    ] {
        let entry = report
            .iter()
            .find(|entry| entry.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("{name} was not discovered"));
        // A query that fails to compile rejects its registration and so
        // fails the package's start.
        assert!(entry.loaded, "{name}: {}", entry.detail);
    }
    // Every compiled-in grammar has a language, so every bundled query
    // compiled against its grammar.
    let languages = product.languages(cx);
    let mut grammars: Vec<_> = languages
        .iter()
        .map(|language| language.grammar.as_str())
        .collect();
    grammars.sort();
    grammars.dedup();
    assert_eq!(grammars, TestProduct::grammar_ids());
    assert!(
        languages
            .iter()
            .any(|language| language.id == "typescriptreact")
    );

    // The bundled themes include the native selection's defaults, so startup
    // resolves Knot Islands Dark rather than the native fallback colors.
    product.apply_startup_theme(cx);
    assert!(product.theme_is_dark(cx));
    assert_ne!(
        Some(product.theme_color("editor.background", cx)),
        TestProduct::parse_color("#2b2d30")
    );
}

/// A keyword is a trimmed, unique search hint the title does not already say.
#[gpui::test]
fn command_keywords_add_words_the_title_lacks(cx: &mut TestAppContext) {
    let product = TestProduct::start(packages(), cx);
    let commands = product.command_keywords(cx);
    assert!(!commands.is_empty(), "no bundled command declares keywords");
    for (title, keywords) in commands {
        let title = title.to_lowercase();
        for (index, keyword) in keywords.iter().enumerate() {
            assert_eq!(
                keyword.trim(),
                keyword,
                "{title}: {keyword:?} is not trimmed"
            );
            assert!(!keyword.is_empty(), "{title}: blank keyword");
            assert!(
                !title.contains(&keyword.to_lowercase()),
                "{title}: {keyword:?} is already in the title"
            );
            assert!(
                !keywords[..index].contains(keyword),
                "{title}: {keyword:?} is repeated"
            );
        }
    }
}

/// Every binding of every preset names a command the started product knows,
/// and no preset binds a key twice.
#[gpui::test]
fn every_preset_binding_names_a_registered_command(cx: &mut TestAppContext) {
    let product = TestProduct::start(packages(), cx);
    let commands = product.command_names(cx);
    let presets = product.keymap_presets(cx);
    assert!(presets.iter().any(|preset| preset.name == "vscode"));
    assert!(presets.iter().any(|preset| preset.name == "intellij"));
    for preset in presets {
        let mut seen = std::collections::HashSet::new();
        for binding in preset.bindings {
            let slot = (
                binding.key.clone(),
                binding.view.clone(),
                binding.context.clone(),
            );
            assert!(
                seen.insert(slot),
                "{}: {} is bound twice",
                preset.name,
                binding.key
            );
            if let Some(command) = binding.command {
                assert!(
                    commands.contains(command.name.as_ref()),
                    "{}: {} names unknown command {}",
                    preset.name,
                    binding.key,
                    command.name
                );
            }
        }
    }
}
