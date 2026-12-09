fn main() {
    knot_bundled::build::compile_packages(&[
        "projects",
        "chrome",
        "find",
        "word-highlight",
        "words",
        "search-everywhere",
        "start",
        "search",
        "explorer",
        "outline",
        "bookmarks",
        "themes",
        "notifications",
    ]);
}
