fn main() {
    knot_bundled::build::compile_packages(&[
        "projects",
        "chrome",
        "find",
        "word-highlight",
        "words",
        "search-everywhere",
        "welcome",
        "search",
        "explorer",
        "outline",
        "bookmarks",
        "themes",
        "notifications",
        "keymaps",
    ]);
}
