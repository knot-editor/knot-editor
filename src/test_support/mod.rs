//! A driver for testing the real product from outside the library.
//!
//! [`TestProduct`] starts the application with the packages a test chooses,
//! and [`TestEditor`] drives one editor session through keys, commands, and
//! documents. A [launched](TestProduct::launch) product has windows, which
//! [`TestWindow`] drives through keys and commands without a native window
//! unless the test [asks for one](TestProduct::launch_windowed), and durable
//! state that a relaunch reads back. Both report what the product shows as plain data, so tests
//! exercise the real editor and packages without reaching into the
//! library's internals. [`cases`] reads the case files packages keep beside
//! their sources, and [`editing`] runs one editing action in a bare editor.
//!
//! Tests wait with [`settle`] (never gpui's own parking call, which does not
//! wait for packages; `scripts/check-test-calls.sh` rejects it), move the fake
//! clock with [`advance`], the only place that may, so timers fire and the
//! run settles, and wait for events from real threads with [`wait_until`].

pub mod cases;
pub mod git;

pub use crate::app::driver::application::{HeldReads, Retained};
pub use crate::app::driver::editor::{TestEditor, Work};
pub use crate::app::driver::product::{Language, LoadEntry, ServedFiles, TestProduct};
pub use crate::app::driver::window::{
    CompositeEditor, EditorTab, TestCommand, TestTree, TestWindow,
};
pub use crate::app::tree_view::bench::LongTree;
pub use knot_model::editor::FoldReveal;
pub use knot_model::large_documents;
pub use knot_model::syntax::textobjects::{TextObject, TextObjectMatch};
pub use knot_protocol::CommandOutcome;

/// One editing action run in a bare editor, without a session or window.
pub mod editing {
    pub use crate::app::driver::editing::{Action, BACKSPACE, Outcome, run};
}

pub use crate::app::driver::{advance, park, settle, wait_until, wait_until_eq};

/// A temporary directory named by its resolved path, for a test that watches
/// a Git repository made in it. The system's temporary directory can be
/// reached through a symlink (on macOS `/var` is `/private/var`), while Git
/// reports resolved paths: a repository's metadata would then lie outside the
/// workspace root as spelled, and each watch of it would start an operating
/// system watch of its own instead of sharing the root's. On Windows the
/// resolved path loses its `\\?\` prefix, which Git reads as a network host.
pub fn resolved_tempdir() -> tempfile::TempDir {
    let resolved = std::fs::canonicalize(std::env::temp_dir()).unwrap();
    let parent = match resolved.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(plain) => std::path::PathBuf::from(plain),
        None => resolved,
    };
    tempfile::tempdir_in(parent).unwrap()
}

/// Make saving `file` fail (or work again). Saves replace the file through a
/// sibling temporary, so on Unix a read-only directory blocks them and on
/// Windows, where directory attributes do not, a read-only file does.
pub fn block_saves(file: &std::path::Path, blocked: bool) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if blocked { 0o555 } else { 0o755 };
        let directory = file.parent().unwrap();
        std::fs::set_permissions(directory, std::fs::Permissions::from_mode(mode)).unwrap();
    }
    #[cfg(not(unix))]
    {
        let mut permissions = std::fs::metadata(file).unwrap().permissions();
        permissions.set_readonly(blocked);
        std::fs::set_permissions(file, permissions).unwrap();
    }
}
