//! Launch gating, personal config phases, and installed-extension startup.
use super::*;
use crate::test_support::settle;
use knot_protocol::ExtensionKey;

#[test]
fn launch_gate_keeps_requests_ordered_and_discards_them_on_failure() {
    let first =
        OpenRequest::from_uri_for_product(ResourceUri::parse("file:///queued-first.txt").unwrap());
    let second =
        OpenRequest::from_uri_for_product(ResourceUri::parse("file:///queued-second.txt").unwrap());
    let mut gate = LaunchGate::Pending(Vec::new());
    let first = LaunchBatch::from(first);
    let second = LaunchBatch::new(vec![second.clone(), second]);
    assert!(gate.request(Some(first.clone())).is_none());
    assert!(gate.request(Some(second.clone())).is_none());
    assert_eq!(gate.complete(), vec![Some(first), Some(second.clone())]);
    assert_eq!(gate.request(None), Some(None));

    let mut failed = LaunchGate::Pending(Vec::new());
    failed.request(None);
    failed.fail();
    assert!(failed.complete().is_empty());
    assert!(failed.request(Some(second)).is_none());

    let mut empty = LaunchGate::Pending(Vec::new());
    assert!(empty.complete().is_empty());
}

#[gpui::test]
fn personal_config_gates_product_windows_and_keeps_extension_failures_independent(
    cx: &mut TestAppContext,
) {
    let config = tempfile::tempdir().unwrap();
    let extensions = tempfile::tempdir().unwrap();
    std::fs::write(
        config.path().join("pre-init.js"),
        "import * as knot from 'knot'; const { commands } = knot; await commands.register('config.pre', () => {});",
    )
    .unwrap();
    std::fs::write(
        config.path().join("post-init.js"),
        "import * as knot from 'knot'; const { commands } = knot; await commands.register('config.post', () => {});",
    )
    .unwrap();
    install_extension(
        extensions.path(),
        "@example/good",
        &[],
        &[(
            "main.js",
            "import * as knot from 'knot'; const { commands } = knot; await commands.register('extension.good', () => {});",
        )],
    );
    install_extension(
        extensions.path(),
        "@example/bad",
        &[],
        &[("main.js", "throw new Error('package failed');")],
    );
    install_globals(cx);
    install_launch_gate(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    cx.update(|cx| super::super::dispatch_launch_request(None, cx));
    assert!(cx.windows().is_empty());
    host.update(cx, |host, cx| {
        host.start_product_startup(
            Ok(config.path().to_path_buf()),
            Ok(extensions.path().to_path_buf()),
            cx,
        )
    });
    assert!(wait_for_product_startup(cx));
    assert_eq!(cx.windows().len(), 1);
    let report = cx
        .read(super::super::super::extensions::host::startup_report)
        .unwrap();
    assert!(
        report
            .report
            .entries
            .iter()
            .any(|entry| entry.name.as_deref() == Some("@example/good")
                && entry.result == super::super::super::extensions::load::LoadResult::Loaded)
    );
    assert!(report.report.entries.iter().any(|entry| entry.name.as_deref() == Some("@example/bad") && matches!(&entry.result, super::super::super::extensions::load::LoadResult::Failed(cause) if cause.contains("package failed"))));
    let names = cx.read(|cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .definitions()
            .map(|definition| definition.name.to_string())
            .collect::<Vec<_>>()
    });
    for name in ["config.pre", "extension.good", "config.post"] {
        assert!(names.contains(&name.to_owned()), "missing {name}");
    }
    let reports = |native_window: gpui::AnyWindowHandle, cx: &TestAppContext| {
        let window = cx.read(|cx| {
            native_window
                .downcast::<KnotWindow>()
                .unwrap()
                .entity(cx)
                .unwrap()
        });
        startup_reports(&window, cx)
    };
    // The failed package opens one focused report in the launch window only.
    let launch_window = cx.windows()[0];
    let (launch_reports, focused) = reports(launch_window, cx);
    assert_eq!(launch_reports.len(), 1);
    assert!(focused);
    let text = &launch_reports[0];
    assert!(text.contains("- `@example/bad`"), "{text}");
    assert!(text.contains("- `@example/good`"), "{text}");
    cx.update(|cx| super::super::dispatch_launch_request(None, cx));
    settle(cx);
    assert_eq!(cx.windows().len(), 2);
    let later = *cx
        .windows()
        .iter()
        .find(|window| **window != launch_window)
        .unwrap();
    assert!(reports(later, cx).0.is_empty());
}

#[gpui::test]
fn queued_file_open_runs_only_after_configured_startup(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    let extensions = tempfile::tempdir().unwrap();
    let file = config.path().join("queued.txt");
    std::fs::write(&file, "queued contents").unwrap();
    let request = OpenRequest::from_path(&file, config.path()).unwrap();
    let uri = request.uri().clone();
    let documents = install_globals(cx);
    // Product startup binds keys before packages start, so they can bind theirs.
    cx.update(super::super::launch::bind_product_keys);
    install_launch_gate(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    cx.update(|cx| super::super::dispatch_launch_request(Some(request.into()), cx));
    assert!(cx.windows().is_empty());
    host.update(cx, |host, cx| {
        host.start_product_startup(
            Ok(config.path().to_path_buf()),
            Ok(extensions.path().to_path_buf()),
            cx,
        )
    });
    assert!(wait_for_product_startup(cx));
    let mut text = None;
    crate::test_support::wait_until(cx, |cx| {
        text = cx.read(|cx| {
            let documents = documents.read(cx);
            documents
                .document_for_resource(&uri)
                .and_then(|id| documents.get(id))
                .map(|document| document.model().read(cx).text().to_owned())
        });
        text.is_some()
    });
    assert_eq!(text.unwrap(), "queued contents");
    // A clean startup opens no report.
    let window = cx.read(|cx| {
        cx.windows()[0]
            .downcast::<KnotWindow>()
            .unwrap()
            .entity(cx)
            .unwrap()
    });
    assert!(startup_reports(&window, cx).0.is_empty());
}

#[gpui::test]
fn pre_init_failure_skips_extensions_and_opens_only_the_error_window(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    let extensions = tempfile::tempdir().unwrap();
    std::fs::write(config.path().join("pre-init.js"), "import * as knot from 'knot'; const { commands } = knot; await commands.register('config.before-failure', () => {}); throw new Error('pre failed');").unwrap();
    install_extension(
        extensions.path(),
        "@example/skipped",
        &[],
        &[("main.js", "throw new Error('extension ran');")],
    );
    install_globals(cx);
    install_launch_gate(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    let queued = OpenRequest::from_uri_for_product(
        ResourceUri::parse("file:///never-open-on-failure.txt").unwrap(),
    );
    cx.update(|cx| super::super::dispatch_launch_request(Some(queued.clone().into()), cx));
    assert!(cx.windows().is_empty());
    host.update(cx, |host, cx| {
        host.start_product_startup(
            Ok(config.path().to_path_buf()),
            Ok(extensions.path().to_path_buf()),
            cx,
        )
    });
    assert!(!wait_for_product_startup(cx));
    assert_eq!(cx.windows().len(), 1);
    assert!(
        cx.read(super::super::super::extensions::host::startup_report)
            .is_none()
    );
    assert!(cx.read(|cx| cx.global::<ApplicationWindows>().0.borrow().is_empty()));
    assert_eq!(cx.read(|cx| host.read(cx).lifecycle_count()), 0);
    let names = cx.read(|cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .definitions()
            .map(|definition| definition.name.to_string())
            .collect::<Vec<_>>()
    });
    assert!(!names.contains(&"config.before-failure".to_owned()));
    cx.update(|cx| super::super::dispatch_launch_request(Some(queued.into()), cx));
    assert_eq!(cx.windows().len(), 1);
}

#[gpui::test]
fn invalid_config_import_prevents_extension_discovery(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    let extensions = tempfile::tempdir().unwrap();
    std::fs::write(config.path().join("pre-init.js"), "import './missing.js';").unwrap();
    install_extension(
        extensions.path(),
        "@example/skipped",
        &[],
        &[("main.js", "throw new Error('extension ran');")],
    );
    install_globals(cx);
    install_launch_gate(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    host.update(cx, |host, cx| {
        host.start_product_startup(
            Ok(config.path().to_path_buf()),
            Ok(extensions.path().to_path_buf()),
            cx,
        )
    });
    assert!(!wait_for_product_startup(cx));
    assert_eq!(cx.windows().len(), 1);
    assert!(
        cx.read(super::super::super::extensions::host::startup_report)
            .is_none()
    );
    assert_eq!(cx.read(|cx| host.read(cx).lifecycle_count()), 0);
}

#[gpui::test]
fn post_init_failure_unloads_config_and_installed_extensions(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    let extensions = tempfile::tempdir().unwrap();
    std::fs::write(
        config.path().join("pre-init.js"),
        "import * as knot from 'knot'; const { commands, editor } = knot; await commands.register('config.before', () => {}); await knot.completionContract.serve({ provideCompletions() { return { items: [] }; } });",
    )
    .unwrap();
    std::fs::write(
        config.path().join("post-init.js"),
        "throw new Error('post failed');",
    )
    .unwrap();
    install_extension(
        extensions.path(),
        "@example/loaded",
        &[],
        &[(
            "main.js",
            "import * as knot from 'knot'; const { commands } = knot; await commands.register('extension.before', () => {});",
        )],
    );
    install_globals(cx);
    install_launch_gate(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    host.update(cx, |host, cx| {
        host.start_product_startup(
            Ok(config.path().to_path_buf()),
            Ok(extensions.path().to_path_buf()),
            cx,
        )
    });
    assert!(!wait_for_product_startup(cx));
    assert_eq!(cx.windows().len(), 1);
    assert!(cx.read(|cx| cx.global::<ApplicationWindows>().0.borrow().is_empty()));
    let report = cx
        .read(super::super::super::extensions::host::startup_report)
        .unwrap();
    assert_eq!(
        report.report.entries[0].result,
        super::super::super::extensions::load::LoadResult::Loaded
    );
    assert_eq!(cx.read(|cx| host.read(cx).lifecycle_count()), 0);
    let names = cx.read(|cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .definitions()
            .map(|definition| definition.name.to_string())
            .collect::<Vec<_>>()
    });
    assert!(!names.contains(&"config.before".to_owned()));
    assert!(!names.contains(&"extension.before".to_owned()));
    assert_eq!(
        cx.read(super::super::super::extensions::host::completion_provider_count),
        0
    );
}

#[gpui::test]
fn post_init_validation_failure_waits_for_installed_extensions(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    let extensions = tempfile::tempdir().unwrap();
    std::fs::write(
        config.path().join("pre-init.js"),
        "globalThis.preRan = true;",
    )
    .unwrap();
    std::fs::write(config.path().join("post-init.js"), "import './missing.js';").unwrap();
    install_extension(
        extensions.path(),
        "@example/loaded",
        &[],
        &[("main.js", "export {};")],
    );
    install_globals(cx);
    install_launch_gate(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    host.update(cx, |host, cx| {
        host.start_product_startup(
            Ok(config.path().to_path_buf()),
            Ok(extensions.path().to_path_buf()),
            cx,
        )
    });
    assert!(!wait_for_product_startup(cx));
    let report = cx
        .read(super::super::super::extensions::host::startup_report)
        .unwrap();
    assert_eq!(
        report.report.entries[0].result,
        super::super::super::extensions::load::LoadResult::Loaded
    );
    assert_eq!(cx.read(|cx| host.read(cx).lifecycle_count()), 0);
    assert!(cx.read(|cx| cx.global::<ApplicationWindows>().0.borrow().is_empty()));
}

#[gpui::test]
fn installed_api_version_rejection_prevents_evaluation_and_preserves_dependency_diagnostics(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    const PROBE: &str = "import {commands, workbench} from 'knot'; await workbench.writeClipboardText('rejected entry evaluated'); await commands.register('rejected-entry', () => {});";
    for (suffix, version) in [
        ("missing", None),
        ("null", Some(serde_json::Value::Null)),
        ("string", Some(serde_json::json!("1"))),
        ("boolean", Some(serde_json::json!(true))),
        ("zero", Some(serde_json::json!(0))),
        ("fraction", Some(serde_json::json!(1.5))),
        ("unsupported", Some(serde_json::json!(2))),
    ] {
        let name = format!("@example/api-{suffix}");
        install_extension(root.path(), &name, &[], &[("main.js", PROBE)]);
        let manifest_path = root.path().join(&name).join("knot.jsonc");
        let mut manifest: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
        match version {
            Some(version) => manifest["apiVersion"] = version,
            None => {
                manifest.as_object_mut().unwrap().remove("apiVersion");
            }
        }
        std::fs::write(manifest_path, manifest.to_string()).unwrap();
        install_extension(
            root.path(),
            &format!("@example/dependent-{suffix}"),
            &[&name],
            &[("main.js", PROBE)],
        );
    }
    install_extension(
        root.path(),
        "@example/duplicate",
        &[],
        &[("main.js", PROBE)],
    );
    install_extension(
        root.path(),
        "@example/duplicate-peer",
        &[],
        &[("main.js", PROBE)],
    );
    let duplicate_path = root.path().join("@example/duplicate-peer/knot.jsonc");
    std::fs::write(
        duplicate_path,
        r#"{"name":"@example/duplicate","apiVersion":2,"version":"1.0.0","main":"main.js"}"#,
    )
    .unwrap();
    install_extension(
        root.path(),
        "@example/independent",
        &[],
        &[(
            "main.js",
            "import {commands} from 'knot'; await commands.register('admission.independent', () => {});",
        )],
    );
    let documents = install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let _shell = headless_window(document, model, cx);
    let _window = Headless;
    cx.update(|cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("admission sentinel".into()))
    });
    host.update(cx, |host, cx| {
        host.start_installed_extensions(root.path().to_path_buf(), cx)
    });
    let report = wait_for_extension_report(&host, cx);
    assert_eq!(report.report.entries.len(), 17);
    for suffix in [
        "missing",
        "null",
        "string",
        "boolean",
        "zero",
        "fraction",
        "unsupported",
    ] {
        let rejected = format!("@example/api-{suffix}");
        let dependent = format!("@example/dependent-{suffix}");
        for name in [&rejected, &dependent] {
            let entry = report
                .report
                .entries
                .iter()
                .find(|entry| entry.name.as_ref() == Some(name))
                .unwrap();
            assert!(
                matches!(&entry.result, super::super::super::extensions::load::LoadResult::Failed(cause) if cause.contains("apiVersion") && cause.contains("expected") && cause.contains("declared")),
                "{entry:?}"
            );
        }
    }
    let duplicates = report
        .report
        .entries
        .iter()
        .filter(|entry| entry.name.as_deref() == Some("@example/duplicate"))
        .collect::<Vec<_>>();
    assert_eq!(duplicates.len(), 2);
    assert!(duplicates.iter().all(|entry| matches!(&entry.result, super::super::super::extensions::load::LoadResult::Failed(cause) if cause.contains("duplicate package ID"))));
    assert!(duplicates.iter().any(|entry| matches!(&entry.result, super::super::super::extensions::load::LoadResult::Failed(cause) if cause.contains("unsupported apiVersion"))));
    cx.read(|cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            "admission sentinel"
        );
        assert!(
            cx.global::<ApplicationProductCommands>()
                .0
                .read(cx)
                .catalog()
                .borrow()
                .resolve("rejected-entry")
                .is_err()
        );
        assert!(
            cx.global::<ApplicationProductCommands>()
                .0
                .read(cx)
                .catalog()
                .borrow()
                .resolve("admission.independent")
                .is_ok()
        );
        assert_eq!(host.read(cx).lifecycle_count(), 1);
    });
}

#[gpui::test]
fn checked_authoring_examples_run_as_an_installed_version_one_package(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    install_extension(
        root.path(),
        "@example/guide",
        &[],
        &[
            (
                "main.js",
                "import {deactivateFeature} from './activation.js'; import './errors.js'; import {commands} from 'knot'; await commands.register('guide.test-deactivate', deactivateFeature);",
            ),
            (
                "activation.js",
                include_str!("../../../../scripts/extensions/examples/activation.js"),
            ),
            (
                "errors.js",
                include_str!("../../../../scripts/extensions/examples/errors.js"),
            ),
        ],
    );
    let documents = install_globals(cx);
    cx.update(super::super::bind_product_keys);
    let original_binding = cx.read(|cx| keymap_command(cx, "cmd-g", Some("editor")));
    let host = cx.update(super::super::super::extensions::host::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    model.update(cx, |model, _| model.replace(0..0, "text").unwrap());
    let (window, native_window) = product_window(document, model.clone(), cx);
    host.update(cx, |host, cx| {
        host.start_installed_extensions(root.path().to_path_buf(), cx)
    });
    let report = wait_for_extension_report(&host, cx);
    assert_eq!(
        report.report.entries[0].result,
        super::super::super::extensions::load::LoadResult::Loaded
    );
    cx.read(|cx| {
        assert_eq!(
            keymap_command(cx, "cmd-g", Some("editor")).as_deref(),
            Some("guide.compose")
        )
    });
    let annotate = dispatch_product_command(&window, native_window, "guide.compose", cx);
    assert_eq!(wait_for_command(annotate, cx), CommandOutcome::Completed);
    cx.read(|cx| assert_eq!(model.read(cx).resolved_contributions().len(), 1));
    let invalid = dispatch_product_command(&window, native_window, "guide.insert", cx);
    assert!(matches!(
        wait_for_command(invalid, cx),
        CommandOutcome::InvalidArgument { .. }
    ));
    let target = cx
        .update_window(native_window, |_, _, cx| {
            window.update(cx, |window, cx| {
                window.focus_active_surface(cx);
                window.capture_command_target(cx)
            })
        })
        .unwrap();
    let dispatcher = cx.read(|cx| cx.global::<ApplicationProductCommands>().0.clone());
    let insertion = dispatcher.update(cx, |dispatcher, cx| {
        dispatcher.dispatch(
            Command {
                name: "guide.insert".into(),
                arguments: CommandArgumentValue::String("!".into()),
            },
            target,
            cx,
        )
    });
    assert_eq!(wait_for_command(insertion, cx), CommandOutcome::Completed);
    cx.read(|cx| assert_eq!(model.read(cx).text(), "!text"));
    let native_child = dispatch_product_command(&window, native_window, "guide.select-all", cx);
    assert_eq!(
        wait_for_command(native_child, cx),
        CommandOutcome::Completed
    );
    let native_copy =
        dispatch_product_command(&window, native_window, super::super::COPY_COMMAND, cx);
    assert_eq!(wait_for_command(native_copy, cx), CommandOutcome::Completed);
    cx.read(|cx| assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "!text"));
    let tree = wait_for_contributed_view(&window, "guide.outline", cx);
    wait_for_api_condition(cx, |cx| tree.read(cx).root_labels() == ["Guide"]);
    let copy_editor = cx.read(|cx| {
        window
            .read(cx)
            .workbench
            .read(cx)
            .focused_editor()
            .cloned()
            .expect("document editor is focused before the tree")
    });
    wait_for_api_condition(cx, |cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .catalog()
            .borrow()
            .resolve_view(tree.read(cx).instance_id(), "copy")
            .is_some()
    });
    cx.update_window(native_window, |_, native_window, cx| {
        tree.update(cx, |tree, cx| assert!(tree.select_item("root", cx)));
        focus_view(&tree.focus_handle(cx), native_window, cx);
    })
    .unwrap();
    let copy = dispatch_tree_copy(&window, native_window, cx);
    assert_eq!(wait_for_command(copy, cx), CommandOutcome::Completed);
    cx.read(|cx| assert_eq!(cx.read_from_clipboard().unwrap().text().unwrap(), "root"));
    wait_for_api_condition(cx, |cx| {
        super::super::super::extensions::host::completion_provider_count(cx) == 1
    });
    cx.update_window(native_window, |_, native_window, cx| {
        focus_view(&copy_editor.read(cx).focus_handle(cx), native_window, cx);
    })
    .unwrap();
    let completion = dispatch_product_command(
        &window,
        native_window,
        super::super::SHOW_COMPLETIONS_COMMAND,
        cx,
    );
    assert_eq!(wait_for_command(completion, cx), CommandOutcome::Completed);
    let editor = cx.read(|cx| {
        window
            .read(cx)
            .workbench
            .read(cx)
            .focused_editor()
            .unwrap()
            .clone()
    });
    wait_for_api_condition(cx, |cx| {
        editor
            .read(cx)
            .editor()
            .read(cx)
            .completion_state()
            .is_some_and(|(items, pending, failures, _)| {
                items == 1 && pending == 0 && failures == 0
            })
    });
    let cleanup = dispatch_product_command(&window, native_window, "guide.test-deactivate", cx);
    assert_eq!(wait_for_command(cleanup, cx), CommandOutcome::Completed);
    cx.read(|cx| {
        assert!(!tree.read(cx).lifecycle_state().0);
        assert!(model.read(cx).resolved_contributions().is_empty());
        assert_eq!(
            keymap_command(cx, "cmd-g", Some("editor")),
            original_binding
        );
        assert_eq!(
            super::super::super::extensions::host::completion_provider_count(cx),
            0
        );
        assert!(
            cx.global::<ApplicationProductCommands>()
                .0
                .read(cx)
                .catalog()
                .borrow()
                .resolve("guide.compose")
                .is_err()
        );
    });
}

/// Every API group, called with the option shapes `knot.d.ts` declares, so an
/// option the host rejects or ignores fails here rather than in a package.
#[gpui::test]
fn declared_api_options_are_accepted_by_the_real_host(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    install_extension(
        root.path(),
        "@example/coverage",
        &[],
        &[
            (
                "main.js",
                "import {exerciseApi, exerciseEditor} from './coverage.js'; import {commands} from 'knot'; await commands.register('coverage.run', exerciseApi); await commands.register('coverage.editor', exerciseEditor);",
            ),
            (
                "coverage.js",
                include_str!("../../../../scripts/extensions/examples/coverage.js"),
            ),
        ],
    );
    entitlements::declare(root.path(), "@example/coverage", &["process"]);
    cx.update(|cx| {
        crate::app::extensions::entitlements::decide(
            "@example/coverage",
            &[knot_model::extensions::package::Entitlement::Process],
            knot_model::extensions::entitlements::Decision::Granted,
            cx,
        );
    });
    let documents = install_globals(cx);
    cx.update(super::super::bind_product_keys);
    let host = cx.update(super::super::super::extensions::host::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let (window, native_window) = product_window(document, model, cx);
    host.update(cx, |host, cx| {
        host.start_installed_extensions(root.path().to_path_buf(), cx)
    });
    let report = wait_for_extension_report(&host, cx);
    assert_eq!(
        report.report.entries[0].result,
        super::super::super::extensions::load::LoadResult::Loaded
    );
    let run = dispatch_product_command(&window, native_window, "coverage.run", cx);
    assert_eq!(wait_for_command(run, cx), CommandOutcome::Completed);
    cx.update_window(native_window, |_, _, cx| {
        window.update(cx, |window, cx| window.focus_active_surface(cx))
    })
    .unwrap();
    let editor = dispatch_product_command(&window, native_window, "coverage.editor", cx);
    assert_eq!(wait_for_command(editor, cx), CommandOutcome::Completed);
}

#[gpui::test]
fn on_disk_extensions_load_in_order_invoke_dependencies_and_isolate_failures(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    install_extension(
        root.path(),
        "@example/base",
        &[],
        &[
            (
                "dist/main.js",
                r#"
            import * as knot from 'knot'; const { commands, editor, workbench } = knot;
            import { prefix } from './words.js';
            await commands.register('example.base', async ({ buffer }) => {
                const snapshot = await buffer.snapshot();
                await buffer.applyEdits([{
                    range: { startByteOffset: 0, endByteOffset: 0 },
                    text: prefix,
                }], { ifRevision: snapshot.revision });
            });
            await knot.completionContract.serve({
                provideCompletions() { return { items: [{ label: 'Installed', insertText: 'Installed' }] }; }
            });
        "#,
            ),
            ("dist/words.js", "export const prefix = 'base ';"),
        ],
    );
    install_extension(
        root.path(),
        "@example/dependent",
        &["@example/base"],
        &[(
            "main.js",
            r#"
            import * as knot from 'knot'; const { commands } = knot;
            await commands.register('example.dependent', async () => {
                await commands.invoke('example.base', null);
            });
        "#,
        )],
    );
    install_extension(
        root.path(),
        "@example/broken",
        &[],
        &[(
            "main.js",
            r#"
            import * as knot from 'knot'; const { commands, editor, workbench } = knot;
            await commands.register('example.shared', async () => {});
            await knot.completionContract.serve({
                provideCompletions() { return { items: [] }; }
            });
            await workbench.registerView({
                id: 'example.broken.outline',
                title: 'Broken outline',
                content: { kind: 'tree', provider: { getChildren() { return []; } } },
            });
            await commands.registerForView('example.broken.outline', 'copy', async () => {});
            throw new Error('broken entry');
        "#,
        )],
    );
    install_extension(
        root.path(),
        "@example/blocked",
        &["@example/broken"],
        &[("main.js", "throw new Error('must not run');")],
    );
    install_extension(
        root.path(),
        "@example/independent",
        &[],
        &[(
            "main.js",
            r#"
            import * as knot from 'knot'; const { commands } = knot;
            await commands.register('example.shared', async () => {});
        "#,
        )],
    );
    let invalid = root.path().join("@example/invalid");
    std::fs::create_dir_all(&invalid).unwrap();
    std::fs::write(invalid.join("knot.jsonc"), "{ invalid").unwrap();

    let documents = install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model.clone(), cx);
    let native_window = Headless;
    host.update(cx, |host, cx| {
        host.start_installed_extensions(root.path().to_path_buf(), cx)
    });
    let report = wait_for_extension_report(&host, cx);
    cx.read(|cx| assert!(window.read(cx).contributed_views.is_empty()));
    let result = |name| {
        report
            .report
            .entries
            .iter()
            .find(|entry| entry.name.as_deref() == Some(name))
            .unwrap()
            .result
            .clone()
    };
    assert_eq!(
        result("@example/base"),
        super::super::super::extensions::load::LoadResult::Loaded
    );
    assert_eq!(
        result("@example/dependent"),
        super::super::super::extensions::load::LoadResult::Loaded
    );
    assert_eq!(
        result("@example/independent"),
        super::super::super::extensions::load::LoadResult::Loaded
    );
    assert!(
        matches!(result("@example/broken"), super::super::super::extensions::load::LoadResult::Failed(cause) if cause.contains("broken entry"))
    );
    assert!(
        matches!(result("@example/blocked"), super::super::super::extensions::load::LoadResult::Failed(cause) if cause.contains("@example/broken"))
    );
    assert!(report.report.entries.iter().any(|entry| entry.directory == invalid && matches!(&entry.result, super::super::super::extensions::load::LoadResult::Failed(cause) if cause.contains("invalid knot.jsonc"))));
    let definitions = cx.read(|cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .definitions()
            .map(|definition| definition.name.to_string())
            .collect::<Vec<_>>()
    });
    assert!(definitions.contains(&"example.base".to_owned()));
    assert!(definitions.contains(&"example.dependent".to_owned()));
    assert!(definitions.contains(&"example.shared".to_owned()));
    assert_eq!(
        definitions
            .iter()
            .filter(|name| name.as_str() == "example.shared")
            .count(),
        1
    );
    cx.read(|cx| assert!(window.read(cx).contributed_views.is_empty()));
    let execution = dispatch_product_command(&window, native_window, "example.dependent", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    assert_eq!(cx.read(|cx| model.read(cx).text()), "base ");
    assert_eq!(
        cx.read(super::super::super::extensions::host::completion_provider_count),
        1
    );

    let mut report_command =
        dispatch_product_command(&window, native_window, SHOW_EXTENSION_REPORT_COMMAND, cx);
    settle(cx);
    assert_eq!(
        report_command.completion.try_recv().unwrap(),
        CommandOutcome::Completed
    );
    let (reports, focused) = startup_reports(&window, cx);
    assert_eq!(reports.len(), 1);
    assert!(focused);
    assert!(reports[0].contains("- `@example/dependent`"));
    // A second run focuses the open report rather than opening another.
    let mut again =
        dispatch_product_command(&window, native_window, SHOW_EXTENSION_REPORT_COMMAND, cx);
    settle(cx);
    assert_eq!(
        again.completion.try_recv().unwrap(),
        CommandOutcome::Completed
    );
    assert_eq!(startup_reports(&window, cx).0.len(), 1);
}

#[gpui::test]
fn extension_startup_shows_known_outcomes_while_a_later_entry_is_pending(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    install_extension(
        root.path(),
        "@example/a-ready",
        &[],
        &[("main.js", "export {};")],
    );
    install_extension(
        root.path(),
        "@example/z-pending",
        &[],
        &[("main.js", "await new Promise(() => {});")],
    );
    let invalid = root.path().join("@example/invalid");
    std::fs::create_dir_all(&invalid).unwrap();
    std::fs::write(invalid.join("knot.jsonc"), "{ invalid").unwrap();

    install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    host.update(cx, |host, cx| {
        host.start_installed_extensions(root.path().to_path_buf(), cx)
    });
    let mut published = None;
    crate::test_support::wait_until(cx, |cx| {
        let report = cx
            .read(super::super::super::extensions::host::startup_report)
            .unwrap();
        if report.report.entries.len() == 2 {
            published = Some(report);
        }
        published.is_some()
    });
    let report = published.unwrap();
    assert_eq!(
        report.state,
        super::super::super::extensions::host::StartupState::Loading
    );
    assert_eq!(report.report.entries[0].directory, invalid);
    assert!(matches!(
        &report.report.entries[0].result,
        super::super::super::extensions::load::LoadResult::Failed(cause)
            if cause.contains("invalid knot.jsonc")
    ));
    assert_eq!(
        report.report.entries[1].name.as_deref(),
        Some("@example/a-ready")
    );
    assert_eq!(
        report.report.entries[1].result,
        super::super::super::extensions::load::LoadResult::Loaded
    );
}

#[gpui::test]
fn extension_startup_rescans_changed_directories_and_cleans_old_registrations(
    cx: &mut TestAppContext,
) {
    let root = tempfile::tempdir().unwrap();
    install_extension(
        root.path(),
        "@example/old",
        &[],
        &[(
            "main.js",
            r#"
            import * as knot from 'knot'; const { commands, editor } = knot;
            await commands.register('example.old', async () => {});
            await knot.completionContract.serve({
                provideCompletions() { return { items: [] }; }
            });
        "#,
        )],
    );
    install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    host.update(cx, |host, cx| {
        host.start_installed_extensions(root.path().to_path_buf(), cx)
    });
    let first = wait_for_extension_report(&host, cx);
    assert_eq!(first.report.entries.len(), 1);
    assert_eq!(
        first.report.entries[0].name.as_deref(),
        Some("@example/old")
    );
    assert_eq!(
        cx.read(super::super::super::extensions::host::completion_provider_count),
        1
    );

    std::fs::remove_dir_all(root.path().join("@example/old")).unwrap();
    install_extension(
        root.path(),
        "@example/new",
        &[],
        &[(
            "main.js",
            r#"
            import * as knot from 'knot'; const { commands } = knot;
            await commands.register('example.new', async () => {});
        "#,
        )],
    );
    host.update(cx, |host, cx| {
        host.start_installed_extensions(root.path().to_path_buf(), cx)
    });
    let second = wait_for_extension_report(&host, cx);
    assert_eq!(second.report.entries.len(), 1);
    assert_eq!(
        second.report.entries[0].name.as_deref(),
        Some("@example/new")
    );
    assert_eq!(
        second.report.entries[0].result,
        super::super::super::extensions::load::LoadResult::Loaded
    );
    assert_eq!(
        cx.read(super::super::super::extensions::host::completion_provider_count),
        0
    );
    let definitions = cx.read(|cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .definitions()
            .map(|definition| definition.name.to_string())
            .collect::<Vec<_>>()
    });
    assert!(definitions.contains(&"example.new".to_owned()));
    assert!(!definitions.contains(&"example.old".to_owned()));
}

#[gpui::test]
fn installed_packages_run_through_the_product_command_bridge(cx: &mut TestAppContext) {
    let storage = tempfile::tempdir().unwrap();
    let installed = tempfile::tempdir().unwrap();
    let root = installed.path().to_path_buf();
    install_extension(
        &root,
        "@example/text-utils",
        &[],
        &[("main.js", include_str!("fixtures/text_utils.js"))],
    );
    install_extension(
        &root,
        "@example/word-tools",
        &["@example/text-utils"],
        &[
            ("main.js", include_str!("fixtures/word_tools.js")),
            ("names.js", include_str!("fixtures/word_tools_names.js")),
        ],
    );
    install_extension(
        &root,
        "@example/storage-demo",
        &[],
        &[("main.js", include_str!("fixtures/storage_demo.js"))],
    );
    let documents = install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    host.update(cx, |host, cx| {
        host.set_test_storage_root(storage.path().to_owned(), cx)
    });
    let document = cx.update(|cx| create_untitled_document(&documents, cx));
    let model = cx.read(|cx| documents.read(cx).get(document).unwrap().model().clone());
    let window = headless_window(document, model.clone(), cx);
    let native_window = Headless;
    host.update(cx, |host, cx| {
        host.start_installed_extensions(root.clone(), cx)
    });
    let report = wait_for_extension_report(&host, cx);
    assert_eq!(report.report.entries.len(), 3);
    assert!(
        report
            .report
            .entries
            .iter()
            .all(|entry| entry.result == super::super::super::extensions::load::LoadResult::Loaded)
    );
    let execution = dispatch_product_command(&window, native_window, "example.greet", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    assert_eq!(cx.read(|cx| model.read(cx).text()), "Hello ");
    for activations in 1..=2 {
        if activations == 2 {
            host.update(cx, |host, cx| {
                host.start_installed_extensions(root.clone(), cx)
            });
            let report = wait_for_extension_report(&host, cx);
            assert!(
                report.report.entries.iter().all(|entry| entry.result
                    == super::super::super::extensions::load::LoadResult::Loaded)
            );
        }
        let execution =
            dispatch_product_command(&window, native_window, "example.storage-report", cx);
        assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
        let report: serde_json::Value = cx.read(|cx| {
            serde_json::from_str(&cx.read_from_clipboard().unwrap().text().unwrap()).unwrap()
        });
        assert_eq!(report["activations"]["found"], true);
        assert_eq!(
            report["activations"]["value"].as_f64(),
            Some(f64::from(activations))
        );
        assert_eq!(
            report["example"]["value"]["optional"],
            serde_json::Value::Null
        );
        assert_eq!(report["missing"], serde_json::json!({"found": false}));
        assert_eq!(
            report["keys"],
            serde_json::json!(["activations", "example"])
        );
    }
}

static DISABLED_BUNDLED: &[knot_bundled::BundledSource] = &[knot_bundled::BundledSource {
    manifest: r#"{ "name": "@knot/disabled", "apiVersion": 1, "version": "1.0.0", "main": "dist/main.js" }"#,
    data: &[],
    assets: &[],
    sources: &[(
        "dist/main.js",
        r#"import { commands } from "knot";
await commands.register("disabled.ping", async () => {});"#,
    )],
}];

#[gpui::test]
fn pre_init_disables_bundled_and_installed_packages(cx: &mut TestAppContext) {
    use crate::app::extensions::load::LoadResult;
    let config = tempfile::tempdir().unwrap();
    let extensions = tempfile::tempdir().unwrap();
    std::fs::write(
        config.path().join("pre-init.js"),
        r#"import { settings } from "knot";
await settings.set("extensions.disabled", ["@knot/disabled", "@example/entitled", "@example/missing"]);"#,
    )
    .unwrap();
    install_extension(
        extensions.path(),
        "@example/dependent",
        &["@knot/disabled"],
        &[("main.js", "")],
    );
    install_extension(
        extensions.path(),
        "@example/entitled",
        &[],
        &[("main.js", "")],
    );
    entitlements::declare(extensions.path(), "@example/entitled", &["process"]);
    install_globals(cx);
    install_launch_gate(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    host.update(cx, |host, cx| {
        host.set_bundled_packages(DISABLED_BUNDLED);
        host.start_product_startup(
            Ok(config.path().to_path_buf()),
            Ok(extensions.path().to_path_buf()),
            cx,
        )
    });
    // A disabled package is never asked about, so startup completes without
    // a consent window.
    assert!(wait_for_product_startup(cx));
    let report = cx
        .read(super::super::super::extensions::host::startup_report)
        .unwrap();
    let result = |name: &str| {
        report
            .report
            .entries
            .iter()
            .find(|entry| entry.name.as_deref() == Some(name))
            .unwrap()
            .result
            .clone()
    };
    let disabled = LoadResult::NotLoaded("not loaded: disabled by extensions.disabled".into());
    assert_eq!(result("@knot/disabled"), disabled);
    assert_eq!(result("@example/entitled"), disabled);
    assert!(matches!(
        result("@example/dependent"),
        LoadResult::Failed(_)
    ));
    let registered = cx.read(|cx| {
        cx.global::<ApplicationProductCommands>()
            .0
            .read(cx)
            .definitions()
            .any(|definition| definition.name.as_ref() == "disabled.ping")
    });
    assert!(!registered);

    // Restart Extension keeps honoring the setting.
    let restarted = Arc::new(Mutex::new(None));
    let sink = restarted.clone();
    host.update(cx, |host, cx| {
        let task = host.restart_package("@knot/disabled".into(), None, cx);
        cx.spawn(async move |_, _| *sink.lock().unwrap() = Some(task.await))
            .detach();
    });
    wait_for_api_condition(cx, |_| restarted.lock().unwrap().is_some());
    assert_eq!(restarted.lock().unwrap().take().unwrap().result, disabled);
}

#[gpui::test]
fn code_free_packages_register_declarative_contributions_without_isolates(cx: &mut TestAppContext) {
    use crate::app::convert::ThemePaint as _;
    use crate::app::icons::file_definition;
    use crate::app::settings::{
        ApplicationSettings, KEYMAP_PRESET, SettingsScope, THEME_DARK, editor_tab_size,
    };
    use crate::app::theme::{color, theme};
    use knot_model::icons::{IconColor, IconDefinition, IconSource};

    let config = tempfile::tempdir().unwrap();
    let extensions = tempfile::tempdir().unwrap();
    install_declarative_package(
        extensions.path(),
        serde_json::json!({
            "name": "@example/declarative",
            "apiVersion": 1,
            "version": "1.0.0",
            "contributes": {
                "colors": [
                    {
                        "key": "icon.rust",
                        "description": "Rust file icon",
                        "defaults": { "dark": "#dea584", "light": "#b7410e" }
                    }
                ],
                "icons": {
                    "file.rust": { "lucide": "file-code", "color": "icon.rust" }
                },
                "languages": [
                    {
                        "id": "rust",
                        "name": "Rust",
                        "grammar": "rust",
                        "fileExtensions": ["rs"],
                        "queries": {
                            "highlights": ["queries/base.scm", "queries/extra.scm"]
                        },
                        "comments": { "line": ["//"] },
                        "settings": { "editor.tabSize": 2 }
                    }
                ],
                "themes": ["themes/ocean.jsonc"],
                "keymapPresets": ["presets/derived.jsonc"]
            }
        }),
        &[
            ("queries/base.scm", "(identifier) @variable"),
            ("queries/extra.scm", "\"fn\" @keyword"),
            (
                "themes/ocean.jsonc",
                r##"{
                    // Code-free dark theme
                    "name": "Ocean",
                    "appearance": "dark",
                    "colors": { "background": "#123456" },
                    "syntax": { "keyword": { "color": "#abcdef" } }
                }"##,
            ),
            (
                "presets/derived.jsonc",
                r#"{
                    "name": "derived",
                    "title": "Derived",
                    "base": "knot",
                    "bindings": [
                        { "key": "secondary-d", "command": null, "view": "editor" },
                        { "key": "secondary-u", "command": "file.new", "view": "editor" }
                    ]
                }"#,
            ),
        ],
    );

    install_globals(cx);
    cx.update(super::super::bind_product_keys);
    install_launch_gate(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    host.update(cx, |host, cx| {
        host.start_product_startup(
            Ok(config.path().to_path_buf()),
            Ok(extensions.path().to_path_buf()),
            cx,
        )
    });
    assert!(wait_for_product_startup(cx));

    // Code-free packages create zero V8 isolates while reporting Loaded.
    cx.read(|cx| {
        assert_eq!(host.read(cx).lifecycle_count(), 0);
        let memory = crate::app::extensions::host::memory_report(cx);
        assert!(!memory.contains("@example/declarative"), "{memory}");
        assert!(
            !memory.lines().any(|line| line.starts_with("- ")),
            "{memory}"
        );
        let report = crate::app::extensions::host::startup_report_text(cx);
        assert!(report.contains("## Loaded"), "{report}");
        assert!(report.contains("- `@example/declarative`"), "{report}");

        let rust = crate::app::languages::get("rust", cx).expect("registered rust");
        assert_eq!(
            rust.queries.highlights,
            "(identifier) @variable\n\"fn\" @keyword"
        );
        assert_eq!(
            crate::app::languages::for_file(
                &ResourceUri::parse("file:///src/lib.rs").unwrap(),
                cx,
            ),
            "rust"
        );
        assert_eq!(
            crate::app::languages::editing_configuration("rust", cx)
                .unwrap()
                .line_comments,
            ["//"]
        );
        assert_eq!(
            editor_tab_size(
                &SettingsScope {
                    language: Some("rust".into()),
                    ..Default::default()
                },
                cx,
            ),
            2
        );
        assert_eq!(
            file_definition(Some("lib.rs"), Some("rust"), false, cx),
            IconDefinition {
                source: IconSource::Lucide("file-code".into()),
                color: IconColor::Key("icon.rust".into()),
            }
        );
        assert_eq!(
            theme(cx).paint_color("icon.rust"),
            gpui::rgb(0xdea584).into()
        );
    });

    cx.update(|cx| {
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(THEME_DARK.key(), "Ocean".into(), SettingsScope::default())
            .unwrap();
        cx.global_mut::<ApplicationSettings>()
            .0
            .set(
                KEYMAP_PRESET.key(),
                "derived".into(),
                SettingsScope::default(),
            )
            .unwrap();
    });
    settle(cx);

    let secondary = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    cx.read(|cx| {
        assert_eq!(
            theme(cx).paint_color(color::BACKGROUND),
            gpui::rgb(0x123456).into()
        );
        assert_eq!(
            keymap_command(cx, &format!("{secondary}-u"), Some("editor")).as_deref(),
            Some("file.new")
        );
        assert_eq!(
            keymap_command(cx, &format!("{secondary}-d"), Some("editor")),
            None
        );
        assert_eq!(
            keymap_command(cx, &format!("{secondary}-s"), None).as_deref(),
            Some("file.save")
        );
    });
}

#[gpui::test]
fn hybrid_packages_and_post_init_layer_over_declarative_contributions(cx: &mut TestAppContext) {
    use crate::app::convert::ThemePaint as _;
    use crate::app::icons::icon_definition;
    use crate::app::settings::{SettingsScope, editor_tab_size};
    use crate::app::theme::{color, theme};
    use knot_model::icons::IconDefinition;

    let config = tempfile::tempdir().unwrap();
    let extensions = tempfile::tempdir().unwrap();
    install_declarative_package(
        extensions.path(),
        serde_json::json!({
            "name": "@example/base-lang",
            "apiVersion": 1,
            "version": "1.0.0",
            "contributes": {
                "icons": {
                    "file.python": { "lucide": "file-code" }
                },
                "languages": [
                    {
                        "id": "python",
                        "name": "Python",
                        "grammar": "python",
                        "fileExtensions": ["py"],
                        "queries": { "highlights": "queries/highlights.scm" },
                        "settings": { "editor.tabSize": 2 }
                    }
                ],
                "themes": ["themes/custom.jsonc"],
                "keymapPresets": ["presets/custom.jsonc"]
            }
        }),
        &[
            ("queries/highlights.scm", "(identifier) @variable"),
            (
                "themes/custom.jsonc",
                r##"{ "name": "Custom", "appearance": "dark", "colors": { "background": "#111111" } }"##,
            ),
            (
                "presets/custom.jsonc",
                r#"{ "name": "custom-preset", "title": "Declarative", "bindings": [{ "key": "ctrl-alt-k", "command": "file.open" }] }"#,
            ),
        ],
    );
    install_declarative_package(
        extensions.path(),
        serde_json::json!({
            "name": "@example/hybrid",
            "apiVersion": 1,
            "version": "1.0.0",
            "main": "main.js",
            "requires": ["@example/base-lang"],
            "contributes": {
                "colors": [
                    {
                        "key": "hybrid.accent",
                        "description": "Hybrid accent",
                        "defaults": { "dark": "#224466", "light": "#664422" }
                    }
                ],
                "icons": {
                    "hybrid.badge": { "lucide": "star", "color": "hybrid.accent" }
                },
                "languages": [
                    {
                        "id": "rust",
                        "name": "Rust",
                        "grammar": "rust",
                        "fileExtensions": ["rs"],
                        "queries": { "highlights": "queries/highlights.scm" }
                    }
                ]
            }
        }),
        &[
            ("queries/highlights.scm", "(identifier) @variable"),
            (
                "main.js",
                r#"
                import { commands, languages } from "knot";
                const rust = await languages.get("rust");
                const python = await languages.get("python");
                if (rust?.name !== "Rust" || python?.name !== "Python") {
                    throw new Error("declarative languages were not committed before main");
                }
                await commands.register("hybrid.check", () => {});
                "#,
            ),
        ],
    );
    std::fs::write(
        config.path().join("post-init.js"),
        r##"
        import { icons, keymaps, languages, settings, themes } from "knot";
        await languages.register({
            id: "python",
            name: "Python Custom",
            grammar: "python",
            fileExtensions: ["py"],
            queries: { highlights: "" },
            settings: { "editor.tabSize": 8 },
        });
        await themes.register({
            name: "Custom",
            appearance: "dark",
            colors: { background: "#654321" },
        });
        await keymaps.registerPreset({
            name: "custom-preset",
            title: "Post-Init Preset",
            bindings: [{ key: "ctrl-alt-k", command: "hybrid.check" }],
        });
        await icons.override("file.python", { lucide: "bookmark" });
        await settings.set("theme.dark", "Custom");
        await settings.set("keymap.preset", "custom-preset");
        "##,
    )
    .unwrap();

    install_globals(cx);
    cx.update(super::super::bind_product_keys);
    install_launch_gate(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    host.update(cx, |host, cx| {
        host.start_product_startup(
            Ok(config.path().to_path_buf()),
            Ok(extensions.path().to_path_buf()),
            cx,
        )
    });
    assert!(wait_for_product_startup(cx));

    cx.read(|cx| {
        // Only the hybrid package and personal config hold V8 isolates.
        assert_eq!(host.read(cx).lifecycle_count(), 2);
        let memory = crate::app::extensions::host::memory_report(cx);
        assert!(!memory.contains("@example/base-lang"), "{memory}");
        assert!(memory.contains("- @example/hybrid:"), "{memory}");
        assert!(memory.contains("- personal config:"), "{memory}");

        assert!(
            cx.global::<ApplicationProductCommands>()
                .0
                .read(cx)
                .catalog()
                .borrow()
                .resolve("hybrid.check")
                .is_ok()
        );
        assert_eq!(
            crate::app::languages::get("python", cx).unwrap().info.name,
            "Python Custom"
        );
        assert_eq!(
            editor_tab_size(
                &SettingsScope {
                    language: Some("python".into()),
                    ..Default::default()
                },
                cx,
            ),
            8
        );
        assert_eq!(
            theme(cx).paint_color(color::BACKGROUND),
            gpui::rgb(0x654321).into()
        );
        assert_eq!(
            theme(cx).paint_color("hybrid.accent"),
            gpui::rgb(0x224466).into()
        );
        assert_eq!(
            keymap_command(cx, "ctrl-alt-k", None).as_deref(),
            Some("hybrid.check")
        );
        assert_eq!(
            icon_definition("file.python", cx),
            IconDefinition::lucide("bookmark")
        );
    });
}

#[gpui::test]
fn declarative_validation_and_hybrid_failures_roll_back_atomically_and_block_dependents(
    cx: &mut TestAppContext,
) {
    use crate::app::extensions::load::LoadResult;
    use crate::app::icons::defined_icon;
    use crate::app::theme::{ColorDefault, ColorDefinition};
    use crate::app::themes::ApplicationThemes;

    let root = tempfile::tempdir().unwrap();
    let blocked_main = "throw new Error('dependent of failed declarative package must not run');";

    // 1. Bad tree-sitter query after earlier valid color and icon declarations.
    install_declarative_package(
        root.path(),
        serde_json::json!({
            "name": "@example/bad-query",
            "apiVersion": 1,
            "version": "1.0.0",
            "contributes": {
                "colors": [{ "key": "bad.query.color", "description": "x", "defaults": { "dark": "#111111", "light": "#eeeeee" } }],
                "icons": { "bad.query.icon": { "lucide": "star" } },
                "languages": [{
                    "id": "rust",
                    "name": "Rust",
                    "grammar": "rust",
                    "queries": { "highlights": "queries/highlights.scm" }
                }]
            }
        }),
        &[("queries/highlights.scm", "(not_a_rust_node) @keyword")],
    );
    install_extension(
        root.path(),
        "@example/dep-bad-query",
        &["@example/bad-query"],
        &[("main.js", blocked_main)],
    );

    // 2. Duplicate color key (colliding with native `background`) after an earlier color.
    install_declarative_package(
        root.path(),
        serde_json::json!({
            "name": "@example/dup-color",
            "apiVersion": 1,
            "version": "1.0.0",
            "contributes": {
                "colors": [
                    { "key": "dup.color.first", "description": "x", "defaults": { "dark": "#111111", "light": "#eeeeee" } },
                    { "key": "background", "description": "dup", "defaults": { "dark": "#000000", "light": "#ffffff" } }
                ]
            }
        }),
        &[],
    );
    install_extension(
        root.path(),
        "@example/dep-dup-color",
        &["@example/dup-color"],
        &[("main.js", blocked_main)],
    );

    // 3. Duplicate default icon (colliding with native `file`) after a valid color.
    install_declarative_package(
        root.path(),
        serde_json::json!({
            "name": "@example/dup-icon",
            "apiVersion": 1,
            "version": "1.0.0",
            "contributes": {
                "colors": [{ "key": "dup.icon.color", "description": "x", "defaults": { "dark": "#111111", "light": "#eeeeee" } }],
                "icons": { "file": { "lucide": "star" } }
            }
        }),
        &[],
    );
    install_extension(
        root.path(),
        "@example/dep-dup-icon",
        &["@example/dup-icon"],
        &[("main.js", blocked_main)],
    );

    // 4. Unknown Lucide glyph after a valid color and icon.
    install_declarative_package(
        root.path(),
        serde_json::json!({
            "name": "@example/bad-glyph",
            "apiVersion": 1,
            "version": "1.0.0",
            "contributes": {
                "colors": [{ "key": "bad.glyph.color", "description": "x", "defaults": { "dark": "#111111", "light": "#eeeeee" } }],
                "icons": {
                    "a.bad.glyph.first": { "lucide": "star" },
                    "z.bad.glyph": { "lucide": "no-such-lucide-glyph" }
                }
            }
        }),
        &[],
    );
    install_extension(
        root.path(),
        "@example/dep-bad-glyph",
        &["@example/bad-glyph"],
        &[("main.js", blocked_main)],
    );

    // 5. Undefined setting in language defaults after valid color, icon, and first language.
    install_declarative_package(
        root.path(),
        serde_json::json!({
            "name": "@example/bad-setting",
            "apiVersion": 1,
            "version": "1.0.0",
            "contributes": {
                "colors": [{ "key": "bad.setting.color", "description": "x", "defaults": { "dark": "#111111", "light": "#eeeeee" } }],
                "icons": { "bad.setting.icon": { "lucide": "star" } },
                "languages": [
                    {
                        "id": "ini",
                        "name": "INI",
                        "grammar": "ini",
                        "queries": { "highlights": "queries/empty.scm" }
                    },
                    {
                        "id": "rust",
                        "name": "Rust",
                        "grammar": "rust",
                        "queries": { "highlights": "queries/empty.scm" },
                        "settings": { "undefined.setting.key": true }
                    }
                ]
            }
        }),
        &[("queries/empty.scm", "")],
    );
    install_extension(
        root.path(),
        "@example/dep-bad-setting",
        &["@example/bad-setting"],
        &[("main.js", blocked_main)],
    );

    // 6. Hybrid package whose declarative contributions succeed, then `main.js` throws.
    install_declarative_package(
        root.path(),
        serde_json::json!({
            "name": "@example/bad-hybrid",
            "apiVersion": 1,
            "version": "1.0.0",
            "main": "main.js",
            "contributes": {
                "colors": [{ "key": "bad.hybrid.color", "description": "x", "defaults": { "dark": "#111111", "light": "#eeeeee" } }],
                "icons": { "bad.hybrid.icon": { "lucide": "star" } },
                "languages": [{
                    "id": "toml",
                    "name": "TOML",
                    "grammar": "toml",
                    "queries": { "highlights": "queries/empty.scm" }
                }]
            }
        }),
        &[
            ("queries/empty.scm", ""),
            (
                "main.js",
                r#"
                import { commands } from "knot";
                await commands.register("bad.hybrid.cmd", () => {});
                throw new Error("hybrid main threw");
                "#,
            ),
        ],
    );
    install_extension(
        root.path(),
        "@example/dep-bad-hybrid",
        &["@example/bad-hybrid"],
        &[("main.js", blocked_main)],
    );

    // 7. Independent valid code-free package loads despite neighbor failures.
    install_declarative_package(
        root.path(),
        serde_json::json!({
            "name": "@example/healthy",
            "apiVersion": 1,
            "version": "1.0.0",
            "contributes": {
                "colors": [{ "key": "healthy.color", "description": "x", "defaults": { "dark": "#228844", "light": "#228844" } }],
                "icons": { "healthy.icon": { "lucide": "box", "color": "healthy.color" } },
                "languages": [{
                    "id": "json",
                    "name": "JSON",
                    "grammar": "json",
                    "fileExtensions": ["json"],
                    "queries": { "highlights": "queries/empty.scm" }
                }]
            }
        }),
        &[("queries/empty.scm", "")],
    );

    install_globals(cx);
    let host = cx.update(super::super::super::extensions::host::install);
    host.update(cx, |host, cx| {
        host.start_installed_extensions(root.path().to_path_buf(), cx)
    });
    let report = wait_for_extension_report(&host, cx);

    let result = |name: &str| {
        report
            .report
            .entries
            .iter()
            .find(|entry| entry.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("missing report entry for {name}"))
            .result
            .clone()
    };

    for (failed, dependent, expected_cause) in [
        (
            "@example/bad-query",
            "@example/dep-bad-query",
            "invalid highlights query",
        ),
        (
            "@example/dup-color",
            "@example/dep-dup-color",
            "color background is already defined",
        ),
        (
            "@example/dup-icon",
            "@example/dep-dup-icon",
            "icon file already has a default icon",
        ),
        (
            "@example/bad-glyph",
            "@example/dep-bad-glyph",
            "unknown Lucide icon no-such-lucide-glyph",
        ),
        (
            "@example/bad-setting",
            "@example/dep-bad-setting",
            "undefined.setting.key",
        ),
        (
            "@example/bad-hybrid",
            "@example/dep-bad-hybrid",
            "hybrid main threw",
        ),
    ] {
        assert!(
            matches!(result(failed), LoadResult::Failed(ref cause) if cause.contains(expected_cause)),
            "{failed}: {:?}",
            result(failed)
        );
        assert!(
            matches!(result(dependent), LoadResult::Failed(ref cause) if cause.contains(failed) && !cause.contains("must not run")),
            "{dependent}: {:?}",
            result(dependent)
        );
    }
    assert_eq!(result("@example/healthy"), LoadResult::Loaded);

    // Every partial registration of the failed packages was rolled back.
    cx.update(|cx| {
        assert_eq!(host.read(cx).lifecycle_count(), 0);
        for icon in [
            "bad.query.icon",
            "a.bad.glyph.first",
            "z.bad.glyph",
            "bad.setting.icon",
            "bad.hybrid.icon",
        ] {
            assert_eq!(defined_icon(icon, cx), None, "leaked icon {icon}");
        }
        assert!(defined_icon("healthy.icon", cx).is_some());

        for language in ["rust", "ini", "toml"] {
            assert_eq!(
                crate::app::languages::get(language, cx),
                None,
                "leaked language {language}"
            );
        }
        assert!(crate::app::languages::get("json", cx).is_some());

        assert!(
            cx.global::<ApplicationProductCommands>()
                .0
                .read(cx)
                .catalog()
                .borrow()
                .resolve("bad.hybrid.cmd")
                .is_err()
        );

        let probe_owner = ExtensionKey::new(ExtensionId::new(9999), ExtensionLifecycleId::new(1));
        for color_key in [
            "bad.query.color",
            "dup.color.first",
            "dup.icon.color",
            "bad.glyph.color",
            "bad.setting.color",
            "bad.hybrid.color",
        ] {
            assert!(
                cx.default_global::<ApplicationThemes>()
                    .0
                    .define_color(
                        probe_owner,
                        ColorDefinition {
                            key: color_key.into(),
                            description: "probe".into(),
                            dark: ColorDefault::Key("text".into()),
                            light: ColorDefault::Key("text".into()),
                        },
                    )
                    .is_ok(),
                "leaked color {color_key}"
            );
        }
    });
}
