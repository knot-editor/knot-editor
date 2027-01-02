use super::startup::graph_for_package;
use super::*;
use crate::app::product::driver::install_host;
use crate::test_support::settle;
use gpui::TestAppContext;

/// Timers that never expire.
struct InertTimers;

impl TimerDriver for InertTimers {
    fn start(&self, _: std::time::Duration, _: Box<dyn FnOnce() + Send>) -> TimerGuard {
        TimerGuard::new(())
    }
}

#[gpui::test]
fn application_context_failures_have_distinct_results(cx: &mut TestAppContext) {
    use knot_protocol::{RequestContext, RequestId};
    cx.update(|cx| {
        let commands = cx.new(crate::app::commands::dispatch::ProductCommandDispatcher::new);
        cx.set_global(ApplicationProductCommands(commands));
        let host = install_host(cx);
        let key = ExtensionKey::new(ExtensionId::new(701), ExtensionLifecycleId::new(1));
        host.update(cx, |host, cx| {
            host.load(key).unwrap();
            let request = RequestContext {
                key,
                id: RequestId::new(1),
                invocation: None,
            };
            assert_eq!(
                host.contextual_buffer(&request, None, cx),
                Err(handlers::AccessError::ContextUnavailable)
            );
            assert_eq!(
                host.contextual_buffer(&request, Some(CommandInvocationId::new(1)), cx),
                Err(handlers::AccessError::InvalidTarget)
            );
        });
    });
}

#[test]
fn installed_graph_admission_checks_constructed_manifest_versions() {
    let mut manifest: crate::app::extensions::package::Manifest = serde_json::from_str(
        r#"{"name":"@example/tools","apiVersion":1,"version":"1.0.0","main":"main.js"}"#,
    )
    .unwrap();
    for version in [0, 2] {
        manifest.api_version = version;
        let package = InstalledPackage {
            directory: PathBuf::from("/fixtures/tools"),
            origin: crate::app::extensions::package::PackageOrigin::Installed,
            manifest: manifest.clone(),
            sources: BTreeMap::new(),
            contributions: Default::default(),
            assets: Default::default(),
        };
        let cause = graph_for_package(&package, &BTreeMap::new()).unwrap_err();
        assert!(
            cause.contains("apiVersion")
                && cause.contains("expected")
                && cause.contains(&format!("declared {version}")),
            "{cause}"
        );
    }
}

#[gpui::test]
fn nested_view_result_rejects_a_detached_captured_target(cx: &mut TestAppContext) {
    use knot_protocol::{CommandOutcome, CommandRegistrationId};

    cx.update(|cx| {
        let commands = cx.new(crate::app::commands::dispatch::ProductCommandDispatcher::new);
        cx.set_global(ApplicationProductCommands(commands));
        let host = install_host(cx);
        let root = CommandInvocationId::new(1);
        let child = CommandInvocationId::new(2);
        host.update(cx, |host, cx| {
            host.view_command_handlers.insert(
                child,
                (
                    CommandTarget {
                        registration: CommandRegistrationId::new(1),
                        owner: ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1)),
                    },
                    "copy".into(),
                ),
            );
            assert_eq!(
                host.validate_view_command_outcome(child, root, CommandOutcome::Completed, cx),
                CommandOutcome::InvalidTarget
            );
        });
    });
}

#[gpui::test]
fn removing_the_host_releases_its_pool(cx: &mut TestAppContext) {
    let pool = cx.update(|cx| {
        let commands = cx.new(crate::app::commands::dispatch::ProductCommandDispatcher::new);
        cx.set_global(ApplicationProductCommands(commands));
        install_host(cx);

        let host = cx.global::<ApplicationExtensionHost>()._host.clone();
        assert!(!host.read(cx).pool.activity().busy);
        let pool = Arc::downgrade(&host.read(cx).pool);

        drop(host);
        drop(cx.remove_global::<ApplicationExtensionHost>());
        pool
    });
    settle(cx);
    assert!(pool.upgrade().is_none());
}

#[gpui::test]
fn product_host_owns_reload_identity_and_foreground_teardown(cx: &mut TestAppContext) {
    use knot_protocol::{ExtensionId, ExtensionLifecycleId};

    let host = cx.update(|cx| {
        let commands = cx.new(crate::app::commands::dispatch::ProductCommandDispatcher::new);
        cx.set_global(ApplicationProductCommands(commands));
        install_host(cx)
    });
    let first = ExtensionKey::new(ExtensionId::new(7), ExtensionLifecycleId::new(1));
    let replacement = ExtensionKey::new(first.extension, ExtensionLifecycleId::new(2));
    let neighbor = ExtensionKey::new(ExtensionId::new(8), ExtensionLifecycleId::new(1));
    let pool = host.update(cx, |host, cx| {
        host.load(first).unwrap();
        host.load(neighbor).unwrap();
        assert_eq!(host.lifecycles.len(), 2);

        host.unload(first, cx).unwrap();
        assert!(!host.lifecycles.contains(&first));
        host.pool.clone()
    });
    crate::test_support::wait_until(cx, |_| pool.is_released(first));
    drop(pool);

    host.update(cx, |host, _| host.load(replacement).unwrap());
    settle(cx);
    host.update(cx, |host, _| {
        assert!(!host.lifecycles.contains(&first));
        assert!(host.lifecycles.contains(&replacement));
        assert!(host.lifecycles.contains(&neighbor));
    });

    drop(host);
    cx.update(|cx| drop(cx.remove_global::<ApplicationExtensionHost>()));
}

#[gpui::test]
fn unloading_cleans_up_at_once_and_disposes_the_isolate_in_the_background(cx: &mut TestAppContext) {
    let host = cx.update(|cx| {
        let commands = cx.new(crate::app::commands::dispatch::ProductCommandDispatcher::new);
        cx.set_global(ApplicationProductCommands(commands));
        install_host(cx)
    });
    let key = ExtensionKey::new(ExtensionId::new(7), ExtensionLifecycleId::new(1));
    let pool = host.update(cx, |host, cx| {
        host.load(key).unwrap();
        host.unload_lifecycle(key, cx);
        assert!(!host.lifecycles.contains(&key));
        assert!(!host.pool.is_released(key));
        host.pool.clone()
    });
    crate::test_support::wait_until(cx, |_| pool.is_released(key));
    drop(pool);

    drop(host);
    cx.update(|cx| drop(cx.remove_global::<ApplicationExtensionHost>()));
}

#[gpui::test]
fn diagnostic_client_loads_multiple_extensions_through_product_transport(cx: &mut TestAppContext) {
    let host = cx.update(|cx| {
        let commands = cx.new(crate::app::commands::dispatch::ProductCommandDispatcher::new);
        cx.set_global(ApplicationProductCommands(commands));
        let host = install_host(cx);
        host.update(cx, |host, cx| host.start_test_fixture("integration", cx));
        host
    });

    crate::test_support::wait_until(cx, |cx| {
        cx.update(|cx| {
            let host = host.read(cx);
            host.completion_providers().len() == 2
                && host.semantics.has_definition("@fixture/primary.outline")
        })
    });
    cx.update(|cx| {
        let host = host.read(cx);
        assert_eq!(host.lifecycles.len(), 2);
        assert_eq!(host.completion_providers().len(), 2);
        let definitions = host.semantics.definitions();
        assert_eq!(definitions.len(), 1);
        assert_eq!(definitions[0].id, "@fixture/primary.outline");
        let definitions = host
            .commands
            .definitions()
            .map(|definition| definition.name.to_string())
            .collect::<Vec<_>>();
        assert!(definitions.contains(&"knot.fixture.primary".to_owned()));
        assert!(definitions.contains(&"knot.fixture.secondary".to_owned()));
    });
    cx.update(|cx| {
        let first = ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1));
        let second = ExtensionKey::new(ExtensionId::new(2), ExtensionLifecycleId::new(1));
        host.update(cx, |host, cx| {
            host.unload(first, cx).unwrap();
            host.unload(second, cx).unwrap();
            assert!(host.completion_providers().is_empty());
            assert!(host.semantics.definitions().is_empty());
            assert!(
                !host
                    .commands
                    .definitions()
                    .any(|definition| { definition.name.as_ref().starts_with("knot.fixture.") })
            );
        });
        drop(cx.remove_global::<ApplicationExtensionHost>());
    });
    drop(host);
    settle(cx);
}

#[test]
fn failed_entry_rolls_back_the_existing_host_lifecycle() {
    use crate::app::extensions::package::{Manifest, PackageOrigin};

    let (pool, mut inbox) = ExtensionPool::new(PoolConfig::new(
        std::num::NonZeroUsize::MIN,
        Arc::new(InertTimers),
    ));
    let key = ExtensionKey::new(ExtensionId::new(1), ExtensionLifecycleId::new(1));
    let plan = DependencyPlan::new(crate::app::extensions::package::DiscoveryReport {
        packages: vec![InstalledPackage {
            directory: PathBuf::from("@test/a"),
            origin: PackageOrigin::Installed,
            manifest: Manifest {
                api_version: 1,
                name: "@test/a".into(),
                version: "1.0.0".into(),
                main: Some("main.js".into()),
                contract: None,
                requires: Vec::new(),
                optional: Vec::new(),
                entitlements: Vec::new(),
                contributes: Default::default(),
                display_name: None,
                description: None,
                author: None,
                website: None,
                license: None,
            },
            sources: BTreeMap::new(),
            contributions: Default::default(),
            assets: Default::default(),
        }],
        diagnostics: Vec::new(),
    });
    let graph = ModuleGraph::new(
        "file:///extensions/%40test/a/",
        "main.js",
        BTreeMap::from([(
            "main.js".into(),
            Arc::from("throw new Error('startup failed');"),
        )]),
    )
    .unwrap();
    let owner = pool.clone();
    let report = pollster::block_on(plan.execute(move |_| {
        let runner = owner.clone();
        let rollback = owner.clone();
        let graph = graph.clone();
        StartupAttempt::new(
            async move {
                runner
                    .load_package(key, ExtensionConfig::default(), graph)
                    .map_err(|error| error.to_string())?
                    .await
                    .map_err(|error| error.to_string())?;
                Ok(())
            },
            move || {
                let _ = rollback.unload(key);
            },
        )
    }));
    assert!(
        matches!(&report.entries[0].result, LoadResult::Failed(cause) if cause.contains("startup failed"))
    );
    assert!(
        matches!(pollster::block_on(inbox.receive()), Some(ExtensionEvent::LifecycleEnded {
        key: ended,
        reason: ExtensionExit::Unloaded,
    }) if ended == key)
    );
    assert!(!pool.activity().busy);
    assert!(pool.unload(key).is_err());
}
