fn main() {
    knot_bundled::build::compile_packages(&[
        "projects",
        "chrome",
        "find",
        "word-highlight",
        "search-everywhere",
        "explorer",
        "themes",
        "notifications",
    ]);
}
