//! Console launcher for the editor: `knot --help`, argument errors, and exit
//! codes belong to a console program, while the editor itself has no console.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use knot_model::entry::{self, LaunchBatch, LaunchCommand};
use knot_model::launch_socket;

#[cfg(windows)]
const EDITOR: &str = "knot.exe";
#[cfg(not(windows))]
const EDITOR: &str = "knot";

/// `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP`: the editor shares neither
/// this console nor its Ctrl+C.
#[cfg(windows)]
const DETACHED: u32 = 0x0000_0008 | 0x0000_0200;

/// What the launcher does for a command line.
#[derive(Debug, PartialEq)]
enum Action {
    Print(String),
    Fail(String),
    /// The editor knows the build identity, so it prints it.
    Version,
    Open(LaunchBatch),
}

fn decide(arguments: Vec<String>, current_dir: &Path) -> Action {
    match entry::parse_launch_arguments(arguments, current_dir) {
        Ok(LaunchCommand::Help) => Action::Print(entry::USAGE.into()),
        Ok(LaunchCommand::Version) => Action::Version,
        Ok(LaunchCommand::Open(batch)) => Action::Open(batch),
        Err(error) => Action::Fail(error),
    }
}

/// Where the editor lives: beside the launcher, or one folder up when the
/// launcher sits in a `bin` folder. A launcher named like the editor (as
/// `bin\knot.exe` is when installed) is never its own candidate.
fn editor_candidates(launcher: &Path) -> Vec<PathBuf> {
    let Some(folder) = launcher.parent() else {
        return Vec::new();
    };
    let named_like_editor = launcher
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(EDITOR));
    let mut candidates = Vec::new();
    if !named_like_editor {
        candidates.push(folder.join(EDITOR));
    }
    if let Some(parent) = folder.parent() {
        candidates.push(parent.join(EDITOR));
    }
    candidates
}

fn find_editor() -> Result<PathBuf, String> {
    let launcher = std::env::current_exe().map_err(|error| error.to_string())?;
    editor_candidates(&launcher)
        .into_iter()
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| format!("cannot find {EDITOR} next to {}", launcher.display()))
}

/// The editor's arguments for a batch: absolute paths, so its working
/// directory does not matter.
fn editor_arguments(batch: &LaunchBatch) -> Vec<PathBuf> {
    batch
        .requests()
        .iter()
        .filter_map(|request| request.uri().as_url().to_file_path().ok())
        .collect()
}

/// Start the editor detached and return without waiting for it.
fn start_editor(batch: &LaunchBatch) -> Result<(), String> {
    let mut command = Command::new(find_editor()?);
    command
        .arg("--")
        .args(editor_arguments(batch))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(DETACHED);
    }
    command
        .spawn()
        .map(drop)
        .map_err(|error| format!("cannot start {EDITOR}: {error}"))
}

fn version() -> Result<(), String> {
    let output = Command::new(find_editor()?)
        .arg("--version")
        .output()
        .map_err(|error| format!("cannot run {EDITOR}: {error}"))?;
    print!("{}", String::from_utf8_lossy(&output.stdout));
    Ok(())
}

fn run() -> Result<(), (u8, String)> {
    let current_dir = std::env::current_dir().map_err(|error| (1, error.to_string()))?;
    match decide(std::env::args().collect(), &current_dir) {
        Action::Print(text) => {
            println!("{text}");
            Ok(())
        }
        Action::Fail(error) => Err((2, error)),
        Action::Version => version().map_err(|error| (1, error)),
        Action::Open(batch) => {
            if launch_socket::forward(&batch) {
                Ok(())
            } else {
                start_editor(&batch).map_err(|error| (1, error))
            }
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, error)) => {
            eprintln!("[knot] {error}");
            ExitCode::from(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decide_args(arguments: &[&str]) -> Action {
        decide(
            std::iter::once("knot")
                .chain(arguments.iter().copied())
                .map(String::from)
                .collect(),
            &std::env::temp_dir(),
        )
    }

    #[test]
    fn help_and_version_and_errors_are_decided_without_the_editor() {
        assert_eq!(decide_args(&["--help"]), Action::Print(entry::USAGE.into()));
        assert_eq!(decide_args(&["--version"]), Action::Version);
        assert!(
            matches!(decide_args(&["--nope"]), Action::Fail(error) if error.contains("--nope"))
        );
    }

    #[test]
    fn paths_open_as_a_batch_resolved_against_the_working_directory() {
        let Action::Open(batch) = decide_args(&["a.txt"]) else {
            panic!("expected an open");
        };
        assert_eq!(
            editor_arguments(&batch),
            [std::env::temp_dir().join("a.txt")]
        );
    }

    #[test]
    fn the_editor_is_searched_beside_the_launcher_then_one_folder_up() {
        let candidates = editor_candidates(&Path::new("root").join("bin").join("knot-cli"));
        assert_eq!(
            candidates,
            [
                Path::new("root").join("bin").join(EDITOR),
                Path::new("root").join(EDITOR)
            ]
        );
    }

    #[test]
    fn a_launcher_named_like_the_editor_is_not_its_own_editor() {
        let launcher = Path::new("root").join("bin").join(EDITOR.to_uppercase());
        assert_eq!(
            editor_candidates(&launcher),
            [Path::new("root").join(EDITOR)]
        );
    }
}
