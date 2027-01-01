//! Knot's native application shell.

use std::sync::{Arc, Mutex};

use knot_protocol::CommandOutcome;

use gpui::*;

mod app_directories;
mod application_observation;
mod assets;
mod autosave;
mod build_info;
mod command_palette;
mod commands;
mod completion;
mod composite_view;
mod convert;
mod documents;
mod editor;
#[cfg(test)]
pub(crate) use extensions::host::handlers as declared_host;
mod extensions;
mod file_index;
mod file_watch;
mod folder_config;
use knot_model::{entry, filesystem, indentation, keys, open, resource, style, syntax, workspace};
mod icons;
mod keycaps;
mod languages;
mod launcher;
pub(crate) mod logging;
pub mod model;
mod perf;
mod personal_config;
mod picker;
mod picker_queries;
mod popup_menu;
mod prepaint;
mod product;
mod shell_command;
mod view_state_memory;
#[cfg(any(test, feature = "test-support"))]
pub(crate) use product::driver;
mod design_system;
mod layout_sizes;
mod layout_view;
mod link_open;
mod menus;
mod notifications;
mod record_store;
mod recovery;
mod resource_decorations;
mod running;
mod scrollbar;
mod settings;
mod status_bar;
mod terminal;
mod text_input;
mod theme;
mod themes;
pub(crate) mod tool_layout;
mod tooltip;
mod transient;
pub(crate) mod tree_view;
mod typography;
mod view_controls;
mod view_layout;
mod view_tree;
mod web_view;
mod window_record;
mod window_titles;
#[cfg(any(test, feature = "test-support"))]
mod work_counts;
mod workbench;
mod workspace_trust;
mod zoom;

use command_palette::CommandPalette;

/// Lets real threads wake foreground tasks under gpui's deterministic test
/// scheduler, which otherwise fails the test. Extension workers, PTY readers,
/// and storage threads finish work that foreground tasks await.
fn allow_thread_wakeups(cx: &App) {
    #[cfg(any(test, feature = "test-support"))]
    if cx.background_executor().is_test() {
        cx.background_executor().allow_parking();
    }
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = cx;
}

const EDITOR_KEY_CONTEXT: &str = "editor";
const TREE_KEY_CONTEXT: &str = "tree";
const TERMINAL_KEY_CONTEXT: &str = "terminal";
const PALETTE_KEY_CONTEXT: &str = "palette";
const TEXT_INPUT_KEY_CONTEXT: &str = "text_input";
const TRANSIENT_KEY_CONTEXT: &str = "transient";

struct CommandCompletionState {
    sender: Option<tokio::sync::oneshot::Sender<CommandOutcome>>,
    /// Set for a command the user started: what a failed outcome logs.
    user_command: Option<UserCommand>,
}

/// A command the user started and the handler that owns it.
struct UserCommand {
    name: String,
    owner: String,
}

#[derive(Clone)]
pub(crate) struct CommandCompletion {
    state: Arc<Mutex<CommandCompletionState>>,
}

impl PartialEq for CommandCompletion {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.state, &other.state)
    }
}

impl CommandCompletion {
    fn new() -> (Self, tokio::sync::oneshot::Receiver<CommandOutcome>) {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        (
            Self {
                state: Arc::new(Mutex::new(CommandCompletionState {
                    sender: Some(sender),
                    user_command: None,
                })),
            },
            receiver,
        )
    }

    /// Marks the command as started by the user, so a failed outcome is
    /// logged with its name and owner.
    fn started_by_user(&self, name: String, owner: String) {
        self.state
            .lock()
            .expect("command completion lock poisoned")
            .user_command = Some(UserCommand { name, owner });
    }

    /// Logs a failed outcome of a command the user started, once.
    fn log_user_outcome(&self, outcome: &CommandOutcome) {
        let user_command = self
            .state
            .lock()
            .expect("command completion lock poisoned")
            .user_command
            .take();
        let Some(UserCommand { name, owner }) = user_command else {
            return;
        };
        match outcome {
            CommandOutcome::HandlerFailure { message } => tracing::error!(
                target: "knot::extensions",
                "command {name} ({owner}) failed: {message}"
            ),
            CommandOutcome::InvalidArgument { message } => tracing::warn!(
                target: "knot::config",
                "command {name} ({owner}) rejected its arguments: {message}"
            ),
            _ => {}
        }
    }

    fn complete(&self, outcome: CommandOutcome) {
        let sender = self
            .state
            .lock()
            .expect("command completion lock poisoned")
            .sender
            .take();
        if let Some(sender) = sender {
            self.log_user_outcome(&outcome);
            let _ = sender.send(outcome);
        }
    }
}

#[cfg_attr(
    not(test),
    allow(dead_code, reason = "product callers read only the completion")
)]
struct CommandExecution {
    id: knot_protocol::CommandInvocationId,
    completion: tokio::sync::oneshot::Receiver<CommandOutcome>,
}

/// Runs the product on the application `create_application` makes for the
/// binary's platform, once no running Knot took the launch,
/// with the compiled-in `packages` beside installed ones.
pub fn run(
    create_application: impl FnOnce() -> Application,
    packages: &'static [knot_bundled::BundledSource],
) {
    knot_model::perf::mark_process_start();
    let command = entry::parse_launch_arguments(
        std::env::args(),
        &std::env::current_dir().expect("Knot requires a current working directory"),
    )
    .unwrap_or_else(|error| {
        // Logging starts once the arguments are valid; the error goes to the
        // terminal that ran the command.
        eprintln!("[knot] {error}");
        std::process::exit(2);
    });
    let batch = match command {
        entry::LaunchCommand::Version => {
            println!("{}", build_info::summary());
            return;
        }
        entry::LaunchCommand::Help => {
            println!("{}", entry::USAGE);
            return;
        }
        entry::LaunchCommand::Open(batch) => batch,
    };
    let directories = app_directories::ApplicationDirectories::resolve();
    logging::install(directories.log.as_deref());
    knot_model::perf::milestone("logging installed");
    if knot_model::launch_socket::forward(&batch) || launcher::start_bundle(&batch) {
        return;
    }
    let listener = knot_model::launch_socket::bind()
        .map_err(
            |error| tracing::warn!(target: "knot::launch", "launch socket unavailable: {error}"),
        )
        .ok();
    typography::disable_font_smoothing();
    // Icons load their glyphs by asset path.
    let application = create_application().with_assets(assets::KnotAssets);
    knot_model::perf::milestone("application created");
    product::run(application, batch, listener, packages, directories);
}
