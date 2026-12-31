//! The `git` program for tests: one environment isolated from the machine's
//! config, and helpers that assert git's exit status.
use std::path::Path;
use std::process::{Command, Output};

/// Points git at no config of the user or the system and a fixed identity.
/// The driver gives it to the processes extensions start too.
/// `GIT_OPTIONAL_LOCKS=0` keeps a test's reads from taking the index lock the
/// extension needs.
pub(crate) const ENVIRONMENT: &[(&str, &str)] = &[
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_AUTHOR_NAME", "T"),
    ("GIT_AUTHOR_EMAIL", "t@example.com"),
    ("GIT_COMMITTER_NAME", "T"),
    ("GIT_COMMITTER_EMAIL", "t@example.com"),
    ("GIT_OPTIONAL_LOCKS", "0"),
    // Local-path remotes and unsigned commits, for every repository.
    ("GIT_CONFIG_COUNT", "4"),
    ("GIT_CONFIG_KEY_0", "protocol.file.allow"),
    ("GIT_CONFIG_VALUE_0", "always"),
    ("GIT_CONFIG_KEY_1", "commit.gpgsign"),
    ("GIT_CONFIG_VALUE_1", "false"),
    // Without a config file, git still reads the user's `~/.config/git/ignore`
    // and `~/.config/git/attributes`.
    ("GIT_CONFIG_KEY_2", "core.excludesFile"),
    ("GIT_CONFIG_VALUE_2", "/dev/null"),
    ("GIT_CONFIG_KEY_3", "core.attributesFile"),
    ("GIT_CONFIG_VALUE_3", "/dev/null"),
];

/// `git args` in `directory`, isolated and not yet run.
pub fn command(directory: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command
        .args(args)
        .current_dir(directory)
        .envs(ENVIRONMENT.iter().copied());
    command
}

/// Runs `git args` in `directory` and returns its output, whatever its status.
pub fn run(directory: &Path, args: &[&str]) -> Output {
    command(directory, args).output().unwrap()
}

/// Runs `git args` in `directory`, which must succeed, and returns its stdout.
#[track_caller]
pub fn git(directory: &Path, args: &[&str]) -> String {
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
pub fn git_trimmed(directory: &Path, args: &[&str]) -> String {
    git(directory, args).trim().to_owned()
}

/// A repository in `directory` on `main` whose HEAD holds `files`. Line
/// endings are never converted, since the tests write working-tree files
/// directly.
#[track_caller]
pub fn repository(directory: &Path, files: &[(&str, &[u8])]) {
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
