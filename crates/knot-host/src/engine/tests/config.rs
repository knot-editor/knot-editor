use super::*;

#[test]
fn personal_config_runtime_blocks_early_post_init_import() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(95);
    let graph = config_graph(
        &["pre-init.js", "post-init.js"],
        &[
            ("pre-init.js", "import './helper.js';"),
            ("helper.js", "import './post-init.js';"),
            ("post-init.js", "globalThis.startedEarly = true;"),
        ],
    );
    pool.load_personal_config(runtime, IsolateConfig::default(), graph)
        .unwrap();
    let error = pool
        .evaluate_personal_config_phase(runtime, ConfigPhase::PreInit)
        .unwrap()
        .wait()
        .unwrap_err();
    assert_eq!(error.kind(), RuntimeErrorKind::ModuleResolution);
    assert_eq!(error.source(), Some("file:///config/knot/helper.js"));
    assert_eq!(error.line(), Some(1));
    pool.unload(runtime).unwrap();
    pool.shutdown();
}

#[test]
fn personal_config_phase_errors_keep_their_source_and_can_be_unloaded() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    for (index, failing_phase) in [ConfigPhase::PreInit, ConfigPhase::PostInit]
        .into_iter()
        .enumerate()
    {
        let runtime = key(91 + index as u64);
        let graph = config_graph(
            &["pre-init.js", "post-init.js"],
            &[
                (
                    "pre-init.js",
                    if failing_phase == ConfigPhase::PreInit {
                        "\nthrow new Error('pre boom');"
                    } else {
                        "globalThis.ready = true;"
                    },
                ),
                ("post-init.js", "\nthrow new Error('post boom');"),
            ],
        );
        pool.load_personal_config(runtime, IsolateConfig::default(), graph)
            .unwrap();
        let pre = pool
            .evaluate_personal_config_phase(runtime, ConfigPhase::PreInit)
            .unwrap()
            .wait();
        let error = if failing_phase == ConfigPhase::PreInit {
            pre.unwrap_err()
        } else {
            pre.unwrap();
            pool.evaluate_personal_config_phase(runtime, ConfigPhase::PostInit)
                .unwrap()
                .wait()
                .unwrap_err()
        };
        assert_eq!(error.kind(), RuntimeErrorKind::Rejection);
        assert_eq!(error.line(), Some(2));
        assert_eq!(
            error.source(),
            Some(if failing_phase == ConfigPhase::PreInit {
                "file:///config/knot/pre-init.js"
            } else {
                "file:///config/knot/post-init.js"
            })
        );
        pool.unload(runtime).unwrap();
    }
    pool.shutdown();
}

#[test]
fn personal_config_imports_the_contract_of_a_package_added_after_validation() {
    let graph = config_graph(
        &["post-init.js"],
        &[(
            "post-init.js",
            "import { rows } from '@example/provider'; globalThis.contract = rows.name;",
        )],
    );
    validate_module_graph_entry(&graph, "post-init.js")
        .expect("a package import is checked once the package is known");

    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(97);
    pool.load_personal_config(runtime, IsolateConfig::default(), graph.clone())
        .unwrap();
    let error = pool
        .evaluate_personal_config_phase(runtime, ConfigPhase::PostInit)
        .unwrap()
        .wait()
        .unwrap_err();
    assert_eq!(error.kind(), RuntimeErrorKind::ModuleResolution);
    pool.unload(runtime).unwrap();

    let runtime = key(98);
    pool.load_personal_config(runtime, IsolateConfig::default(), graph.clone())
        .unwrap();
    let contract = "import { defineContract, s } from 'knot/contract';\n\
        export const rows = defineContract('rows', { list: s.fn(s.void(), s.void()) });";
    let dependency = ModuleGraph::dependency(
        "file:///config/knot/",
        "@example/provider",
        "file:///extensions/provider/",
        "main.js",
        "contract.js",
        &std::collections::BTreeMap::from([("contract.js".to_owned(), Arc::from(contract))]),
    )
    .unwrap();
    pool.add_personal_config_dependencies(runtime, vec![dependency])
        .unwrap();
    pool.evaluate_personal_config_phase(runtime, ConfigPhase::PostInit)
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        pool.execute(runtime, "verify.js", "contract")
            .unwrap()
            .wait()
            .unwrap()
            .value
            .as_ref(),
        "rows"
    );
    pool.unload(runtime).unwrap();
    pool.shutdown();
}

#[test]
fn personal_config_can_have_only_post_init() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(93);
    let graph = config_graph(
        &["post-init.js"],
        &[(
            "post-init.js",
            "await Promise.resolve(); globalThis.postOnly = true;",
        )],
    );
    pool.load_personal_config(runtime, IsolateConfig::default(), graph)
        .unwrap();
    assert!(
        pool.evaluate_personal_config_phase(runtime, ConfigPhase::PreInit)
            .is_err()
    );
    pool.evaluate_personal_config_phase(runtime, ConfigPhase::PostInit)
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        pool.execute(runtime, "verify.js", "postOnly")
            .unwrap()
            .wait()
            .unwrap()
            .value
            .as_ref(),
        "true"
    );
    pool.unload(runtime).unwrap();
    pool.shutdown();
}

#[test]
fn personal_config_phases_share_one_awaited_lifecycle() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let mut inbox = pool.take_event_inbox().unwrap();
    let runtime = key(90);
    let graph = config_graph(
        &["pre-init.js", "post-init.js"],
        &[
            (
                "counter.mjs",
                "export let count = 0; export function increment() { count++; }",
            ),
            (
                "pre-init.js",
                "import * as knot from 'knot'; const { commands } = knot; import { increment } from './counter.mjs'; globalThis.phaseOrder = ['pre']; increment(); await Promise.resolve(); globalThis.configCommand = await commands.register('knot.config.test', () => {});",
            ),
            (
                "post-init.js",
                "import { count, increment } from './counter.mjs'; if (count !== 1 || !globalThis.configCommand) throw new Error('lost pre-init state'); increment(); await Promise.resolve(); globalThis.phaseOrder.push('post');",
            ),
        ],
    );
    pool.load_personal_config(runtime, IsolateConfig::default(), graph)
        .unwrap();
    let pre = pool
        .evaluate_personal_config_phase(runtime, ConfigPhase::PreInit)
        .unwrap();
    let Some(EngineEvent::Request(request)) = inbox.receive_timeout(Duration::from_secs(1)) else {
        panic!("personal config registration request was not received");
    };
    assert_eq!(
        request.operation,
        operation::<operations::register_command>("knot.config.test".into())
    );
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: request.id,
        result: Ok(success::<operations::register_command>(
            CommandRegistrationId::new(100),
        )),
    })
    .unwrap();
    pre.wait().unwrap();
    let extension = key(94);
    pool.load_package(
        extension,
        IsolateConfig::default(),
        package_graph(
            "file:///extensions/%40example/during-config/",
            "main.js",
            &[("main.js", "globalThis.extensionStarted = true;")],
        ),
    )
    .unwrap()
    .wait()
    .unwrap();
    pool.evaluate_personal_config_phase(runtime, ConfigPhase::PostInit)
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        pool.execute(runtime, "verify.js", "phaseOrder.join(',')")
            .unwrap()
            .wait()
            .unwrap()
            .value
            .as_ref(),
        "pre,post"
    );
    pool.unload(runtime).unwrap();
    assert!(matches!(
        inbox.receive_timeout(Duration::from_secs(1)),
        Some(EngineEvent::LifecycleEnded { key: ended, reason: LifecycleEnd::Unloaded }) if ended == runtime
    ));
    assert!(
        pool.evaluate_personal_config_phase(runtime, ConfigPhase::PostInit)
            .is_err()
    );
    pool.unload(extension).unwrap();
    pool.shutdown();
}
