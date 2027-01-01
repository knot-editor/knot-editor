//! The application started headless with chosen packages.

use crate::app::convert::ThemePaint as _;
use std::ops::Range;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{AppContext, Hsla, TestAppContext};
use serde_json::Value;

use super::editor::TestEditor;
use super::headless::HeadlessWindows;
use super::settle;
use super::setup::{install_globals, install_host, install_launch_gate, wait_for_product_startup};
use crate::app::extensions::load::LoadResult;
use crate::app::filesystem::{
    FileSystemProvider, FileSystemProviderRegistry, MemoryFileSystemProvider,
};
use crate::app::model::{Buffer, BufferModel};
use crate::app::product::{ApplicationDocuments, ApplicationFileSystems};
use crate::app::resource::ResourceUri;
use crate::app::settings::{ApplicationSettings, SettingsScope};

/// The product under a personal config with no installed packages, either
/// started without a window or [launched](TestProduct::launch). It keeps
/// the directories startup read from and its durable state.
pub struct TestProduct {
    pub(super) config: tempfile::TempDir,
    pub(super) extensions: tempfile::TempDir,
    pub(super) state: tempfile::TempDir,
}

/// One package's outcome in the startup report.
#[derive(Clone, Debug)]
pub struct LoadEntry {
    pub name: Option<String>,
    pub loaded: bool,
    /// The outcome as the report shows it.
    pub detail: String,
}

/// A registered language and the editing features it declares.
#[derive(Clone, Debug)]
pub struct Language {
    pub id: String,
    pub grammar: String,
    /// It declares line comment tokens.
    pub line_comments: bool,
    /// It declares block comment delimiters.
    pub block_comments: bool,
    /// It registers a non-empty indents query.
    pub indents: bool,
    /// It registers bracket pairs.
    pub brackets: bool,
    /// It registers a folds query.
    pub folds: bool,
    /// It registers a symbols query.
    pub symbols: bool,
    /// It registers a textobjects query.
    pub textobjects: bool,
}

/// Files served from memory to the product's file-system providers.
pub struct ServedFiles(Arc<MemoryFileSystemProvider>);

impl ServedFiles {
    /// The text the file at `uri` holds now.
    pub fn read(&self, uri: &str) -> String {
        let file = pollster::block_on(self.0.read(ResourceUri::parse(uri).unwrap())).unwrap();
        String::from_utf8(file.bytes).unwrap()
    }

    /// Replaces the text of the file at `uri`, as an edit outside Knot.
    pub fn write(&self, uri: &str, text: &str) {
        self.0
            .seed_file(ResourceUri::parse(uri).unwrap(), text.as_bytes())
            .unwrap();
    }
}

impl TestProduct {
    /// Start `packages` with an empty personal config, and require that each
    /// one loaded.
    pub fn start(
        packages: &'static [knot_bundled::BundledSource],
        cx: &mut TestAppContext,
    ) -> Self {
        Self::start_with_post_init(packages, None, cx)
    }

    /// Start `packages` under a personal config whose `post-init.js` is
    /// `post_init`, when given, and require that each one loaded.
    pub fn start_with_post_init(
        packages: &'static [knot_bundled::BundledSource],
        post_init: Option<&str>,
        cx: &mut TestAppContext,
    ) -> Self {
        Self::start_with_config(packages, None, post_init, cx)
    }

    /// Start `packages` under a personal config with the given `pre-init.js`
    /// and `post-init.js`, and require that each one loaded but those
    /// `extensions.disabled` names.
    pub fn start_with_config(
        packages: &'static [knot_bundled::BundledSource],
        pre_init: Option<&str>,
        post_init: Option<&str>,
        cx: &mut TestAppContext,
    ) -> Self {
        let product = Self::new_directories();
        if let Some(source) = pre_init {
            std::fs::write(product.config.path().join("pre-init.js"), source).unwrap();
        }
        if let Some(source) = post_init {
            std::fs::write(product.config.path().join("post-init.js"), source).unwrap();
        }
        install_globals(cx);
        cx.update(HeadlessWindows::install);
        // Product startup binds keys before packages start, so they can bind theirs.
        cx.update(super::super::launch::bind_product_keys);
        install_launch_gate(cx);
        let host = cx.update(install_host);
        host.update(cx, |host, cx| {
            host.set_bundled_packages(packages);
            host.start_product_startup(
                Ok(product.config.path().to_path_buf()),
                Ok(product.extensions.path().to_path_buf()),
                cx,
            )
        });
        assert!(wait_for_product_startup(cx));
        let failures: Vec<_> = product
            .load_report(cx)
            .into_iter()
            .filter(|entry| {
                !entry.loaded && !entry.detail.contains("disabled by extensions.disabled")
            })
            .collect();
        assert!(failures.is_empty(), "{failures:?}");
        // Launch opens a window when nothing else does; close it, since a
        // window reports every change it sees.
        super::application::close_all_windows(cx);
        product
    }

    pub(super) fn new_directories() -> Self {
        Self {
            config: tempfile::tempdir().unwrap(),
            extensions: tempfile::tempdir().unwrap(),
            state: tempfile::tempdir().unwrap(),
        }
    }

    /// Each package startup discovered, with its outcome.
    pub fn load_report(&self, cx: &mut TestAppContext) -> Vec<LoadEntry> {
        let report = cx
            .read(crate::app::extensions::host::startup_report)
            .unwrap();
        report
            .report
            .entries
            .iter()
            .map(|entry| LoadEntry {
                name: entry.name.clone(),
                loaded: entry.result == LoadResult::Loaded,
                detail: format!("{:?}", entry.result),
            })
            .collect()
    }

    /// Every command that declares keywords, as `(title, keywords)`.
    pub fn command_keywords(&self, cx: &mut TestAppContext) -> Vec<(String, Vec<String>)> {
        cx.read(|cx| {
            cx.global::<crate::app::product::ApplicationProductCommands>()
                .0
                .read(cx)
                .definitions()
                .filter(|definition| !definition.keywords.is_empty())
                .map(|definition| (definition.title.clone(), definition.keywords.clone()))
                .collect()
        })
    }

    /// Every command a binding can name: the native ones and those the
    /// started packages registered.
    pub fn command_names(&self, cx: &mut TestAppContext) -> std::collections::HashSet<String> {
        cx.read(|cx| {
            let registered = cx
                .global::<crate::app::product::ApplicationProductCommands>()
                .0
                .read(cx)
                .definitions()
                .map(|definition| definition.name.to_string());
            registered
                .chain(
                    inventory::iter::<crate::app::commands::declarations::CommandDescriptor>
                        .into_iter()
                        .map(|descriptor| descriptor.name.to_string()),
                )
                .collect()
        })
    }

    /// Knot and every registered keymap preset, as the preset registry
    /// returns them.
    pub fn keymap_presets(
        &self,
        cx: &mut TestAppContext,
    ) -> Vec<crate::app::commands::keymaps::KeymapPreset> {
        cx.read(|cx| {
            let registry = &cx
                .global::<crate::app::commands::keymaps::ApplicationKeymapPresets>()
                .0;
            registry
                .list()
                .into_iter()
                .filter_map(|info| registry.get(&info.name))
                .collect()
        })
    }

    /// The command the effective keymap runs for `key` in `view`, or
    /// `"<unbound>"` where a binding unbinds it.
    pub fn key_command(
        &self,
        key: &str,
        view: Option<&str>,
        cx: &mut TestAppContext,
    ) -> Option<String> {
        use crate::app::commands::keymaps::BindingResolution;
        cx.read(|cx| {
            match cx
                .global::<crate::app::commands::keymaps::ApplicationKeymaps>()
                .0
                .resolve(
                    &crate::app::keys::Keystroke::parse(key).unwrap().unparse(),
                    view,
                ) {
                Some(BindingResolution::Command(command)) => Some(command.name.to_string()),
                Some(BindingResolution::Unbound) => Some("<unbound>".into()),
                None => None,
            }
        })
    }

    /// Every registered language.
    pub fn languages(&self, cx: &mut TestAppContext) -> Vec<Language> {
        cx.read(|cx| {
            crate::app::languages::list(cx)
                .into_iter()
                .map(|info| {
                    let id = info.id.to_string();
                    let editing = crate::app::languages::editing_configuration(&id, cx);
                    let editing = editing.as_ref();
                    let language = crate::app::languages::get(&id, cx);
                    let language = language.as_ref();
                    Language {
                        grammar: info.grammar.to_string(),
                        line_comments: editing
                            .is_some_and(|editing| !editing.line_comments.is_empty()),
                        block_comments: editing
                            .is_some_and(|editing| editing.block_comment.is_some()),
                        indents: language
                            .is_some_and(|language| !language.queries.indents.trim().is_empty()),
                        brackets: language.is_some_and(|language| {
                            language
                                .editing
                                .brackets
                                .as_ref()
                                .is_some_and(|brackets| !brackets.is_empty())
                        }),
                        folds: language.is_some_and(|language| !language.queries.folds.is_empty()),
                        symbols: language
                            .is_some_and(|language| !language.queries.symbols.is_empty()),
                        textobjects: language
                            .is_some_and(|language| !language.queries.textobjects.is_empty()),
                        id,
                    }
                })
                .collect()
        })
    }

    /// What Show Extension Memory reports.
    pub fn memory_report(&self, cx: &mut TestAppContext) -> String {
        cx.read(crate::app::extensions::host::memory_report)
    }

    /// The grammars compiled into the product, sorted.
    pub fn grammar_ids() -> Vec<&'static str> {
        crate::app::syntax::grammars::grammar_ids().collect()
    }

    /// Resolve the theme as startup does.
    pub fn apply_startup_theme(&self, cx: &mut TestAppContext) {
        cx.update(crate::app::themes::apply_at_startup);
    }

    /// Whether the current theme is dark.
    pub fn theme_is_dark(&self, cx: &mut TestAppContext) -> bool {
        cx.read(|cx| crate::app::theme::theme(cx).appearance == crate::app::theme::Appearance::Dark)
    }

    /// The current theme's value for the color key `key`.
    pub fn theme_color(&self, key: &str, cx: &mut TestAppContext) -> Hsla {
        cx.read(|cx| crate::app::theme::theme(cx).paint_color(key))
    }

    /// Set the application-wide value of the setting `key`, notifying the
    /// packages that observe it.
    pub fn set_setting(&self, key: &str, value: Value, cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.default_global::<ApplicationSettings>()
                .0
                .set(key, value, SettingsScope::default())
                .unwrap();
            if let Some(host) = crate::app::extensions::host::entity(cx) {
                host.update(cx, |host, _| host.setting_changed(key));
            }
            crate::app::application_observation::changed(cx);
            cx.refresh_windows();
        });
        settle(cx);
    }

    /// A color in theme notation, such as `#282c34`.
    pub fn parse_color(text: &str) -> Option<Hsla> {
        crate::app::style::Color::parse(text).map(crate::app::convert::color_to_gpui)
    }

    /// The highlights of `text` in the language detected for a file named
    /// `name`, as byte ranges and highlight names, or `None` when no
    /// language claims it.
    pub fn highlights(
        &self,
        name: &str,
        text: &str,
        cx: &mut TestAppContext,
    ) -> Option<Vec<(Range<usize>, String)>> {
        use crate::app::syntax::SyntaxState;
        use knot_core::buffer::TextBuffer;
        cx.read(|cx| {
            let registry = crate::app::languages::registry(cx);
            let first_line = text.lines().next().unwrap_or_default();
            let id = registry.detect(Some(name), first_line)?;
            let mut state = SyntaxState::new(registry.resolve(&id).unwrap(), registry.resolver());
            let buffer = TextBuffer::from_text(text);
            assert!(state.parse_in_foreground(&buffer.snapshot(), Duration::from_secs(60)));
            Some(
                state
                    .highlights(&buffer.snapshot(), 0..buffer.len())
                    .into_iter()
                    .map(|(range, highlight)| (range, highlight.name().to_owned()))
                    .collect(),
            )
        })
    }

    /// Hold every package's requests of the host operation `operation`,
    /// such as `writeClipboardText`, until [`Self::release_held_requests`].
    pub fn hold_requests(&self, operation: &'static str, cx: &mut TestAppContext) {
        cx.update(|cx| {
            let host = crate::app::extensions::host::entity(cx).unwrap();
            host.update(cx, |host, _| host.hold_requests(operation));
        });
    }

    /// Wait until `count` requests are held.
    pub fn wait_for_held_requests(&self, count: usize, cx: &mut TestAppContext) {
        crate::test_support::wait_until(cx, |cx| {
            cx.read(|cx| {
                crate::app::extensions::host::entity(cx)
                    .unwrap()
                    .read(cx)
                    .pending_view_request_count()
                    == count
            })
        });
    }

    /// Run the held requests and stop holding new ones.
    pub fn release_held_requests(&self, cx: &mut TestAppContext) {
        cx.update(|cx| {
            let host = crate::app::extensions::host::entity(cx).unwrap();
            host.update(cx, |host, cx| host.release_view_requests(cx));
        });
    }

    /// Restart the package `name`, and require that it loaded again.
    pub fn restart_package(&self, name: &str, cx: &mut TestAppContext) {
        let restarted = Arc::new(Mutex::new(None));
        let result = restarted.clone();
        cx.update(|cx| {
            let host = crate::app::extensions::host::entity(cx).unwrap();
            host.update(cx, |host, cx| {
                let task = host.restart_package(name.into(), None, cx);
                cx.spawn(async move |_, _| *result.lock().unwrap() = Some(task.await))
                    .detach();
            })
        });
        crate::test_support::wait_until(cx, |_| restarted.lock().unwrap().is_some());
        let entry = restarted.lock().unwrap().take().unwrap();
        assert_eq!(entry.result, LoadResult::Loaded, "{name}");
    }

    /// A window without a native window over `text` in `language`, or
    /// detected, with the selection from `anchor` to `caret`, settled.
    pub fn editor(
        &self,
        text: &str,
        language: Option<&str>,
        selection: (usize, usize),
        cx: &mut TestAppContext,
    ) -> TestEditor {
        TestEditor::open(text, language, selection, cx)
    }

    /// A window over `text` with the caret at its start, for pointer input,
    /// typed input, prompts, and the work a key costs a window.
    pub fn windowed_editor(&self, text: &str, cx: &mut TestAppContext) -> TestEditor {
        TestEditor::windowed(text, cx)
    }

    /// Serve `files`, as names (with folders) and texts, from the memory directory
    /// `directory` under `mem://product/`, such as `mem://product/dir`, to
    /// every file-system user.
    pub fn serve_files(
        &self,
        directory: &str,
        files: &[(&str, &str)],
        cx: &mut TestAppContext,
    ) -> ServedFiles {
        let root = ResourceUri::parse("mem://product/").unwrap();
        let provider = Arc::new(MemoryFileSystemProvider::new(root).unwrap());
        let mut filesystems = FileSystemProviderRegistry::default();
        filesystems.register("mem", provider.clone()).unwrap();
        provider
            .seed_directory(ResourceUri::parse(directory).unwrap())
            .unwrap();
        for (name, text) in files {
            if let Some((parent, _)) = name.rsplit_once('/') {
                let parent = ResourceUri::parse(&format!("{directory}/{parent}")).unwrap();
                provider.seed_directory(parent).unwrap();
            }
            let uri = ResourceUri::parse(&format!("{directory}/{name}")).unwrap();
            provider.seed_file(uri, text.as_bytes()).unwrap();
        }
        cx.set_global(ApplicationFileSystems(Arc::new(filesystems)));
        ServedFiles(provider)
    }

    /// A window without a native window over the served file at `uri`, caret
    /// at its start.
    pub fn open_file(&self, files: &ServedFiles, uri: &str, cx: &mut TestAppContext) -> TestEditor {
        let uri = ResourceUri::parse(uri).unwrap();
        let opened = pollster::block_on(files.0.read(uri.clone())).unwrap();
        let name = uri.to_string().rsplit('/').next().unwrap().to_owned();
        let model = cx.new(|_| {
            Buffer::new(BufferModel::from_text(
                String::from_utf8(opened.bytes).unwrap(),
            ))
        });
        let documents = cx.read(|cx| cx.global::<ApplicationDocuments>().0.clone());
        let document = documents.update(cx, |documents, cx| {
            documents.create_persisted(name.as_str(), model.clone(), uri, 0, opened.version, cx)
        });
        TestEditor::over(document, model, (0, 0), cx)
    }

    /// The messages of the notices in the history, oldest first, without the
    /// configuration warnings the test platform's missing fonts raise.
    pub fn notice_messages(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.read(|cx| {
            cx.try_global::<crate::app::notifications::ApplicationNotifications>()
                .map(|global| {
                    global
                        .0
                        .notices()
                        .iter()
                        .filter(|notice| notice.title.as_deref() != Some("Configuration warning"))
                        .map(|notice| notice.message.clone())
                        .collect()
                })
                .unwrap_or_default()
        })
    }

    /// The severity of the last notice, and the command of each of its actions.
    pub fn last_notice(&self, cx: &mut TestAppContext) -> Option<(String, Vec<String>)> {
        cx.read(|cx| {
            let notifications = &cx
                .try_global::<crate::app::notifications::ApplicationNotifications>()?
                .0;
            let notice = notifications.notices().last()?;
            let actions = notice.actions.iter();
            Some((
                format!("{:?}", notice.severity).to_lowercase(),
                actions.map(|action| action.command.name.clone()).collect(),
            ))
        })
    }

    /// Raise a notice for every window, with one action running `action`
    /// when given as a title and a command name, and return its ID.
    pub fn raise_notice(
        &self,
        message: &str,
        severity: &str,
        action: Option<(&str, &str)>,
        cx: &mut TestAppContext,
    ) -> u64 {
        use crate::app::notifications::{NoticeAction, NoticeSpec, Severity};
        let spec = NoticeSpec {
            message: message.into(),
            severity: match severity {
                "info" => Severity::Info,
                "warning" => Severity::Warning,
                "error" => Severity::Error,
                other => panic!("no severity {other}"),
            },
            source: "Knot".into(),
            actions: action
                .map(|(title, command)| NoticeAction {
                    title: title.into(),
                    command: crate::app::status_bar::StatusCommand {
                        name: command.into(),
                        arguments: knot_protocol::CommandArgumentValue::Null,
                    },
                })
                .into_iter()
                .collect(),
            ..NoticeSpec::default()
        };
        cx.update(|cx| crate::app::notifications::raise(spec, cx))
    }

    /// The history as each notice's message and whether it is read, oldest
    /// first.
    pub fn notice_states(&self, cx: &mut TestAppContext) -> Vec<(String, bool)> {
        cx.read(|cx| {
            cx.try_global::<crate::app::notifications::ApplicationNotifications>()
                .map(|global| {
                    global
                        .0
                        .notices()
                        .iter()
                        .map(|notice| (notice.message.clone(), notice.read))
                        .collect()
                })
                .unwrap_or_default()
        })
    }

    /// Empty the notice history.
    pub fn clear_notices(&self, cx: &mut TestAppContext) {
        cx.update(|cx| crate::app::notifications::update(cx, |store| store.clear()));
    }

    /// The value of the setting `key` for a view of kind `view`, such as
    /// `editor`, in no particular document or language.
    pub fn setting(&self, key: &str, view: Option<&str>, cx: &mut TestAppContext) -> Option<Value> {
        let scope = SettingsScope {
            view: view.map(str::to_owned),
            ..Default::default()
        };
        cx.read(|cx| {
            cx.global::<ApplicationSettings>()
                .0
                .get(key, &scope)
                .cloned()
        })
    }
}
