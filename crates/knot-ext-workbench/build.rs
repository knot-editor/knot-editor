fn main() {
    knot_bundled::build::compile_packages(&[
        "projects",
        "chrome",
        "find",
        "word-highlight",
        "words",
        "search-everywhere",
        "search",
        "explorer",
        "outline",
        "bookmarks",
        "themes",
        "notifications",
    ]);
}
