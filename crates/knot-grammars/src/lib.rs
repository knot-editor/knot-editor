//! The tree-sitter grammars Knot compiles in, one [`LanguageFn`] each.

use tree_sitter_language::LanguageFn;

macro_rules! grammar {
    ($(#[$meta:meta])* $name:ident, $symbol:ident) => {
        unsafe extern "C" {
            fn $symbol() -> *const ();
        }
        $(#[$meta])*
        pub const $name: LanguageFn =
            // SAFETY: `$symbol` is a compiled tree-sitter C parser entry point.
            unsafe { LanguageFn::from_raw($symbol) };
    };
}

grammar!(
    /// The bash grammar.
    BASH,
    tree_sitter_bash
);
grammar!(
    /// The c grammar.
    C,
    tree_sitter_c
);
grammar!(
    /// The cpp grammar.
    CPP,
    tree_sitter_cpp
);
grammar!(
    /// The css grammar.
    CSS,
    tree_sitter_css
);
grammar!(
    /// The dockerfile grammar.
    DOCKERFILE,
    tree_sitter_dockerfile
);
grammar!(
    /// The dtd grammar.
    DTD,
    tree_sitter_dtd
);
grammar!(
    /// The go grammar.
    GO,
    tree_sitter_go
);
grammar!(
    /// The html grammar.
    HTML,
    tree_sitter_html
);
grammar!(
    /// The ini grammar.
    INI,
    tree_sitter_ini
);
grammar!(
    /// The java grammar.
    JAVA,
    tree_sitter_java
);
grammar!(
    /// The javascript grammar.
    JAVASCRIPT,
    tree_sitter_javascript
);
grammar!(
    /// The json grammar.
    JSON,
    tree_sitter_json
);
grammar!(
    /// The just grammar.
    JUST,
    tree_sitter_just
);
grammar!(
    /// The kotlin grammar.
    KOTLIN,
    tree_sitter_kotlin
);
grammar!(
    /// The lua grammar.
    LUA,
    tree_sitter_lua
);
grammar!(
    /// The make grammar.
    MAKE,
    tree_sitter_make
);
grammar!(
    /// The markdown grammar.
    MARKDOWN,
    tree_sitter_markdown
);
grammar!(
    /// The markdown_inline grammar.
    MARKDOWN_INLINE,
    tree_sitter_markdown_inline
);
grammar!(
    /// The python grammar.
    PYTHON,
    tree_sitter_python
);
grammar!(
    /// The ruby grammar.
    RUBY,
    tree_sitter_ruby
);
grammar!(
    /// The rust grammar.
    RUST,
    tree_sitter_rust
);
grammar!(
    /// The sql grammar.
    SQL,
    tree_sitter_sql
);
grammar!(
    /// The swift grammar.
    SWIFT,
    tree_sitter_swift
);
grammar!(
    /// The toml grammar.
    TOML,
    tree_sitter_toml
);
grammar!(
    /// The tsx grammar.
    TSX,
    tree_sitter_tsx
);
grammar!(
    /// The typescript grammar.
    TYPESCRIPT,
    tree_sitter_typescript
);
grammar!(
    /// The xml grammar.
    XML,
    tree_sitter_xml
);
grammar!(
    /// The yaml grammar.
    YAML,
    tree_sitter_yaml
);
