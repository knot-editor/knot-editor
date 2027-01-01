//! Native Restart Extension: terminating a stuck package and loading it again.

use super::operations::empty_product_window;
use super::*;
use crate::app::extensions::load::LoadResult;

const LOOP_V1: &str = r#"
import { commands, workbench } from "knot";
await commands.register("loop.spin", async () => { while (true) {} });
await commands.register("loop.ping", async () => { await workbench.writeClipboardText("v1"); });
await workbench.registerView({ id: "@example/loop.view", title: "Loop", content: { kind: "layout" } });
"#;

const LOOP_V2: &str = r#"
import { commands, workbench } from "knot";
await commands.register("loop.ping", async () => { await workbench.writeClipboardText("v2"); });
await commands.register("loop.added", async () => {});
await workbench.registerView({ id: "@example/loop.view", title: "Loop", content: { kind: "layout" } });
"#;

const DEPENDENT: &str = r#"
import { commands, workbench } from "knot";
await commands.register("dependent.ping", async () => { await workbench.writeClipboardText("dependent"); });
"#;

const SWITCHER: &str = r#"
import { commands, documents, recovery, windows, workbench } from "knot";
async function source() {
  const [window] = await windows.list();
  const [document] = await documents.list();
  return { window, document, capture: await recovery.retain(document.id) };
}
await commands.register("switch.hang", async () => {
  await source();
  while (true) {}
});
await commands.register("switch.go", async () => {
  const { window, document, capture } = await source();
  await workbench.replaceWindows({
    suspend: [{ document: document.id, capture: capture.id }],
    windows: [{ roots: [], entries: [] }],
    release: [window.target],
  });
});
"#;

pub(super) struct Fixture {
    pub(super) host: Entity<crate::app::extensions::host::ProductExtensionHost>,
    documents: Entity<DocumentCollection>,
    window: Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    extensions: tempfile::TempDir,
    _storage: tempfile::TempDir,
}

fn start(packages: &[(&str, &[&str], &str)], cx: &mut TestAppContext) -> Fixture {
    let fixture = start_allowing_failures(packages, cx);
    let report = cx.read(|cx| crate::app::extensions::host::startup_report(cx).unwrap());
    assert!(
        report
            .report
            .entries
            .iter()
            .all(|entry| entry.result == LoadResult::Loaded)
    );
    fixture
}

/// Installs and starts `packages` (name, requirements, `main.js`) beside an
/// empty product window, whatever their load results.
pub(super) fn start_allowing_failures(
    packages: &[(&str, &[&str], &str)],
    cx: &mut TestAppContext,
) -> Fixture {
    let fixture = start_loading(packages, cx);
    wait_for_extension_report(&fixture.host, cx);
    fixture
}

/// Installs `packages` and starts loading them without waiting for startup
/// to complete.
pub(super) fn start_loading(
    packages: &[(&str, &[&str], &str)],
    cx: &mut TestAppContext,
) -> Fixture {
    let extensions = tempfile::tempdir().unwrap();
    for (name, requires, source) in packages {
        install_extension(extensions.path(), name, requires, &[("main.js", source)]);
    }
    start_installed(extensions, cx)
}

/// Installs and starts `packages` (name, requirements, `main.js`, and the
/// `contract.js` that makes it publish a contract), whatever their load
/// results.
pub(super) fn start_with_contracts(
    packages: &[(&str, &[&str], &str, Option<&str>)],
    cx: &mut TestAppContext,
) -> Fixture {
    let extensions = tempfile::tempdir().unwrap();
    for (name, requires, main, contract) in packages {
        match contract {
            Some(contract) => install_package(
                extensions.path(),
                name,
                requires,
                Some("contract.js"),
                &[("main.js", main), ("contract.js", contract)],
            ),
            None => install_extension(extensions.path(), name, requires, &[("main.js", main)]),
        }
    }
    let fixture = start_installed(extensions, cx);
    wait_for_extension_report(&fixture.host, cx);
    fixture
}

/// Like `start_with_contracts`, with each `(name, optional)` pair adding the
/// `optional` dependencies to the installed package `name`.
pub(super) fn start_with_optional(
    packages: &[(&str, &[&str], &str, Option<&str>)],
    optional: &[(&str, &[&str])],
    cx: &mut TestAppContext,
) -> Fixture {
    let extensions = tempfile::tempdir().unwrap();
    for (name, requires, main, contract) in packages {
        match contract {
            Some(contract) => install_package(
                extensions.path(),
                name,
                requires,
                Some("contract.js"),
                &[("main.js", main), ("contract.js", contract)],
            ),
            None => install_extension(extensions.path(), name, requires, &[("main.js", main)]),
        }
    }
    for (name, optional) in optional {
        let path = extensions.path().join(name).join("knot.jsonc");
        let mut manifest: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        manifest["optional"] = serde_json::json!(optional);
        std::fs::write(&path, manifest.to_string()).unwrap();
    }
    let fixture = start_installed(extensions, cx);
    wait_for_extension_report(&fixture.host, cx);
    fixture
}

fn start_installed(extensions: tempfile::TempDir, cx: &mut TestAppContext) -> Fixture {
    let documents = install_globals(cx);
    let host = cx.update(crate::app::extensions::host::install);
    let storage = tempfile::tempdir().unwrap();
    host.update(cx, |host, cx| {
        host.set_test_storage_root(storage.path().to_owned(), cx)
    });
    let (window, native_window) = empty_product_window(&documents, cx);
    host.update(cx, |host, cx| {
        host.start_installed_extensions(extensions.path().to_owned(), cx)
    });
    Fixture {
        host,
        documents,
        native_window,
        window,
        extensions,
        _storage: storage,
    }
}

impl Fixture {
    pub(super) fn rewrite(&self, name: &str, source: &str) {
        self.rewrite_file(name, "main.js", source);
    }

    pub(super) fn rewrite_file(&self, name: &str, path: &str, source: &str) {
        std::fs::write(self.extensions.path().join(name).join(path), source).unwrap();
    }

    pub(super) fn command(
        &self,
        name: &'static str,
        cx: &mut TestAppContext,
    ) -> crate::app::CommandExecution {
        dispatch_product_command(&self.window, self.native_window, name, cx)
    }

    pub(super) fn window(&self) -> &Entity<KnotWindow> {
        &self.window
    }

    pub(super) fn clipboard_after(&self, name: &'static str, cx: &mut TestAppContext) -> String {
        let execution = self.command(name, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
        cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap())
    }

    /// The model editor of the window's focused editor view.
    pub(super) fn native_window(&self) -> gpui::AnyWindowHandle {
        self.native_window
    }

    pub(super) fn editor(&self, cx: &TestAppContext) -> Entity<crate::app::editor::Editor> {
        cx.read(|cx| {
            let workbench = self.window.read(cx).workbench.read(cx);
            workbench
                .focused_editor()
                .unwrap()
                .read(cx)
                .editor()
                .clone()
        })
    }

    /// Restart one package through the native picker and return the notice's
    /// title, or its message when it has none, and the message.
    pub(super) fn restart(&self, name: &str, cx: &mut TestAppContext) -> (String, String) {
        let execution = self.command(super::super::commands::RESTART_EXTENSION_COMMAND, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
        wait_for_api_condition(cx, |cx| self.window.read(cx).transient.is_some());
        cx.simulate_input(self.native_window, name);
        let before = notices(cx).len();
        cx.simulate_keystrokes(self.native_window, "enter");
        crate::test_support::wait_until(cx, |cx| notices(cx).len() > before);
        let notice = latest_notice(cx).unwrap();
        assert_eq!(
            notice.target,
            Some(super::super::test_window_id(self.native_window))
        );
        let expected = if notice.title.is_some() {
            crate::app::notifications::Severity::Error
        } else {
            crate::app::notifications::Severity::Info
        };
        assert_eq!(notice.severity, expected);
        (
            notice.title.unwrap_or(notice.message.clone()),
            notice.message,
        )
    }

    pub(super) fn report_entry(&self, name: &str, cx: &TestAppContext) -> LoadResult {
        cx.read(|cx| {
            crate::app::extensions::host::startup_report(cx)
                .unwrap()
                .report
                .entries
                .into_iter()
                .find(|entry| entry.name.as_deref() == Some(name))
                .unwrap()
                .result
        })
    }

    fn texts(&self, cx: &TestAppContext) -> Vec<String> {
        cx.read(|cx| {
            let documents = self.documents.read(cx);
            self.window
                .read(cx)
                .workbench
                .read(cx)
                .tab_snapshots()
                .into_iter()
                .filter_map(|tab| match tab.surface {
                    TabSurfaceId::Document(document) => documents
                        .get(document)
                        .map(|document| document.model().read(cx).text()),
                    _ => None,
                })
                .collect()
        })
    }
}

pub(super) fn resolves(name: &str, cx: &TestAppContext) -> bool {
    cx.read(|cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve(name)
            .is_ok()
    })
}

#[gpui::test]
fn restart_terminates_a_stuck_turn_and_rereads_the_installed_package(cx: &mut TestAppContext) {
    let fixture = start(
        &[
            ("@example/loop", &[], LOOP_V1),
            ("@example/dependent", &["@example/loop"], DEPENDENT),
        ],
        cx,
    );
    let spin = fixture.command("loop.spin", cx);
    crate::test_support::park(cx);
    // The stuck root holds the package's queue.
    let mut queued = fixture.command("loop.ping", cx);
    crate::test_support::park(cx);
    assert!(queued.completion.try_recv().is_err());
    let lifecycles = fixture.host.read_with(cx, |host, _| host.lifecycle_count());

    fixture.rewrite("@example/loop", LOOP_V2);
    let (title, _) = fixture.restart("@example/loop", cx);
    assert_eq!(title, "Restarted @example/loop");
    assert_eq!(wait_for_command(spin, cx), CommandOutcome::Cancelled);
    assert_eq!(wait_for_command(queued, cx), CommandOutcome::Cancelled);
    assert_eq!(
        fixture.host.read_with(cx, |host, _| host.lifecycle_count()),
        lifecycles
    );

    // The fresh lifecycle runs the re-read source with its registrations.
    assert_eq!(fixture.clipboard_after("loop.ping", cx), "v2");
    assert!(resolves("loop.added", cx));
    assert!(!resolves("loop.spin", cx));
    assert!(cx.read(|cx| {
        crate::app::extensions::host::view_definitions(cx)
            .iter()
            .any(|definition| definition.id == "@example/loop.view")
    }));
    assert_eq!(
        fixture.report_entry("@example/loop", cx),
        LoadResult::Loaded
    );
    // Dependents were never stopped.
    assert_eq!(fixture.clipboard_after("dependent.ping", cx), "dependent");
}

#[gpui::test]
fn show_extension_memory_lists_each_live_package(cx: &mut TestAppContext) {
    let fixture = start(
        &[
            ("@example/loop", &[], LOOP_V1),
            ("@example/dependent", &["@example/loop"], DEPENDENT),
        ],
        cx,
    );
    // Startup turns finish first, so only the spinning package reports a turn.
    crate::app::product::driver::settle_window(&fixture.window, cx);
    let spin = fixture.command("loop.spin", cx);
    // The spin turn starts on a worker thread; wait until it is running.
    wait_for_api_condition(cx, |cx| {
        crate::app::extensions::host::memory_report(cx).contains("@example/loop: running a turn")
    });

    let execution = fixture.command(super::super::commands::SHOW_EXTENSION_MEMORY_COMMAND, cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    assert!(!cx.has_pending_prompt());
    assert!(!cx.has_pending_prompt());
    let (reports, focused) = report_tab(
        &fixture.window,
        crate::app::product::reports::Report::Memory,
        cx,
    );
    assert!(focused);
    let detail = reports[0].clone();
    assert!(
        detail.ends_with('\n') && !detail.ends_with("\n\n"),
        "{detail:?}"
    );
    let lines = detail.lines().collect::<Vec<_>>();
    assert_eq!(lines[0], "# Extension memory", "{detail}");
    assert!(lines[2].starts_with("Process resident size: "), "{detail}");
    let dependent = lines
        .iter()
        .find(|line| line.starts_with("- @example/dependent: "))
        .unwrap_or_else(|| panic!("{detail}"));
    assert!(dependent.contains(" MiB used of "), "{detail}");
    // A package inside a turn is reported without waiting for it.
    assert!(
        lines.contains(&"- @example/loop: running a turn"),
        "{detail}"
    );

    fixture.restart("@example/loop", cx);
    assert_eq!(wait_for_command(spin, cx), CommandOutcome::Cancelled);
}

#[gpui::test]
fn a_failed_restart_is_reported_while_dependents_keep_running(cx: &mut TestAppContext) {
    let fixture = start(
        &[
            ("@example/loop", &[], LOOP_V1),
            ("@example/dependent", &["@example/loop"], DEPENDENT),
        ],
        cx,
    );
    fixture.rewrite("@example/loop", "throw new Error('broken on purpose');");
    let (title, message) = fixture.restart("@example/loop", cx);
    assert_eq!(title, "@example/loop failed to restart");
    assert!(message.contains("broken on purpose"), "{message}");
    assert!(matches!(
        fixture.report_entry("@example/loop", cx),
        LoadResult::Failed(_)
    ));
    assert!(!resolves("loop.ping", cx));
    assert_eq!(fixture.clipboard_after("dependent.ping", cx), "dependent");

    // Restarting the dependent now reports its missing requirement.
    let (title, message) = fixture.restart("@example/dependent", cx);
    assert_eq!(title, "@example/dependent failed to restart");
    assert!(message.contains("missing required extension @example/loop"));

    // Fixing the package and restarting it again loads it.
    fixture.rewrite("@example/loop", LOOP_V2);
    assert_eq!(
        fixture.restart("@example/loop", cx).0,
        "Restarted @example/loop"
    );
    assert_eq!(fixture.clipboard_after("loop.ping", cx), "v2");
}

#[gpui::test]
fn a_switch_hung_before_its_commit_leaves_the_source_and_recovers_after_restart(
    cx: &mut TestAppContext,
) {
    let fixture = start(&[("@example/switcher", &[], SWITCHER)], cx);
    let model = cx.read(|cx| {
        let documents = fixture.documents.read(cx);
        documents.documents().next().unwrap().model().clone()
    });
    model.update(cx, |model, cx| {
        model.replace(0..0, "unsaved").unwrap();
        cx.notify();
    });
    let hung = fixture.command("switch.hang", cx);
    crate::test_support::park(cx);
    assert_eq!(fixture.texts(cx), ["unsaved"]);

    let (title, _) = fixture.restart("@example/switcher", cx);
    assert_eq!(title, "Restarted @example/switcher");
    assert_eq!(wait_for_command(hung, cx), CommandOutcome::Cancelled);
    assert_eq!(fixture.texts(cx), ["unsaved"]);
    assert!(!cx.read(KnotWindow::protected_closure_is_active));

    // The restarted package can complete a replacement.
    let go = fixture.command("switch.go", cx);
    assert!(matches!(
        wait_for_command(go, cx),
        CommandOutcome::Completed | CommandOutcome::InvalidTarget
    ));
    assert!(!fixture.texts(cx).contains(&"unsaved".to_owned()));
}

#[gpui::test]
fn the_memory_report_has_one_tab_that_refresh_updates_and_closing_never_asks(
    cx: &mut TestAppContext,
) {
    use crate::app::product::reports::Report;
    let fixture = start(&[("@example/loop", &[], LOOP_V1)], cx);
    crate::app::product::driver::settle_window(&fixture.window, cx);
    for _ in 0..2 {
        let show = fixture.command(super::super::commands::SHOW_EXTENSION_MEMORY_COMMAND, cx);
        assert_eq!(wait_for_command(show, cx), CommandOutcome::Completed);
    }
    let composites = |cx: &TestAppContext| {
        cx.read(|cx| {
            let workbench = fixture.window.read(cx).workbench.read(cx);
            workbench
                .tabs()
                .filter(|tab| matches!(tab.surface_id(), TabSurfaceId::Composite(_)))
                .count()
        })
    };
    assert_eq!(composites(cx), 1);

    // Refresh replaces the text with the current heap statistics.
    let buffer = cx.read(|cx| {
        fixture.window.read(cx).reports[&Report::Memory]
            .buffer
            .clone()
    });
    cx.update(|cx| {
        buffer.update(cx, |buffer, _| {
            buffer.replace_with_text("stale\n");
        })
    });
    let refresh = fixture.command(super::super::commands::REFRESH_EXTENSION_MEMORY_COMMAND, cx);
    assert_eq!(wait_for_command(refresh, cx), CommandOutcome::Completed);
    let text = cx.read(|cx| buffer.read(cx).text());
    assert!(text.starts_with("# Extension memory"), "{text}");

    // Closing the tab never prompts and the next Show opens a new one.
    let close = fixture.command(CLOSE_TAB_COMMAND, cx);
    assert_eq!(wait_for_command(close, cx), CommandOutcome::Completed);
    assert!(!cx.has_pending_prompt());
    assert_eq!(composites(cx), 0);
    let show = fixture.command(super::super::commands::SHOW_EXTENSION_MEMORY_COMMAND, cx);
    assert_eq!(wait_for_command(show, cx), CommandOutcome::Completed);
    assert_eq!(composites(cx), 1);
}

#[gpui::test]
fn an_open_startup_report_follows_a_package_restart(cx: &mut TestAppContext) {
    use crate::app::product::reports::Report;
    let fixture = start(&[("@example/loop", &[], LOOP_V1)], cx);
    crate::app::product::driver::settle_window(&fixture.window, cx);
    let show = fixture.command(SHOW_EXTENSION_REPORT_COMMAND, cx);
    assert_eq!(wait_for_command(show, cx), CommandOutcome::Completed);
    let buffer = cx.read(|cx| {
        fixture.window.read(cx).reports[&Report::Startup]
            .buffer
            .clone()
    });
    cx.update(|cx| {
        buffer.update(cx, |buffer, _| {
            buffer.replace_with_text("stale\n");
        })
    });
    fixture.restart("@example/loop", cx);
    let text = cx.read(|cx| buffer.read(cx).text());
    assert!(text.contains("- `@example/loop`"), "{text}");
}

#[gpui::test]
fn a_package_that_runs_out_of_memory_is_logged_and_reported(cx: &mut TestAppContext) {
    #[derive(Clone, Default)]
    struct Captured(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Captured {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    crate::app::logging::keep_callsites_visible_to_scoped_subscribers();
    let fixture = start(&[("@example/loop", &[], LOOP_V1)], cx);
    let captured = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer({
            let captured = captured.clone();
            move || captured.clone()
        })
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        fixture.host.update(cx, |host, cx| {
            host.fail_package_for_test(
                "@example/loop",
                knot_host::lifecycle::Failure::with_cause(
                    knot_host::lifecycle::FailureCause::OutOfMemory,
                    "extension exceeded its JavaScript heap limit of 128 MiB",
                )
                .with_task(Some("command example.loop".into())),
                cx,
            )
        });
    });
    let log = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(
        log.contains(
            "extension stopped: @example/loop (@example/loop) while running command example.loop: extension exceeded its JavaScript heap limit of 128 MiB"
        ),
        "{log}"
    );
    let notices = notices(cx);
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(
        notices[0].message,
        "@example/loop stopped: it ran out of memory"
    );
    assert_eq!(
        notices[0].severity,
        crate::app::notifications::Severity::Error
    );
    assert_eq!(notices[0].actions[0].command.name, "app.open-log");
}

#[gpui::test]
fn unloading_a_package_raises_no_notice(cx: &mut TestAppContext) {
    let fixture = start(&[("@example/loop", &[], LOOP_V1)], cx);
    fixture.host.update(cx, |host, cx| {
        host.unload_package_for_test("@example/loop", cx)
    });
    settle(cx);
    assert!(notices(cx).is_empty());
}

const CONFIG_V1: &str = r#"
import { commands, workbench } from "knot";
await commands.register("config.ping", async () => { await workbench.writeClipboardText("v1"); });
await commands.register("config.old", async () => {});
"#;

const CONFIG_V2: &str = r#"
import { commands, workbench } from "knot";
await commands.register("config.ping", async () => { await workbench.writeClipboardText("v2"); });
"#;

#[gpui::test]
fn reload_personal_config_reruns_the_edited_file(cx: &mut TestAppContext) {
    let fixture = start(&[], cx);
    let config = tempfile::tempdir().unwrap();
    let post_init = config.path().join("post-init.js");
    *crate::app::personal_config::TEST_ROOT.lock().unwrap() = Some(config.path().to_path_buf());
    let reload = |cx: &mut TestAppContext| {
        let before = notices(cx).len();
        let execution = fixture.command(super::super::commands::RELOAD_PERSONAL_CONFIG_COMMAND, cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
        crate::test_support::wait_until(cx, |cx| notices(cx).len() > before);
        latest_notice(cx).unwrap()
    };

    std::fs::write(&post_init, CONFIG_V1).unwrap();
    assert_eq!(reload(cx).message, "Reloaded personal config");
    assert_eq!(fixture.clipboard_after("config.ping", cx), "v1");
    assert!(resolves("config.old", cx));

    std::fs::write(&post_init, CONFIG_V2).unwrap();
    assert_eq!(reload(cx).message, "Reloaded personal config");
    assert_eq!(fixture.clipboard_after("config.ping", cx), "v2");
    assert!(!resolves("config.old", cx));

    // A broken file is reported and leaves the config unloaded.
    std::fs::write(&post_init, "throw new Error('boom');").unwrap();
    let notice = reload(cx);
    assert_eq!(
        notice.title.as_deref(),
        Some("Personal config failed to reload")
    );
    assert!(notice.message.contains("boom"), "{}", notice.message);
    assert!(!resolves("config.ping", cx));
    *crate::app::personal_config::TEST_ROOT.lock().unwrap() = None;
}

#[gpui::test]
fn restart_reloads_the_edited_files_of_a_code_free_package(cx: &mut TestAppContext) {
    use crate::app::convert::ThemePaint as _;
    use crate::app::settings::{ApplicationSettings, KEYMAP_PRESET, SettingsScope, THEME_DARK};
    use crate::app::theme::{color, theme};

    const NAME: &str = "@example/declarative";
    const HIGHLIGHTS: &str = "queries/highlights.scm";
    let theme_file = |background: &str| {
        serde_json::json!({
            "name": "Ocean",
            "appearance": "dark",
            "colors": { "background": background },
        })
        .to_string()
    };
    let preset_file = |command: &str| {
        serde_json::json!({
            "name": "derived",
            "title": "Derived",
            "base": "knot",
            "bindings": [{ "key": "ctrl-alt-k", "command": command }],
        })
        .to_string()
    };

    let extensions = tempfile::tempdir().unwrap();
    install_declarative_package(
        extensions.path(),
        serde_json::json!({
            "name": NAME,
            "apiVersion": 1,
            "version": "1.0.0",
            "contributes": {
                "languages": [{
                    "id": "rust",
                    "name": "Rust",
                    "grammar": "rust",
                    "queries": { "highlights": HIGHLIGHTS },
                }],
                "themes": ["themes/ocean.jsonc"],
                "keymapPresets": ["presets/derived.jsonc"],
            },
        }),
        &[
            (HIGHLIGHTS, "(identifier) @variable"),
            ("themes/ocean.jsonc", &theme_file("#111111")),
            ("presets/derived.jsonc", &preset_file("file.open")),
        ],
    );
    let fixture = start_installed(extensions, cx);
    cx.update(super::super::bind_product_keys);
    wait_for_extension_report(&fixture.host, cx);
    assert_eq!(fixture.report_entry(NAME, cx), LoadResult::Loaded);
    cx.update(|cx| {
        let settings = &mut cx.global_mut::<ApplicationSettings>().0;
        settings
            .set(THEME_DARK.key(), "Ocean".into(), SettingsScope::default())
            .unwrap();
        settings
            .set(
                KEYMAP_PRESET.key(),
                "derived".into(),
                SettingsScope::default(),
            )
            .unwrap();
    });

    let highlights = |cx: &TestAppContext| {
        cx.read(|cx| {
            crate::app::languages::get("rust", cx).map(|language| language.queries.highlights)
        })
    };

    fixture.rewrite_file(NAME, HIGHLIGHTS, "(type_identifier) @type");
    fixture.rewrite_file(NAME, "themes/ocean.jsonc", &theme_file("#654321"));
    fixture.rewrite_file(NAME, "presets/derived.jsonc", &preset_file("file.new"));
    let (title, _) = fixture.restart(NAME, cx);
    assert_eq!(title, format!("Restarted {NAME}"));
    assert_eq!(highlights(cx).as_deref(), Some("(type_identifier) @type"));
    cx.read(|cx| {
        assert_eq!(
            theme(cx).paint_color(color::BACKGROUND),
            gpui::rgb(0x654321).into()
        );
        assert_eq!(
            keymap_command(cx, "ctrl-alt-k", None).as_deref(),
            Some("file.new")
        );
        assert_eq!(fixture.host.read(cx).lifecycle_count(), 0);
    });

    // A query that no longer compiles leaves nothing registered, and fixing
    // it makes the next restart succeed.
    fixture.rewrite_file(NAME, HIGHLIGHTS, "(not_a_rust_node) @type");
    let (_, message) = fixture.restart(NAME, cx);
    assert!(message.contains("invalid highlights query"), "{message}");
    assert!(matches!(
        fixture.report_entry(NAME, cx),
        LoadResult::Failed(_)
    ));
    assert_eq!(highlights(cx), None);

    fixture.rewrite_file(NAME, HIGHLIGHTS, "(identifier) @variable");
    let (title, _) = fixture.restart(NAME, cx);
    assert_eq!(title, format!("Restarted {NAME}"));
    assert_eq!(highlights(cx).as_deref(), Some("(identifier) @variable"));
}
