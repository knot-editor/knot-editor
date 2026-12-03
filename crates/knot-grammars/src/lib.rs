//! The tree-sitter grammars Knot compiles in, one [`LanguageFn`] each.

use tree_sitter_language::LanguageFn;

macro_rules! grammar {
    ($(#[$meta:meta])* $name:ident, $symbol:ident) => {
        unsafe extern "C" {
            fn $symbol() -> *const ();
        }
        $(#[$meta])*
        pub const $name: LanguageFn = unsafe { LanguageFn::from_raw($symbol) };
    };
}

grammar!(
    /// The Rust grammar.
    RUST,
    tree_sitter_rust
);
