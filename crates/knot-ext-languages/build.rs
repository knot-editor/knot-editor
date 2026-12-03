fn main() {
    knot_bundled::build::compile_packages(&[
        "language-css",
        "language-go",
        "language-html",
        "language-java",
        "language-json",
        "language-markdown",
        "language-python",
        "language-rust",
        "language-shellscript",
        "language-sql",
        "language-toml",
        "language-typescript",
        "language-xml",
        "language-yaml",
    ]);
}
