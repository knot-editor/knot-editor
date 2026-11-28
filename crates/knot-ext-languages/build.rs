fn main() {
    knot_bundled::build::compile_packages(&[
        "language-c",
        "language-css",
        "language-go",
        "language-html",
        "language-java",
        "language-json",
        "language-markdown",
        "language-python",
        "language-rust",
        "language-shellscript",
        "language-toml",
        "language-tree-sitter-query",
        "language-typescript",
        "language-yaml",
    ]);
}
