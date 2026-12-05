//! The `git` program for the tests: one isolated environment and helpers that
//! assert git's exit status.
use std::path::Path;
use std::process::{Command, Output};
use std::sync::Once;

/// Points git at no global or system config and a fixed identity, for this
/// process and the extension's git, which inherits it. `GIT_OPTIONAL_LOCKS=0`
/// keeps status polling from taking the index lock the extension needs.
fn isolate() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let environment = [
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_AUTHOR_NAME", "T"),
            ("GIT_AUTHOR_EMAIL", "t@example.com"),
            ("GIT_COMMITTER_NAME", "T"),
            ("GIT_COMMITTER_EMAIL", "t@example.com"),
            ("GIT_OPTIONAL_LOCKS", "0"),
            // Local-path remotes and unsigned commits, for every repository.
            ("GIT_CONFIG_COUNT", "2"),
            ("GIT_CONFIG_KEY_0", "protocol.file.allow"),
            ("GIT_CONFIG_VALUE_0", "always"),
            ("GIT_CONFIG_KEY_1", "commit.gpgsign"),
            ("GIT_CONFIG_VALUE_1", "false"),
        ];
        for (name, value) in environment {
            // SAFETY: this runs once, before the process starts any git.
            unsafe { std::env::set_var(name, value) };
        }
    });
}

/// Runs `git args` in `directory` and returns its output, whatever its status.
pub(crate) fn run(directory: &Path, args: &[&str]) -> Output {
    isolate();
    Command::new("git")
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap()
}

/// Runs `git args` in `directory`, which must succeed, and returns its stdout.
#[track_caller]
pub(crate) fn git(directory: &Path, args: &[&str]) -> String {
    let output = run(directory, args);
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// `git` with the surrounding whitespace of its stdout removed.
#[track_caller]
pub(crate) fn git_trimmed(directory: &Path, args: &[&str]) -> String {
    git(directory, args).trim().to_owned()
}

/// A repository in `directory` on `main` whose HEAD holds `files`. Line
/// endings are never converted, since the tests write working-tree files
/// directly.
#[track_caller]
pub(crate) fn repository(directory: &Path, files: &[(&str, &[u8])]) {
    std::fs::create_dir_all(directory).unwrap();
    git(directory, &["init", "-q", "-b", "main"]);
    for (name, content) in files {
        let path = directory.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    git(directory, &["add", "."]);
    git(directory, &["commit", "-q", "-m", "base", "--allow-empty"]);
}

/// What `git diff --cached` shows for `file`: the added and removed lines.
#[track_caller]
pub(crate) fn cached_changes(directory: &Path, file: &str) -> Vec<String> {
    git(directory, &["diff", "--cached", "--unified=0", "--", file])
        .lines()
        .filter(|line| {
            (line.starts_with('+') || line.starts_with('-'))
                && !line.starts_with("+++")
                && !line.starts_with("---")
        })
        .map(str::to_owned)
        .collect()
}
