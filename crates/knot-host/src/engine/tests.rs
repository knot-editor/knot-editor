use super::*;
use crate::scheduler::TEST_WAIT;
use crate::{
    lifecycle::ExtensionState,
    module_graph::{ConfigPhase, ModuleGraph},
};
use knot_protocol::ExtensionLifecycleId;
use knot_protocol::declarations::HostArguments;
use knot_protocol::{BufferChange, BufferHandle, BufferSubscriptionId, ExtensionId};
use std::{
    collections::HashSet,
    pin::pin,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use std::{num::NonZeroUsize, sync::mpsc, thread::ThreadId};

fn key(extension: u64) -> ExtensionKey {
    ExtensionKey::new(ExtensionId::new(extension), ExtensionLifecycleId::new(1))
}

fn package_graph(root: &str, entry: &str, files: &[(&str, &str)]) -> ModuleGraph {
    ModuleGraph::new(
        root,
        entry,
        files
            .iter()
            .map(|(path, source)| ((*path).into(), Arc::from(*source)))
            .collect(),
    )
    .unwrap()
}

fn config_graph(entries: &[&str], files: &[(&str, &str)]) -> ModuleGraph {
    ModuleGraph::with_entries(
        "file:///config/knot/",
        entries,
        files
            .iter()
            .map(|(path, source)| ((*path).into(), Arc::from(*source)))
            .collect(),
    )
    .unwrap()
}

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
fn package_modules_support_local_imports_and_top_level_await() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(50);
    let graph = package_graph(
        "file:///extensions/%40example/tools/",
        "dist/main.js",
        &[
            (
                "dist/main.js",
                "import * as knot from 'knot'; const { editor } = knot; import { value } from './helper.js'; import { suffix } from '../suffix.mjs'; await Promise.resolve(); globalThis.packageValue = value + suffix + ':' + typeof editor.activeBuffer;",
            ),
            ("dist/helper.js", "export const value = 'ready';"),
            ("suffix.mjs", "export const suffix = '!';"),
        ],
    );
    pool.load_package(runtime, IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        &*pool
            .execute(runtime, "verify.js", "packageValue")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "ready!:function"
    );
    let changed = pool
        .execute_fixture_module(
            runtime,
            "file:///extensions/%40example/tools/other.js",
            "export {};",
        )
        .unwrap()
        .wait()
        .unwrap_err();
    assert!(changed.message().contains("cannot change after load"));
    pool.unload(runtime).unwrap();
    pool.shutdown();
}

#[test]
fn package_module_sources_are_isolated_per_lifecycle() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let first = key(51);
    let second = key(52);
    for (runtime, root, value) in [
        (first, "file:///extensions/%40example/first/", "first"),
        (second, "file:///extensions/%40example/second/", "second"),
    ] {
        let graph = package_graph(
            root,
            "main.js",
            &[
                (
                    "main.js",
                    "import { value } from './shared.js'; globalThis.packageValue = value;",
                ),
                (
                    "shared.js",
                    if value == "first" {
                        "export const value = 'first';"
                    } else {
                        "export const value = 'second';"
                    },
                ),
            ],
        );
        pool.load_package(runtime, IsolateConfig::default(), graph)
            .unwrap()
            .wait()
            .unwrap();
    }
    assert_eq!(
        &*pool
            .execute(first, "check.js", "packageValue")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "first"
    );
    assert_eq!(
        &*pool
            .execute(second, "check.js", "packageValue")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "second"
    );
    pool.unload(first).unwrap();
    pool.unload(second).unwrap();
    pool.shutdown();
}

#[test]
fn package_module_imports_stay_within_the_supplied_graph() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    for (index, (source, expected)) in [
        ("import 'bare-package';", "must be relative"),
        ("import '../other/secret.js';", "escapes package"),
        (
            "import 'file:///extensions/%40example/other/secret.js';",
            "must be relative",
        ),
        ("import './missing.js';", "package module not found"),
        ("import 'knot:bootstrap';", "not importable"),
        ("import 'knot:bootstrap/values';", "must be relative"),
        (
            "import './bootstrap/values.js';",
            "package module not found",
        ),
        ("import 'knot:editor';", "must be relative"),
    ]
    .into_iter()
    .enumerate()
    {
        let runtime = key(60 + index as u64);
        let graph = package_graph(
            "file:///extensions/%40example/tools/",
            "main.js",
            &[("main.js", source)],
        );
        let failure = pool
            .load_package(runtime, IsolateConfig::default(), graph)
            .unwrap()
            .wait()
            .unwrap_err();
        assert_eq!(failure.kind(), RuntimeErrorKind::ModuleResolution);
        assert!(failure.message().contains(expected), "{failure}");
        assert_eq!(
            failure.source(),
            Some("file:///extensions/%40example/tools/main.js")
        );
        assert_eq!(failure.line(), Some(1));
        assert!(failure.column().is_some());
        pool.unload(runtime).unwrap();
    }
    pool.shutdown();
}

#[test]
fn package_modules_import_the_contract_builder() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let graph = package_graph(
        "file:///extensions/%40example/tools/",
        "main.js",
        &[
            (
                "main.js",
                r#"
                    import { rows } from "./contract.js";
                    import * as knot from "knot";
                    if ("s" in knot || "defineContract" in knot) throw new Error("knot exports the builder");
                    if (JSON.stringify(rows.methods) !== '{"files":{"kind":"fn","argument":{"kind":"string"},"result":{"kind":"array","items":{"kind":"int"}}}}') {
                      throw new Error(JSON.stringify(rows.methods));
                    }
                "#,
            ),
            (
                "contract.js",
                r#"
                    import { defineContract, s } from "knot/contract";
                    export const rows = defineContract("rows", { files: s.fn(s.string(), s.array(s.int())) });
                "#,
            ),
        ],
    );
    pool.load_package(key(302), IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap();
    pool.shutdown();
}

const PROVIDER_ROOT: &str = "file:///extensions/%40example/provider/";
const CONSUMER_ROOT: &str = "file:///extensions/%40example/consumer/";

/// A consumer graph whose package requires `@example/provider`, which has
/// `files` and the contract module `contract.js`.
fn consumer_graph(main: &str, provider: &[(&str, &str)]) -> ModuleGraph {
    let files = provider
        .iter()
        .map(|(path, source)| ((*path).into(), Arc::from(*source)))
        .collect();
    package_graph(CONSUMER_ROOT, "main.js", &[("main.js", main)])
        .owned_by("@example/consumer", None)
        .unwrap()
        .with_dependency(
            "@example/provider",
            PROVIDER_ROOT,
            "main.js",
            "contract.js",
            &files,
        )
        .unwrap()
}

const GREETER: &str = r#"
    import { defineContract, s } from "knot/contract";
    import { name } from "./name.js";
    export const greeter = defineContract(name, { greet: s.fn(s.string(), s.string()) });
"#;

#[test]
fn a_required_package_is_imported_as_its_contract_module_without_its_main() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let graph = consumer_graph(
        r#"
            import { greeter } from "@example/provider";
            if (greeter.name !== "greeter" || typeof greeter.serve !== "function"
                || typeof greeter.client !== "function") {
              throw new Error("unexpected contract");
            }
            if (globalThis.providerMainRan) throw new Error("the provider's main ran");
        "#,
        &[
            ("main.js", "globalThis.providerMainRan = true;"),
            ("contract.js", GREETER),
            ("name.js", "export const name = 'greeter';"),
        ],
    );
    pool.load_package(key(310), IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap();
    pool.shutdown();
}

#[test]
fn contracts_are_qualified_by_the_package_whose_module_defines_them() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    // The consumer's own definition of the same name is a different contract;
    // a second one under the provider's identity is a duplicate.
    let graph = consumer_graph(
        r#"
            import { defineContract, s } from "knot/contract";
            import { greeter, again } from "@example/provider";
            defineContract("greeter", { greet: s.fn(s.string(), s.string()) });
        "#,
        &[
            ("main.js", ""),
            (
                "contract.js",
                r#"
                    import { defineContract, s } from "knot/contract";
                    export const greeter = defineContract("greeter", { greet: s.fn(s.void(), s.void()) });
                    export const again = defineContract("greeter", { greet: s.fn(s.void(), s.void()) });
                "#,
            ),
        ],
    );
    let failure = pool
        .load_package(key(311), IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap_err();
    assert!(
        failure
            .message()
            .contains("contract greeter is defined twice in @example/provider"),
        "{failure}"
    );
    pool.shutdown();
}

#[test]
fn only_required_packages_are_importable() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    for (index, import) in ["@example/other", "@example/consumer"]
        .into_iter()
        .enumerate()
    {
        let graph = consumer_graph(
            &format!("import {{ greeter }} from {import:?};"),
            &[
                ("main.js", ""),
                ("contract.js", GREETER),
                ("name.js", "export const name = 'greeter';"),
            ],
        );
        let failure = pool
            .load_package(key(320 + index as u64), IsolateConfig::default(), graph)
            .unwrap()
            .wait()
            .unwrap_err();
        assert_eq!(failure.kind(), RuntimeErrorKind::ModuleResolution);
        assert!(
            failure.message().contains("or a required package"),
            "{failure}"
        );
        assert_eq!(
            failure.source(),
            Some("file:///extensions/%40example/consumer/main.js")
        );
    }
    pool.shutdown();
}

#[test]
fn importing_a_required_package_without_a_contract_says_so() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let graph = package_graph(
        CONSUMER_ROOT,
        "main.js",
        &[("main.js", "import { greeter } from \"@example/plain\";")],
    )
    .owned_by("@example/consumer", None)
    .unwrap()
    .with_contractless_dependency("@example/plain");
    let failure = pool
        .load_package(key(330), IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap_err();
    assert_eq!(failure.kind(), RuntimeErrorKind::ModuleResolution);
    assert!(
        failure
            .message()
            .contains("@example/plain publishes no contract module"),
        "{failure}"
    );
    pool.shutdown();
}

#[test]
fn a_static_import_of_an_absent_optional_package_points_to_import() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let graph = package_graph(
        CONSUMER_ROOT,
        "main.js",
        &[("main.js", "import { greeter } from \"@example/absent\";")],
    )
    .owned_by("@example/consumer", None)
    .unwrap()
    .with_absent_optional_dependency("@example/absent");
    let failure = pool
        .load_package(key(329), IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap_err();
    assert_eq!(failure.kind(), RuntimeErrorKind::ModuleResolution);
    assert!(
        failure
            .message()
            .contains("@example/absent is reached with await import("),
        "{failure}"
    );
    pool.shutdown();
}

/// A consumer graph whose package has `@example/provider`, with `provider`
/// files and the contract module `contract.js`, as an installed optional
/// dependency, and `@example/absent` as one that is not installed.
fn optional_consumer_graph(own: &[(&str, &str)], provider: &[(&str, &str)]) -> ModuleGraph {
    let files = provider
        .iter()
        .map(|(path, source)| ((*path).into(), Arc::from(*source)))
        .collect();
    package_graph(CONSUMER_ROOT, "main.js", own)
        .owned_by("@example/consumer", None)
        .unwrap()
        .with_optional_dependency(
            "@example/provider",
            PROVIDER_ROOT,
            "main.js",
            "contract.js",
            &files,
        )
        .unwrap()
        .with_absent_optional_dependency("@example/absent")
}

const GREETER_PROVIDER: &[(&str, &str)] = &[
    ("main.js", "globalThis.providerMainRan = true;"),
    ("contract.js", GREETER),
    ("name.js", "export const name = 'greeter';"),
];

#[test]
fn import_resolves_an_installed_optional_dependency_to_its_contract_module() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let graph = optional_consumer_graph(
        &[
            ("main.js", "import './nested/check.js';"),
            (
                "nested/check.js",
                r#"
                    const dynamic = await import("@example/provider");
                    const { greeter } = dynamic;
                    if ((await import("@example/provider")) !== dynamic) throw new Error("a second namespace");
                    if (typeof greeter.client !== "function") throw new Error("unexpected contract");
                    if (globalThis.providerMainRan) throw new Error("the provider's main ran");
                "#,
            ),
        ],
        GREETER_PROVIDER,
    );
    pool.load_package(key(350), IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap();
    pool.shutdown();
}

#[test]
fn a_static_import_of_an_installed_optional_package_points_to_import() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let graph = optional_consumer_graph(
        &[("main.js", "import { greeter } from \"@example/provider\";")],
        GREETER_PROVIDER,
    );
    let failure = pool
        .load_package(key(352), IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap_err();
    assert_eq!(failure.kind(), RuntimeErrorKind::ModuleResolution);
    assert!(failure.message().contains("await import("), "{failure}");
    pool.shutdown();
}

#[test]
fn import_rejects_absent_optional_dependencies_and_other_specifiers() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let graph = optional_consumer_graph(
        &[
            (
                "main.js",
                r#"
                    const reason = async (specifier) => {
                      try {
                        await import(specifier);
                      } catch (error) {
                        return `${error.code}: ${error.message}`;
                      }
                      throw new Error(`import(${specifier}) resolved`);
                    };
                    const expect = async (specifier, text) => {
                      const message = await reason(specifier);
                      if (!message.includes(text)) throw new Error(`${specifier}: ${message}`);
                    };
                    await expect("@example/absent", "PackageNotInstalled: optional package @example/absent is not installed");
                    const only = "import() is available only for a package's optional dependencies";
                    await expect("@example/required", only);
                    await expect("@example/other", only);
                    await expect("./other.js", only);
                    await expect("knot", only);
                "#,
            ),
            ("other.js", "export {};"),
        ],
        GREETER_PROVIDER,
    )
    .with_dependency(
        "@example/required",
        "file:///extensions/%40example/required/",
        "main.js",
        "contract.js",
        &std::collections::BTreeMap::from([
            ("main.js".into(), Arc::from("")),
            ("contract.js".into(), Arc::from("export {};")),
        ]),
    )
    .unwrap();
    pool.load_package(key(351), IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap();
    pool.shutdown();
}

#[test]
fn import_rejects_with_the_error_a_contract_module_throws() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let graph = optional_consumer_graph(
        &[(
            "main.js",
            r#"
                try {
                  await import("@example/provider");
                  throw new Error("import resolved");
                } catch (error) {
                  if (error.message !== "contract boom") throw error;
                }
            "#,
        )],
        &[
            ("main.js", ""),
            ("contract.js", "throw new Error('contract boom');"),
        ],
    );
    pool.load_package(key(353), IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap();
    pool.shutdown();
}

#[test]
fn a_dependencys_modules_cannot_import_the_consumers_optional_dependencies() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let graph = optional_consumer_graph(
        &[(
            "main.js",
            r#"
                const { attempt } = await import("@example/provider");
                const message = await attempt;
                if (!message.includes("available only for a package's optional dependencies")) {
                  throw new Error(message);
                }
            "#,
        )],
        &[
            ("main.js", ""),
            (
                "contract.js",
                r#"export const attempt = import("@example/provider").then(() => "resolved", (error) => error.message);"#,
            ),
        ],
    );
    pool.load_package(key(354), IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap();
    pool.shutdown();
}

#[test]
fn a_failed_import_leaves_no_partial_module_graph() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    // Without rollback, the second import would find the half-compiled
    // contract module and fail to link instead.
    let graph = optional_consumer_graph(
        &[(
            "main.js",
            r#"
                for (let attempt = 0; attempt < 2; attempt++) {
                  try {
                    await import("@example/provider");
                    throw new Error("import resolved");
                  } catch (error) {
                    if (!String(error.message).includes("may import only knot/contract")) throw error;
                  }
                }
            "#,
        )],
        &[
            ("main.js", ""),
            ("contract.js", "import './name.js'; export {};"),
            ("name.js", "import 'knot';"),
        ],
    );
    pool.load_package(key(352), IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap();
    pool.shutdown();
}

#[test]
fn a_contract_graph_imports_only_the_builder_and_its_own_modules() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    for (index, (helper, expected)) in [
        ("import 'knot';", "may import only knot/contract"),
        (
            "import './main.js';",
            "cannot import its package's main module",
        ),
        (
            "import '@example/consumer';",
            "may import only knot/contract",
        ),
        ("import '../consumer/main.js';", "escapes package"),
        ("import 'knot:bootstrap';", "not importable"),
    ]
    .into_iter()
    .enumerate()
    {
        let graph = consumer_graph(
            "import { greeter } from '@example/provider';",
            &[
                ("main.js", ""),
                ("contract.js", GREETER),
                ("name.js", helper),
            ],
        );
        let failure = pool
            .load_package(key(330 + index as u64), IsolateConfig::default(), graph)
            .unwrap()
            .wait()
            .unwrap_err();
        assert_eq!(
            failure.kind(),
            RuntimeErrorKind::ModuleResolution,
            "{helper}"
        );
        assert!(failure.message().contains(expected), "{helper}: {failure}");
        assert_eq!(
            failure.source(),
            Some("file:///extensions/%40example/provider/name.js")
        );
    }
    pool.shutdown();
}

#[test]
fn a_packages_own_contract_graph_is_checked_even_when_main_does_not_import_it() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let graph = package_graph(
        PROVIDER_ROOT,
        "main.js",
        &[
            ("main.js", "import { commands } from 'knot'; void commands;"),
            ("contract.js", "import { commands } from 'knot'; export {};"),
        ],
    )
    .owned_by("@example/provider", Some("contract.js"))
    .unwrap();
    let failure = pool
        .load_package(key(340), IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap_err();
    assert!(
        failure.message().contains("may import only knot/contract"),
        "{failure}"
    );
    assert_eq!(
        failure.source(),
        Some("file:///extensions/%40example/provider/contract.js")
    );
    pool.shutdown();
}

#[test]
fn package_module_errors_report_generated_locations_and_dynamic_import_rejection() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let root = "file:///extensions/%40example/tools/";
    let runtime = key(70);
    let graph = package_graph(
        root,
        "main.js",
        &[
            ("main.js", "import './bad.js';"),
            ("bad.js", "export const = 1;"),
        ],
    );
    let syntax = pool
        .load_package(runtime, IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap_err();
    assert_eq!(syntax.kind(), RuntimeErrorKind::Compilation);
    assert_eq!(
        syntax.source(),
        Some("file:///extensions/%40example/tools/bad.js")
    );
    assert_eq!(syntax.line(), Some(1));
    assert!(syntax.column().is_some());
    pool.unload(runtime).unwrap();

    let runtime = key(71);
    let graph = package_graph(
        root,
        "main.js",
        &[("main.js", "\nthrow new Error('package boom');")],
    );
    let thrown = pool
        .load_package(runtime, IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap_err();
    assert_eq!(thrown.kind(), RuntimeErrorKind::Rejection);
    assert_eq!(
        thrown.source(),
        Some("file:///extensions/%40example/tools/main.js")
    );
    assert_eq!(thrown.line(), Some(2));
    assert!(thrown.column().is_some());
    pool.unload(runtime).unwrap();

    let runtime = key(72);
    let graph = package_graph(
        root,
        "main.js",
        &[
            ("main.js", "await import('./other.js');"),
            ("other.js", "export {};"),
        ],
    );
    let dynamic = pool
        .load_package(runtime, IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap_err();
    assert!(
        dynamic
            .message()
            .contains("import() is available only for a package's optional dependencies"),
        "{dynamic}"
    );
    pool.unload(runtime).unwrap();

    let runtime = key(73);
    let graph = package_graph(
        root,
        "main.js",
        &[
            ("main.js", "import './child.js';"),
            ("child.js", "\nthrow new Error('child boom');"),
        ],
    );
    let child = pool
        .load_package(runtime, IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap_err();
    assert_eq!(
        child.source(),
        Some("file:///extensions/%40example/tools/child.js")
    );
    assert_eq!(child.line(), Some(2));
    assert!(child.column().is_some());
    pool.unload(runtime).unwrap();
    pool.shutdown();
}

#[test]
fn failed_package_entry_can_be_rolled_back_and_pending_entry_unloaded() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let mut inbox = pool.take_event_inbox().unwrap();
    let root = "file:///extensions/%40example/tools/";
    let runtime = key(80);
    let graph = package_graph(
        root,
        "main.js",
        &[("main.js", "throw new Error('failed entry');")],
    );
    let failed = pool
        .load_package(runtime, IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap_err();
    assert!(failed.message().contains("failed entry"));
    pool.unload(runtime).unwrap();
    assert!(
        matches!(inbox.receive_timeout(Duration::from_secs(2)), Some(EngineEvent::LifecycleEnded {
        key: ended,
        reason: LifecycleEnd::Unloaded,
    }) if ended == runtime)
    );

    let runtime = key(81);
    let graph = package_graph(
        root,
        "main.js",
        &[("main.js", "await new Promise(() => {});")],
    );
    let pending = pool
        .load_package(runtime, IsolateConfig::default(), graph)
        .unwrap();
    wait_for_state(&pool, runtime, ExtensionState::AwaitingHostWork);
    pool.unload(runtime).unwrap();
    assert_eq!(
        pending.wait().unwrap_err().kind(),
        RuntimeErrorKind::Cancelled
    );
    assert!(
        matches!(inbox.receive_timeout(Duration::from_secs(2)), Some(EngineEvent::LifecycleEnded {
        key: ended,
        reason: LifecycleEnd::Unloaded,
    }) if ended == runtime)
    );
    pool.shutdown();
}

fn wait_for_state(pool: &RuntimePool, key: ExtensionKey, expected: ExtensionState) {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let state = pool.scheduler_handle.state(key).unwrap();
        if state == expected {
            return;
        }
        assert!(Instant::now() < deadline, "state remained {state:?}");
        std::thread::yield_now();
    }
}

#[test]
fn native_numeric_decoder_rejects_coercion_and_precision_loss() {
    let capsule = RuntimeCapsule::new(key(200), IsolateConfig::default()).unwrap();
    let data = capsule.data.lock();
    let data = data.as_ref().unwrap();
    let mut locker = data.isolate.lock();
    let scope = pin!(v8::HandleScope::new(&mut *locker));
    let mut scope = scope.init();
    let context = v8::Local::new(&scope, &data.context);
    let scope = &mut v8::ContextScope::new(&mut scope, context);
    let values = [
        v8::String::new(scope, "1").unwrap().into(),
        v8::Boolean::new(scope, true).into(),
        v8::null(scope).into(),
        v8::undefined(scope).into(),
    ];
    for value in values {
        assert!(matches!(
            value_u64(scope, value, "coordinate"),
            Err(BoundaryError::Type(_))
        ));
    }
    for number in [
        -1.0,
        0.5,
        f64::NAN,
        f64::INFINITY,
        MAX_JS_INTEGER as f64 + 1.0,
    ] {
        let value = v8::Number::new(scope, number);
        assert!(matches!(
            value_u64(scope, value.into(), "coordinate"),
            Err(BoundaryError::Range(_))
        ));
    }
    let maximum = v8::Number::new(scope, MAX_JS_INTEGER as f64);
    assert_eq!(
        value_u64(scope, maximum.into(), "coordinate").unwrap(),
        MAX_JS_INTEGER
    );
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
struct ProbeRow {
    label: String,
    column: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
struct ProbeArguments {
    title: String,
    #[argument(default)]
    rows: Vec<ProbeRow>,
    #[argument(default)]
    env: std::collections::BTreeMap<String, Option<String>>,
    #[argument(default)]
    wrap_lines: bool,
}

#[knot_protocol::declarations::host_operation("probeArguments")]
async fn probe_arguments(_: (), _: ProbeArguments) -> Result<(), TransportError> {
    Ok(())
}

/// Runs `script` where `request` is the native request function, and returns
/// the text it leaves in `globalThis.result` once its promises have settled.
/// `decoded` takes the same arguments and returns the decoded ones as text.
fn probe(script: &str) -> String {
    fn decoded<'s, 'i>(
        scope: &mut v8::PinnedRef<'s, v8::HandleScope<'i>>,
        arguments: v8::FunctionCallbackArguments<'s>,
        mut result: v8::ReturnValue,
    ) {
        let (request, _) = parse_host_operation(scope, &arguments).unwrap();
        let text = format!("{:?}", request.arguments::<probe_arguments>().unwrap());
        result.set(v8::String::new(scope, &text).unwrap().into());
    }

    let capsule = RuntimeCapsule::new(key(201), IsolateConfig::default()).unwrap();
    let data = capsule.data.lock();
    let data = data.as_ref().unwrap();
    let mut locker = data.isolate.lock();
    let scope = pin!(v8::HandleScope::new(&mut *locker));
    let mut scope = scope.init();
    let context = v8::Local::new(&scope, &data.context);
    let scope = &mut v8::ContextScope::new(&mut scope, context);
    let global = context.global(scope);
    let request = v8::Function::new(scope, host_request_callback).unwrap();
    let decoded = v8::Function::new(scope, decoded).unwrap();
    let encode_answer = v8::Function::new(scope, encode_answer_callback).unwrap();
    for (name, function) in [
        ("request", request),
        ("decoded", decoded),
        ("encodeAnswer", encode_answer),
    ] {
        let name = v8::String::new(scope, name).unwrap();
        global.set(scope, name.into(), function.into()).unwrap();
    }
    let source = v8::String::new(scope, script).unwrap();
    let script = v8::Script::compile(scope, source, None).unwrap();
    script.run(scope).expect("the probe script runs");
    scope.perform_microtask_checkpoint();
    let name = v8::String::new(scope, "result").unwrap();
    let result = global.get(scope, name.into()).unwrap();
    result.to_rust_string_lossy(scope)
}

/// The error a probe request with these arguments rejects with.
fn probe_error(arguments: &str) -> String {
    probe(&format!(
        "(async () => request(null, 'probeArguments', {arguments}))()
           .catch(error => {{ globalThis.result = `${{error.name}}: ${{error.message}}`; }});"
    ))
}

#[test]
fn named_arguments_decode_into_their_struct() {
    assert_eq!(
        probe(
            "globalThis.result = decoded(null, 'probeArguments', {
               title: 'T', rows: [{ label: 'a', column: 3 }, { label: 'b', column: null }],
               env: { SET: 'x', UNSET: null }, wrapLines: true });"
        ),
        format!(
            "{:?}",
            ProbeArguments {
                title: "T".into(),
                rows: vec![
                    ProbeRow {
                        label: "a".into(),
                        column: Some(3),
                    },
                    ProbeRow {
                        label: "b".into(),
                        column: None,
                    },
                ],
                env: [
                    ("SET".to_owned(), Some("x".to_owned())),
                    ("UNSET".to_owned(), None),
                ]
                .into(),
                wrap_lines: true,
            }
        )
    );
}

#[test]
fn a_field_left_out_or_null_has_its_default() {
    let expected = format!(
        "{:?}",
        ProbeArguments {
            title: "T".into(),
            rows: Vec::new(),
            env: Default::default(),
            wrap_lines: false,
        }
    );
    for fields in [
        "title: 'T'",
        "title: 'T', rows: undefined, env: null, wrapLines: undefined",
    ] {
        assert_eq!(
            probe(&format!(
                "globalThis.result = decoded(null, 'probeArguments', {{ {fields} }});"
            )),
            expected
        );
    }
}

#[test]
fn a_bad_named_argument_rejects_with_its_path() {
    for (arguments, expected) in [
        ("undefined", "TypeError: arguments must be an object"),
        ("[]", "TypeError: arguments must be an object"),
        ("{}", "TypeError: title is required"),
        ("{ title: 1 }", "TypeError: title must be text"),
        ("{ title: null }", "TypeError: title must be text"),
        (
            "{ title: 'T', titel: 'T' }",
            "TypeError: titel is not a field of this operation",
        ),
        (
            "{ title: 'T', rows: {} }",
            "TypeError: rows must be an array",
        ),
        (
            "{ title: 'T', rows: [{ label: 'a' }, 7] }",
            "TypeError: rows[1] must be an object",
        ),
        (
            "{ title: 'T', rows: [{ label: 'a' }, { label: 7 }] }",
            "TypeError: rows[1].label must be text",
        ),
        (
            "{ title: 'T', rows: [{ label: 'a', column: '1' }] }",
            "TypeError: rows[0].column must be a number",
        ),
        (
            "{ title: 'T', rows: [{ label: 'a', column: -1 }] }",
            "RangeError: rows[0].column must be a nonnegative safe integer",
        ),
        (
            "{ title: 'T', rows: [{ label: 'a', column: 2 ** 53 }] }",
            "RangeError: rows[0].column must be a nonnegative safe integer",
        ),
        (
            "{ title: 'T', env: { PATH: undefined } }",
            "TypeError: env.PATH must be text",
        ),
    ] {
        assert_eq!(probe_error(arguments), expected, "{arguments}");
    }
}

#[test]
fn nested_values_ignore_unknown_fields_and_never_convert() {
    assert_eq!(
        probe(
            "let calls = 0;
             const hook = () => { calls++; return 'hooked'; };
             const hooks = { toJSON: hook, toString: hook, valueOf: hook };
             const text = decoded(null, 'probeArguments',
               { title: 'T', rows: [{ label: 'a', extra: 1, ...hooks }] });
             globalThis.result = `${text.includes('\"a\"')} ${calls}`;"
        ),
        "true 0"
    );
    assert_eq!(
        probe_error("{ title: { toString: () => 'T' } }"),
        "TypeError: title must be text"
    );
}

/// What `encodeAnswer` returns for a callback's `value`, or the error it throws.
fn probe_answer(kind: &str, value: &str) -> String {
    probe(&format!(
        "try {{ globalThis.result = encodeAnswer('{kind}', {value}); }}
         catch (error) {{ globalThis.result = `${{error.name}}: ${{error.message}}`; }}"
    ))
}

#[test]
fn an_answer_is_checked_and_returned_as_json_text() {
    let text = probe_answer(
        "pickerAnswer",
        "{ rows: [{ id: 'a', label: 'A', icon: { file: 'a.rs' }, command: 'demo.run',
             labelMatches: [[0, 1]] }], sections: null, footer: 'F', tab: 't', more: true }",
    );
    let answer: knot_protocol::PickerAnswer = serde_json::from_str(&text).unwrap();
    assert_eq!(answer.rows[0].label_matches, Some(vec![[0, 1]]));
    let item = &answer.rows[0].item;
    assert_eq!(
        item.icon,
        Some(knot_protocol::IconRef::File {
            file: "a.rs".into()
        })
    );
    assert_eq!(item.command.as_deref(), Some("demo.run"));
    assert_eq!(
        (answer.footer.as_deref(), answer.tab.as_deref(), answer.more),
        (Some("F"), Some("t"), true)
    );
}

#[test]
fn a_bad_answer_throws_with_its_path() {
    for (kind, value, expected) in [
        ("pickerAnswer", "{}", "TypeError: rows is required"),
        (
            "pickerAnswer",
            "{ rows: [{ id: 'a', label: 'A' }, { id: 'b', label: 7 }] }",
            "TypeError: rows[1].label must be text",
        ),
        (
            "pickerAnswer",
            "{ rows: [{ id: 'a', label: 'A', selected: 1 }] }",
            "TypeError: rows[0].selected must be a boolean",
        ),
        (
            "pickerAnswer",
            "{ rows: [{ id: 'a', label: 'A', icon: {} }] }",
            "TypeError: rows[0].icon must be a name, { file } or { folder }",
        ),
        (
            "pickerAnswer",
            "{ rows: [{ id: 'a', label: 'A', labelMatches: [[0, 1], [2]] }] }",
            "TypeError: rows[0].labelMatches[1] must be a pair",
        ),
        (
            "pickerAnswer",
            "{ rows: [{ id: 'a', label: 'A', opens: true }] }",
            "TypeError: rows[0].opens requires the picker's onOpen",
        ),
        (
            "pickerLevel",
            "{ title: 'T', tabs: [{ id: 'a', label: 'A' }, { id: 'a', label: 'B' }] }",
            "TypeError: tabs[1].id must be unique",
        ),
        (
            "fieldFeedback",
            "{ items: [{ label: 'a', get value() { throw new SyntaxError('mine'); } }] }",
            "SyntaxError: mine",
        ),
    ] {
        assert_eq!(probe_answer(kind, value), expected, "{value}");
    }
}

#[test]
fn a_getter_is_read_once_and_what_it_throws_reaches_the_caller() {
    assert_eq!(
        probe(
            "let reads = 0;
             const row = { get label() { reads++; return 'a'; } };
             decoded(null, 'probeArguments', { title: 'T', rows: [row] });
             globalThis.result = reads;"
        ),
        "1"
    );
    assert_eq!(
        probe_error("{ title: 'T', rows: [{ get label() { throw new SyntaxError('mine'); } }] }"),
        "SyntaxError: mine"
    );
}

#[test]
fn console_methods_accept_any_value_without_failing() {
    let capsule = RuntimeCapsule::new(key(200), IsolateConfig::default()).unwrap();
    let report = capsule
        .execute(
            "console.js",
            r#"
        const cycle = {};
        cycle.self = cycle;
        ["debug", "log", "info", "warn", "error"].every((level) =>
            console[level]("text", 1, { a: [1] }, new Error("boom"), cycle, undefined) === undefined)
    "#,
        )
        .unwrap();
    assert_eq!(&*report.value, "true");
}

#[test]
fn console_methods_are_logged_with_level_target_and_package() {
    #[derive(Clone, Default)]
    struct Captured(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Captured {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let captured = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer({
            let captured = captured.clone();
            move || captured.clone()
        })
        .with_ansi(false)
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        let capsule =
            RuntimeCapsule::new(key(202), IsolateConfig::named("@scope/pkg", "Package")).unwrap();
        capsule
            .execute(
                "levels.js",
                r#"console.warn("careful"); console.log("fine"); console.error("bad");"#,
            )
            .unwrap();
    });
    let text = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(
        text.contains(r#"WARN knot::extension: console.warn: careful package="@scope/pkg""#),
        "{text}"
    );
    assert!(
        text.contains("INFO knot::extension: console.log: fine"),
        "{text}"
    );
    assert!(
        text.contains("ERROR knot::extension: console.error: bad"),
        "{text}"
    );
}

#[test]
fn native_dispatch_callbacks_are_not_available_to_extension_code() {
    let capsule = RuntimeCapsule::new(key(201), IsolateConfig::default()).unwrap();
    let report = capsule
        .execute(
            "private-dispatch.js",
            r#"
        ["__knotNativeBindings", "__knotDispatchBufferChange", "__knotInvokeCommand",
         "__knotCancelCommand", "__knotRequestTreeChildren",
         "__knotCallProvider", "__knotCancelProvider", "__knotSurfaceCallback"]
            .every((name) => !Object.hasOwn(globalThis, name))
    "#,
        )
        .unwrap();
    assert_eq!(&*report.value, "true");
}

#[test]
fn process_initialization_is_idempotent() {
    initialize();
    initialize();
}

#[test]
fn capsule_preserves_globals_and_drains_microtasks() {
    let capsule = RuntimeCapsule::new(key(1), IsolateConfig::default()).unwrap();
    capsule
        .execute(
            "first.js",
            "globalThis.count = 41; Promise.resolve().then(() => count++);",
        )
        .unwrap();
    let report = capsule.execute("second.js", "count").unwrap();
    assert_eq!(&*report.value, "42");
}

#[test]
fn scheduled_fixture_modules_resolve_static_imports_and_preserve_state() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();

    pool.execute_fixture_module(
        runtime,
        "file:///fixtures/counter.js",
        "export let count = 0; export function increment() { count++; }",
    )
    .unwrap()
    .wait()
    .unwrap();
    pool.execute_fixture_module(
        runtime,
        "file:///fixtures/first.js",
        r#"
            import { count, increment } from "./counter.js";
            increment();
            globalThis.firstModuleCount = count;
        "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    pool.execute_fixture_module(
        runtime,
        "file:///fixtures/second.js",
        r#"
            import { count, increment } from "./counter.js";
            increment();
            globalThis.secondModuleCount = count;
        "#,
    )
    .unwrap()
    .wait()
    .unwrap();

    assert_eq!(
        &*pool
            .execute(
                runtime,
                "verify.js",
                "`${firstModuleCount}:${secondModuleCount}`"
            )
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "1:2"
    );
    pool.shutdown();
}

#[test]
fn stale_lifecycle_cannot_dispatch_a_buffer_change() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let stale = key(48);
    pool.load(stale, IsolateConfig::default()).unwrap();
    pool.unload(stale).unwrap();
    let replacement = ExtensionKey::new(stale.extension, ExtensionLifecycleId::new(2));
    pool.load(replacement, IsolateConfig::default()).unwrap();
    assert!(matches!(
        pool.dispatch_buffer_change(
            stale,
            BufferSubscriptionId::new(1),
            BufferChange {
                buffer: BufferHandle::new(1),
                before_revision: 0,
                revision: 1,
                edits: vec![],
            },
        ),
        Err(RuntimePoolError::Scheduler(
            SchedulerError::StaleLifecycle { .. }
        ))
    ));
    pool.shutdown();
}

#[test]
fn fixture_module_failures_are_scoped_and_classified() {
    let capsule = RuntimeCapsule::new(key(1), IsolateConfig::default()).unwrap();

    let invalid = capsule.execute_fixture_module("not a URL", "").unwrap_err();
    assert_eq!(invalid.kind(), RuntimeErrorKind::InvalidModuleSpecifier);

    let invalid_import = capsule
        .execute_fixture_module(
            "file:///fixtures/invalid-import.js",
            "import 'bare-specifier';",
        )
        .unwrap_err();
    assert_eq!(invalid_import.kind(), RuntimeErrorKind::ModuleResolution);
    assert!(
        invalid_import
            .message()
            .contains("invalid fixture module specifier")
    );

    let missing = capsule
        .execute_fixture_module(
            "file:///fixtures/missing-import.js",
            "import './missing.js';",
        )
        .unwrap_err();
    assert_eq!(missing.kind(), RuntimeErrorKind::ModuleResolution);
    assert!(missing.message().contains("fixture module not found"));

    let private = capsule
        .execute_fixture_module(
            "file:///fixtures/private-import.js",
            "import { activeBuffer } from 'knot:bootstrap'; void activeBuffer;",
        )
        .unwrap_err();
    assert_eq!(private.kind(), RuntimeErrorKind::ModuleResolution);
    assert!(private.message().contains("not importable by extensions"));

    let removed = capsule
        .execute_fixture_module(
            "file:///fixtures/removed-import.js",
            "import 'knot:editor';",
        )
        .unwrap_err();
    assert_eq!(removed.kind(), RuntimeErrorKind::ModuleResolution);
    assert!(removed.message().contains("module not found"));

    let syntax = capsule
        .execute_fixture_module("file:///fixtures/syntax.js", "export const = 1;")
        .unwrap_err();
    assert_eq!(syntax.kind(), RuntimeErrorKind::Compilation);
    assert_eq!(syntax.source(), Some("file:///fixtures/syntax.js"));

    let thrown = capsule
        .execute_fixture_module(
            "file:///fixtures/thrown.js",
            "throw new Error('expected module throw');",
        )
        .unwrap_err();
    assert_eq!(thrown.kind(), RuntimeErrorKind::Rejection);
    assert!(thrown.message().contains("expected module throw"));

    let rejected = capsule
        .execute_fixture_module(
            "file:///fixtures/rejected.js",
            "await Promise.reject(new Error('expected module rejection'));",
        )
        .unwrap_err();
    assert_eq!(rejected.kind(), RuntimeErrorKind::Rejection);
    assert!(rejected.message().contains("expected module rejection"));

    assert_eq!(
        &*capsule.execute("recover.js", "6 * 7").unwrap().value,
        "42"
    );
}

#[test]
fn exceptions_and_rejections_are_scoped_to_a_turn() {
    let capsule = RuntimeCapsule::new(key(1), IsolateConfig::default()).unwrap();
    let compilation = capsule.execute("syntax.js", "const =").unwrap_err();
    assert_eq!(compilation.kind(), RuntimeErrorKind::Compilation);
    assert_eq!(compilation.source(), Some("syntax.js"));

    let thrown = capsule
        .execute(
            "throw.js",
            "globalThis.afterThrow = 0; Promise.resolve().then(() => afterThrow = 1); throw new Error('expected throw')",
        )
        .unwrap_err();
    assert_eq!(thrown.kind(), RuntimeErrorKind::Exception);
    assert!(thrown.message().contains("expected throw"));
    assert_eq!(thrown.source(), Some("throw.js"));
    assert_eq!(thrown.line(), Some(1));
    assert_eq!(thrown.column(), Some(74));
    assert!(
        thrown
            .stack()
            .is_some_and(|stack| stack.contains("throw.js"))
    );
    assert_eq!(
        &*capsule
            .execute("after-throw.js", "afterThrow")
            .unwrap()
            .value,
        "1"
    );

    let rejected = capsule
        .execute(
            "reject.js",
            "Promise.reject(new Error('expected rejection one')); Promise.reject(new Error('expected rejection two'))",
        )
        .unwrap_err();
    assert_eq!(rejected.kind(), RuntimeErrorKind::Rejection);
    assert!(rejected.message().contains("expected rejection one"));
    assert!(rejected.message().contains("expected rejection two"));
    assert_eq!(rejected.source(), Some("reject.js"));
    assert_eq!(rejected.line(), Some(1));

    assert_eq!(
        &*capsule.execute("recover.js", "6 * 7").unwrap().value,
        "42"
    );
}

#[test]
fn external_utf16_storage_is_retained_until_isolate_disposal() {
    let text: Arc<[u16]> = "héllo".encode_utf16().collect::<Vec<_>>().into();
    let weak = Arc::downgrade(&text);
    let first = RuntimeCapsule::new(key(1), IsolateConfig::default()).unwrap();
    let second = RuntimeCapsule::new(key(2), IsolateConfig::default()).unwrap();
    first
        .hold_external_utf16("held", Arc::clone(&text))
        .unwrap();
    second
        .hold_external_utf16("held", Arc::clone(&text))
        .unwrap();
    drop(text);
    assert_eq!(weak.strong_count(), 2);
    assert_eq!(&*first.execute("read.js", "held").unwrap().value, "héllo");
    first.dispose();
    assert_eq!(weak.strong_count(), 1);
    second.dispose();
    assert!(weak.upgrade().is_none());
}

#[test]
fn pooled_capsule_moves_between_workers_and_retains_state() {
    enum Work {
        Execute {
            capsule: Arc<RuntimeCapsule>,
            source: &'static str,
            result: mpsc::Sender<ExecutionReport>,
        },
        Block {
            started: mpsc::Sender<ThreadId>,
            release: mpsc::Receiver<()>,
        },
    }

    initialize();
    let pool = SchedulerPool::new(
        PoolConfig::with_manual_timers(NonZeroUsize::new(2).unwrap()),
        |turn: Turn<Work>| match turn.work {
            Work::Execute {
                capsule,
                source,
                result,
            } => {
                result
                    .send(capsule.execute("movement.js", source).unwrap())
                    .unwrap();
                TurnOutcome::Completed {
                    settled: turn.root.into_iter().collect(),
                }
            }
            Work::Block { started, release } => {
                started.send(std::thread::current().id()).unwrap();
                release.recv_timeout(TEST_WAIT).unwrap();
                TurnOutcome::Completed {
                    settled: turn.root.into_iter().collect(),
                }
            }
        },
    );
    let handle = pool.handle();
    let capsule = Arc::new(RuntimeCapsule::new(key(1), IsolateConfig::default()).unwrap());
    for admitted in [key(1), key(2), key(3)] {
        handle.admit(admitted).unwrap();
        handle.finish_loading(admitted, Ok(())).unwrap();
    }

    let (first_sender, first_result) = mpsc::channel();
    let (_, first_completion) = handle
        .enqueue_root(
            key(1),
            Work::Execute {
                capsule: Arc::clone(&capsule),
                source: "globalThis.count = 1; count",
                result: first_sender,
            },
        )
        .unwrap();
    let first_worker = first_result.recv_timeout(TEST_WAIT).unwrap().worker;
    assert_eq!(
        first_completion.recv_timeout(TEST_WAIT).unwrap(),
        CompletionOutcome::Completed
    );

    let blockers: Vec<_> = [key(2), key(3)]
        .into_iter()
        .map(|key| {
            let (started_sender, started) = mpsc::channel();
            let (release, release_receiver) = mpsc::channel();
            let (_, completion) = handle
                .enqueue_root(
                    key,
                    Work::Block {
                        started: started_sender,
                        release: release_receiver,
                    },
                )
                .unwrap();
            (started, release, completion)
        })
        .collect();
    let blocker_workers: Vec<_> = blockers
        .iter()
        .map(|(started, _, _)| started.recv_timeout(TEST_WAIT).unwrap())
        .collect();
    assert_eq!(
        blocker_workers
            .iter()
            .copied()
            .collect::<HashSet<_>>()
            .len(),
        2
    );
    let free_index = blocker_workers
        .iter()
        .position(|worker| *worker != first_worker)
        .unwrap();
    blockers[free_index].1.send(()).unwrap();
    assert_eq!(
        blockers[free_index].2.recv_timeout(TEST_WAIT).unwrap(),
        CompletionOutcome::Completed
    );

    let (second_sender, second_result) = mpsc::channel();
    let (_, second_completion) = handle
        .enqueue_root(
            key(1),
            Work::Execute {
                capsule: Arc::clone(&capsule),
                source: "++count",
                result: second_sender,
            },
        )
        .unwrap();
    let second = second_result.recv_timeout(TEST_WAIT).unwrap();
    assert_ne!(second.worker, first_worker);
    assert_eq!(&*second.value, "2");
    assert_eq!(
        second_completion.recv_timeout(TEST_WAIT).unwrap(),
        CompletionOutcome::Completed
    );

    blockers[1 - free_index].1.send(()).unwrap();
    assert_eq!(
        blockers[1 - free_index].2.recv_timeout(TEST_WAIT).unwrap(),
        CompletionOutcome::Completed
    );
    pool.shutdown();
}

#[test]
fn movement_stress_alternates_workers_before_disposal() {
    type Command = Option<(&'static str, mpsc::Sender<ExecutionReport>)>;

    let capsule = Arc::new(RuntimeCapsule::new(key(1), IsolateConfig::default()).unwrap());
    capsule.execute("init.js", "globalThis.count = 0").unwrap();
    let mut workers = Vec::new();
    for index in 0..2 {
        let (sender, receiver) = mpsc::channel::<Command>();
        let capsule = Arc::clone(&capsule);
        let worker = std::thread::Builder::new()
            .name(format!("knot-movement-stress-{index}"))
            .spawn(move || {
                while let Some((source, result)) = receiver.recv_timeout(TEST_WAIT).unwrap() {
                    result
                        .send(capsule.execute("movement-stress.js", source).unwrap())
                        .unwrap();
                }
            })
            .unwrap();
        workers.push((sender, worker));
    }

    let mut worker_ids = HashSet::new();
    for index in 0..500 {
        let (result_sender, result) = mpsc::channel();
        workers[index % 2]
            .0
            .send(Some(("++count", result_sender)))
            .unwrap();
        worker_ids.insert(result.recv_timeout(TEST_WAIT).unwrap().worker);
    }
    assert_eq!(worker_ids.len(), 2);
    assert_eq!(
        &*capsule.execute("result.js", "count").unwrap().value,
        "500"
    );
    for (sender, worker) in workers {
        sender.send(None).unwrap();
        worker.join().unwrap();
    }
    capsule.dispose();
    assert_eq!(
        capsule.execute("disposed.js", "count").unwrap_err().kind(),
        RuntimeErrorKind::Disposed
    );
}

#[test]
fn independent_isolates_execute_javascript_concurrently() {
    let pool = RuntimePool::new(PoolConfig::with_manual_timers(
        NonZeroUsize::new(2).unwrap(),
    ));
    let first = key(1);
    let second = key(2);
    pool.load(first, IsolateConfig::default()).unwrap();
    pool.load(second, IsolateConfig::default()).unwrap();
    let barrier = Arc::new(TestGate::default());
    pool.capsule(first)
        .unwrap()
        .install_test_barrier(Arc::clone(&barrier));
    pool.capsule(second)
        .unwrap()
        .install_test_barrier(Arc::clone(&barrier));

    let first_execution = pool
        .execute(first, "first.js", "__knotTestBarrier(); 1")
        .unwrap();
    let second_execution = pool
        .execute(second, "second.js", "__knotTestBarrier(); 2")
        .unwrap();
    let first_report = first_execution.wait().unwrap();
    let second_report = second_execution.wait().unwrap();
    assert_ne!(first_report.worker, second_report.worker);
    assert_eq!((&*first_report.value, &*second_report.value), ("1", "2"));
    assert!(!barrier.timed_out.load(Ordering::Acquire));
    pool.shutdown();
}

#[test]
fn command_arguments_reject_non_json_values_before_dispatch() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(58);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    pool.execute_fixture_module(
        runtime,
        "file:///fixtures/invalid-command-arguments.js",
        r#"
            import * as knot from "knot"; const { commands } = knot;
            const cyclic = {};
            cyclic.self = cyclic;
            for (const value of [NaN, () => {}, cyclic]) {
              let rejected = false;
              try {
                await commands.invoke("knot.fixture.missing", value);
              } catch (error) {
                rejected = error instanceof TypeError;
              }
              if (!rejected) throw new Error("invalid command arguments were accepted");
            }
        "#,
    )
    .unwrap()
    .wait()
    .unwrap();
    assert!(
        pool.receive_request_timeout(Duration::from_millis(20))
            .is_none()
    );
    pool.shutdown();
}

#[test]
fn forced_termination_is_fatal_and_does_not_poison_a_neighbor() {
    let pool = RuntimePool::new(PoolConfig::with_manual_timers(
        NonZeroUsize::new(2).unwrap(),
    ));
    let runaway = key(1);
    let neighbor = key(2);
    pool.load(runaway, IsolateConfig::default()).unwrap();
    pool.load(neighbor, IsolateConfig::default()).unwrap();
    let (entered_sender, entered) = mpsc::channel();
    pool.capsule(runaway)
        .unwrap()
        .install_test_entered_signal(entered_sender);
    let retained: Arc<[u16]> = "worker-owned".encode_utf16().collect::<Vec<_>>().into();
    let retained_weak = Arc::downgrade(&retained);
    pool.capsule(runaway)
        .unwrap()
        .hold_external_utf16("held", retained)
        .unwrap();
    let termination = pool.termination_handle(runaway).unwrap();
    let execution = pool
        .execute(
            runaway,
            "runaway.js",
            "__knotTestEntered(); while (true) {}",
        )
        .unwrap();
    entered.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(termination.terminate());
    let error = execution.wait().unwrap_err();
    assert_eq!(error.kind(), RuntimeErrorKind::Terminated);
    assert!(retained_weak.upgrade().is_none());
    assert_eq!(
        &*pool
            .execute(neighbor, "neighbor.js", "6 * 7")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "42"
    );
    assert!(pool.execute(runaway, "late.js", "1").is_err());
    pool.shutdown();
}

#[test]
fn unload_terminates_running_javascript_before_disposal() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let (entered_sender, entered) = mpsc::channel();
    pool.capsule(runtime)
        .unwrap()
        .install_test_entered_signal(entered_sender);
    let execution = pool
        .execute(
            runtime,
            "runaway.js",
            "__knotTestEntered(); while (true) {}",
        )
        .unwrap();
    let queued = pool.execute(runtime, "queued.js", "1").unwrap();
    entered.recv_timeout(Duration::from_secs(1)).unwrap();
    let started = Instant::now();
    pool.unload(runtime).unwrap();
    assert!(started.elapsed() < Duration::from_secs(1));
    let error = execution.wait().unwrap_err();
    assert_eq!(error.kind(), RuntimeErrorKind::Terminated);
    assert_eq!(
        queued.wait().unwrap_err().kind(),
        RuntimeErrorKind::Cancelled
    );
    assert!(pool.execute(runtime, "late.js", "1").is_err());
    pool.shutdown();
}

#[test]
fn unload_releases_external_state_before_returning() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let text: Arc<[u16]> = "retained".encode_utf16().collect::<Vec<_>>().into();
    let weak = Arc::downgrade(&text);
    pool.capsule(runtime)
        .unwrap()
        .hold_external_utf16("held", Arc::clone(&text))
        .unwrap();
    drop(text);
    assert_eq!(weak.strong_count(), 1);
    pool.unload(runtime).unwrap();
    assert!(weak.upgrade().is_none());
    pool.shutdown();
}

#[test]
fn stale_unload_cannot_dispose_a_replacement_lifecycle() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let old = key(1);
    let replacement = ExtensionKey::new(old.extension, ExtensionLifecycleId::new(2));
    pool.load(old, IsolateConfig::default()).unwrap();
    pool.unload(old).unwrap();
    pool.load(replacement, IsolateConfig::default()).unwrap();

    assert!(matches!(
        pool.unload(old),
        Err(RuntimePoolError::Scheduler(
            SchedulerError::StaleLifecycle { .. }
        ))
    ));
    assert_eq!(
        &*pool
            .execute(replacement, "replacement.js", "6 * 7")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "42"
    );
    pool.shutdown();
}

fn used_heap(pool: &RuntimePool, runtime: ExtensionKey) -> usize {
    pool.heap_usage()
        .into_iter()
        .find(|(key, _)| *key == runtime)
        .and_then(|(_, usage)| usage)
        .expect("an idle isolate reports its heap")
        .used
}

#[test]
fn startup_garbage_is_released_once_the_package_settles() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    let graph = package_graph(
        "file:///extensions/%40example/burst/",
        "main.js",
        &[(
            "main.js",
            "{ const a = []; for (let i = 0; i < 100000; i++) a.push({ i, s: 'x' + i }); } await Promise.resolve(); globalThis.kept = 'kept';",
        )],
    );
    pool.load_package(runtime, IsolateConfig::default(), graph)
        .unwrap()
        .wait()
        .unwrap();
    // The burst allocates about 9 MiB that no turn would otherwise collect.
    assert!(used_heap(&pool, runtime) < 2 * 1024 * 1024);
    assert_eq!(
        &*pool
            .execute(runtime, "kept.js", "kept")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "kept"
    );
    pool.shutdown();
}

#[test]
fn a_long_allocating_turn_runs_normally_and_its_garbage_is_released() {
    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(1);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    let report = pool
        .execute(
            runtime,
            "long.js",
            "const start = Date.now(); let rounds = 0;
             while (Date.now() - start < 150) {
               const a = []; for (let i = 0; i < 20000; i++) a.push({ i, s: 'x' + i });
               rounds++;
             }
             globalThis.rounds = rounds; rounds > 0 ? 'done' : 'none'",
        )
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(&*report.value, "done");
    assert!(used_heap(&pool, runtime) < 2 * 1024 * 1024);
    assert_eq!(
        &*pool
            .execute(runtime, "rounds.js", "rounds > 0")
            .unwrap()
            .wait()
            .unwrap()
            .value,
        "true"
    );
    pool.shutdown();
}

fn timer_pool() -> (RuntimePool, crate::timers::ManualTimers, ExtensionKey) {
    let timers = crate::timers::ManualTimers::new();
    let pool = RuntimePool::new(PoolConfig::new(NonZeroUsize::MIN, Arc::new(timers.clone())));
    let runtime = key(300);
    pool.load(runtime, IsolateConfig::default()).unwrap();
    pool.execute(runtime, "file:///timers/log.js", "globalThis.log = [];")
        .unwrap()
        .wait()
        .unwrap();
    (pool, timers, runtime)
}

/// Runs `source` as a root queued after every expiry delivered so far.
fn run(pool: &RuntimePool, runtime: ExtensionKey, source: &str) -> String {
    pool.execute(runtime, "file:///timers/run.js", source)
        .unwrap()
        .wait()
        .unwrap()
        .value
        .to_string()
}

fn take_log(pool: &RuntimePool, runtime: ExtensionKey) -> String {
    run(pool, runtime, "log.splice(0).join(' ')")
}

#[test]
fn timers_fire_in_deadline_order_with_node_delay_coercion() {
    let (pool, timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "function note(label) { log.push(label); }
         setTimeout(note, 20, 'late');
         setTimeout(note, 10, 'first');
         setTimeout(note, 10, 'second');
         setTimeout(note, -5, 'negative');
         setTimeout(note, 2 ** 31, 'huge');
         setTimeout(note, 'soon', 'nan');
         globalThis.self = setTimeout(function () { log.push(this === self); }, 1);",
    );
    assert_eq!(take_log(&pool, runtime), "");
    timers.advance(Duration::from_millis(1));
    assert_eq!(take_log(&pool, runtime), "negative huge nan true");
    timers.advance(Duration::from_millis(9));
    assert_eq!(take_log(&pool, runtime), "first second");
    timers.advance(Duration::from_millis(10));
    assert_eq!(take_log(&pool, runtime), "late");
    pool.shutdown();
}

#[test]
fn an_invocation_awaiting_its_own_timer_does_not_block_the_isolate() {
    let (pool, timers, runtime) = timer_pool();
    let parked = pool
        .execute(
            runtime,
            "file:///timers/parked.js",
            "(async () => { await new Promise((resolve) => setTimeout(resolve, 10)); log.push('woke'); return 'done'; })()",
        )
        .unwrap();
    // Other work runs while the invocation waits for its timer.
    assert_eq!(run(&pool, runtime, "log.push('meanwhile'); 1"), "1");
    timers.advance(Duration::from_millis(10));
    assert_eq!(&*parked.wait().unwrap().value, "done");
    assert_eq!(take_log(&pool, runtime), "meanwhile woke");
    pool.shutdown();
}

#[test]
fn a_package_awaiting_its_own_timer_at_top_level_lets_other_work_run() {
    let timers = crate::timers::ManualTimers::new();
    let pool = RuntimePool::new(PoolConfig::new(NonZeroUsize::MIN, Arc::new(timers.clone())));
    let runtime = key(301);
    let graph = package_graph(
        "file:///extensions/%40example/waits/",
        "main.js",
        &[(
            "main.js",
            "globalThis.log = ['started']; await new Promise((resolve) => setTimeout(resolve, 10)); log.push('loaded');",
        )],
    );
    let loading = pool
        .load_package(runtime, IsolateConfig::default(), graph)
        .unwrap();
    // Other work runs while the evaluation waits for its timer.
    assert_eq!(run(&pool, runtime, "log.push('meanwhile'); 1"), "1");
    timers.advance(Duration::from_millis(10));
    loading.wait().unwrap();
    assert_eq!(take_log(&pool, runtime), "started meanwhile loaded");
    pool.shutdown();
}

#[test]
fn a_rejecting_timer_callback_leaves_the_isolate_and_parked_invocations_running() {
    let (pool, timers, runtime) = timer_pool();
    let parked = pool
        .execute(
            runtime,
            "file:///timers/parked.js",
            "(async () => { await new Promise((resolve) => setTimeout(resolve, 20)); return 'still here'; })()",
        )
        .unwrap();
    run(
        &pool,
        runtime,
        "setTimeout(async () => { throw new Error('timer failure'); }, 10);",
    );
    timers.advance(Duration::from_millis(10));
    assert_eq!(run(&pool, runtime, "'alive'"), "alive");
    timers.advance(Duration::from_millis(10));
    assert_eq!(&*parked.wait().unwrap().value, "still here");
    pool.shutdown();
}

#[test]
fn unloading_cancels_every_outstanding_invocation() {
    let (pool, _timers, runtime) = timer_pool();
    let source = "(async () => { await new Promise((resolve) => setTimeout(resolve, 1000)); })()";
    let first = pool
        .execute(runtime, "file:///timers/first.js", source)
        .unwrap();
    let second = pool
        .execute(runtime, "file:///timers/second.js", source)
        .unwrap();
    assert_eq!(run(&pool, runtime, "1"), "1");
    pool.unload(runtime).unwrap();
    for execution in [first, second] {
        assert_eq!(
            execution.wait().unwrap_err().kind(),
            RuntimeErrorKind::Cancelled
        );
    }
    pool.shutdown();
}

#[test]
fn termination_fails_every_outstanding_invocation_with_its_cause() {
    let (pool, _timers, runtime) = timer_pool();
    let source = "(async () => { await new Promise((resolve) => setTimeout(resolve, 1000)); })()";
    let first = pool
        .execute(runtime, "file:///timers/first.js", source)
        .unwrap();
    let second = pool
        .execute(runtime, "file:///timers/second.js", source)
        .unwrap();
    assert_eq!(run(&pool, runtime, "1"), "1");
    assert!(pool.termination_handle(runtime).unwrap().terminate());
    for execution in [first, second] {
        assert_eq!(
            execution.wait().unwrap_err().kind(),
            RuntimeErrorKind::Terminated
        );
    }
    pool.shutdown();
}

#[test]
fn refresh_restarts_the_delay_and_reactivates_a_fired_timeout() {
    let (pool, timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "globalThis.timeout = setTimeout(() => log.push('fired'), 10);",
    );
    timers.advance(Duration::from_millis(6));
    run(&pool, runtime, "timeout.refresh() === timeout");
    timers.advance(Duration::from_millis(6));
    assert_eq!(take_log(&pool, runtime), "");
    timers.advance(Duration::from_millis(4));
    assert_eq!(take_log(&pool, runtime), "fired");

    run(&pool, runtime, "timeout.refresh();");
    timers.advance(Duration::from_millis(10));
    assert_eq!(take_log(&pool, runtime), "fired");

    run(&pool, runtime, "clearTimeout(timeout); timeout.refresh();");
    timers.advance(Duration::from_millis(10));
    assert_eq!(take_log(&pool, runtime), "");
    assert_eq!(timers.pending(), 0);
    pool.shutdown();
}

#[test]
fn numeric_ids_clear_timeouts_and_intervals_interchangeably() {
    let (pool, timers, runtime) = timer_pool();
    assert_eq!(
        run(
            &pool,
            runtime,
            "var a = setTimeout(() => log.push('a'), 1);
             var b = setInterval(() => log.push('b'), 1);
             var c = setTimeout(() => log.push('c'), 1);
             clearInterval(+a);
             clearTimeout(String(+b));
             c.close();
             typeof +a === 'number' && +a !== +b && a.hasRef() && !a.unref().hasRef()",
        ),
        "true"
    );
    timers.advance(Duration::from_millis(1));
    assert_eq!(take_log(&pool, runtime), "");
    assert_eq!(timers.pending(), 0);
    pool.shutdown();
}

#[test]
fn intervals_wait_again_after_their_callback_so_ticks_never_stack() {
    let (pool, timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "var ticks = 0;
         globalThis.interval = setInterval(() => {
           log.push(++ticks);
           if (ticks === 3) clearInterval(interval);
         }, 10);",
    );
    timers.advance(Duration::from_millis(35));
    assert_eq!(take_log(&pool, runtime), "1");
    timers.advance(Duration::from_millis(9));
    assert_eq!(take_log(&pool, runtime), "");
    timers.advance(Duration::from_millis(1));
    assert_eq!(take_log(&pool, runtime), "2");
    timers.advance(Duration::from_millis(10));
    assert_eq!(take_log(&pool, runtime), "3");
    assert_eq!(timers.pending(), 0);
    pool.shutdown();
}

#[test]
fn a_callback_clears_a_timer_whose_expiry_is_already_queued() {
    let (pool, timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "setTimeout(() => { log.push('first'); clearTimeout(second); }, 5);
         var second = setTimeout(() => log.push('second'), 5);",
    );
    timers.advance(Duration::from_millis(5));
    assert_eq!(take_log(&pool, runtime), "first");
    pool.shutdown();
}

#[test]
fn immediates_run_as_later_roots_without_time_passing() {
    let (pool, _timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "setImmediate((a, b) => log.push(a + b), 'im', 'mediate');
         var cancelled = setImmediate(() => log.push('cancelled'));
         clearTimeout(cancelled);
         clearImmediate(cancelled);
         log.push('sync');",
    );
    assert_eq!(take_log(&pool, runtime), "sync immediate");
    pool.shutdown();
}

#[test]
fn timer_failures_are_isolated_from_later_callbacks() {
    let (pool, timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "setTimeout(() => { throw new Error('sync boom'); }, 1);
         setTimeout(async () => { await null; throw new Error('async boom'); }, 1);
         setTimeout(() => log.push('survived'), 1);",
    );
    timers.advance(Duration::from_millis(1));
    assert_eq!(take_log(&pool, runtime), "survived");
    assert_eq!(
        run(
            &pool,
            runtime,
            "try { setTimeout(42); } catch (error) { error instanceof TypeError && error.code }"
        ),
        "ERR_INVALID_ARG_TYPE"
    );
    pool.shutdown();
}

#[test]
fn unloading_cancels_every_timer() {
    let (pool, timers, runtime) = timer_pool();
    run(
        &pool,
        runtime,
        "setTimeout(() => {}, 10); setInterval(() => {}, 10);",
    );
    assert_eq!(timers.pending(), 2);
    pool.unload(runtime).unwrap();
    assert_eq!(timers.pending(), 0);
    timers.advance(Duration::from_millis(10));
    pool.shutdown();
}

#[test]
fn a_failing_callback_is_logged_with_package_task_position_and_stack() {
    #[derive(Clone, Default)]
    struct Captured(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Captured {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let captured = Captured::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer({
            let captured = captured.clone();
            move || captured.clone()
        })
        .with_ansi(false)
        .finish();
    // Pool workers run on their own threads, so the subscriber is global; no
    // other test installs one.
    tracing::subscriber::set_global_default(subscriber).unwrap();
    {
        let timers = crate::timers::ManualTimers::new();
        let pool = RuntimePool::new(PoolConfig::new(NonZeroUsize::MIN, Arc::new(timers.clone())));
        let runtime = key(301);
        pool.load(
            runtime,
            IsolateConfig::named("@scope/failing", "Failing Package"),
        )
        .unwrap();
        // The failure is reported while another invocation awaits.
        let parked = pool
            .execute(
                runtime,
                "file:///timers/parked.js",
                "(async () => { await new Promise((resolve) => setTimeout(resolve, 2)); return 'parked'; })()",
            )
            .unwrap();
        run(
            &pool,
            runtime,
            "setTimeout(async function explode() { throw new Error('timer boom'); }, 1);",
        );
        timers.advance(Duration::from_millis(1));
        // A later root queues behind the failed callback.
        run(&pool, runtime, "0");
        timers.advance(Duration::from_millis(1));
        assert_eq!(&*parked.wait().unwrap().value, "parked");
        pool.shutdown();
    }
    let text = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(text.contains("ERROR knot::extensions"), "{text}");
    assert!(text.contains("timer boom"), "{text}");
    assert!(
        text.contains(r#"package="Failing Package (@scope/failing)""#),
        "{text}"
    );
    assert!(text.contains("timer callback failed"), "{text}");
    assert!(text.contains(".explode (file:///timers/run.js"), "{text}");
}

/// Polls `future` once with a waker that does nothing.
fn poll_once<F: Future + Unpin>(future: &mut F) -> std::task::Poll<F::Output> {
    std::pin::Pin::new(future).poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
}

#[test]
fn executions_keep_waiting_for_completion_after_their_result_closes() {
    let (completion_sender, completion) = crate::scheduler::completion_channel();
    let (_, result) = tokio::sync::oneshot::channel();
    let mut execution = RuntimeExecution {
        result: Some(result),
        completion,
    };
    assert!(poll_once(&mut execution).is_pending());
    assert!(poll_once(&mut execution).is_pending());
    completion_sender
        .send(CompletionOutcome::Cancelled)
        .unwrap();
    let std::task::Poll::Ready(Err(error)) = poll_once(&mut execution) else {
        panic!("a cancelled execution fails");
    };
    assert_eq!(error.kind, RuntimeErrorKind::Cancelled);

    let (completion_sender, completion) = crate::scheduler::completion_channel();
    let (_, result) = tokio::sync::oneshot::channel();
    let mut command = RuntimeCommandExecution {
        result: Some(result),
        completion,
    };
    assert!(poll_once(&mut command).is_pending());
    assert!(poll_once(&mut command).is_pending());
    completion_sender
        .send(CompletionOutcome::Cancelled)
        .unwrap();
    assert!(matches!(
        poll_once(&mut command),
        std::task::Poll::Ready(Ok(CommandOutcome::Cancelled))
    ));

    let (completion_sender, completion) = crate::scheduler::completion_channel();
    let (_, result) = tokio::sync::oneshot::channel::<Result<(), RuntimeError>>();
    let mut provider = RuntimeProviderExecution {
        result: Some(result),
        completion,
        cancellation: None,
    };
    assert!(poll_once(&mut provider).is_pending());
    assert!(poll_once(&mut provider).is_pending());
    completion_sender
        .send(CompletionOutcome::Cancelled)
        .unwrap();
    let std::task::Poll::Ready(Err(error)) = poll_once(&mut provider) else {
        panic!("a cancelled provider request fails");
    };
    assert_eq!(error.kind, RuntimeErrorKind::Cancelled);
}

#[test]
fn panic_while_holding_capsule_locks_disposes_cleanly_and_spares_neighbor() {
    let timers = crate::timers::ManualTimers::new();
    let pool = RuntimePool::new(PoolConfig::new(
        NonZeroUsize::new(2).unwrap(),
        Arc::new(timers.clone()),
    ));
    let mut inbox = pool.take_event_inbox().unwrap();
    let failed = key(310);
    let neighbor = key(311);
    pool.load(failed, IsolateConfig::default()).unwrap();
    pool.load(neighbor, IsolateConfig::default()).unwrap();

    run(
        &pool,
        neighbor,
        "globalThis.ticked = false; setTimeout(() => { globalThis.ticked = true; }, 10);",
    );

    let capsule = pool.capsule(failed).unwrap();
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _data = capsule.data.lock();
        let _active = capsule.local_state.active.lock();
        let _pending = capsule.local_state.pending.lock();
        let _timers = capsule.local_state.timers.lock();
        let _rejections = capsule.local_state.rejections.lock();
        let _callbacks = capsule.local_state.callbacks.lock();
        let _running_task = capsule.local_state.running_task.lock();
        panic!("simulated panic while holding capsule locks");
    }));
    assert!(panicked.is_err());

    let execution = pool.panic_worker_turn(failed).unwrap();
    assert!(execution.wait().is_err());
    assert!(matches!(
        inbox.receive_timeout(Duration::from_secs(1)),
        Some(EngineEvent::LifecycleEnded {
            key,
            reason: LifecycleEnd::Failed(_),
        }) if key == failed
    ));
    assert!(pool.capsule(failed).is_err());
    assert_eq!(capsule.status.load(Ordering::Acquire), DISPOSED);

    assert_eq!(run(&pool, neighbor, "6 * 7"), "42");
    timers.advance(Duration::from_millis(10));
    assert_eq!(run(&pool, neighbor, "String(globalThis.ticked)"), "true");
    pool.shutdown();
}

#[derive(knot_protocol::declarations::HostError)]
enum TestClipboardError {
    #[error(code = "ProbeFailed", message = "{message}")]
    ProbeFailed { message: String },
}

#[knot_protocol::declarations::host_operation("readClipboardText")]
async fn test_read_clipboard(_: (), _: ()) -> Result<String, TestClipboardError> {
    Ok(String::new())
}

#[test]
fn heap_exhaustion_at_host_boundaries_child() {
    if std::env::var_os("KNOT_RUN_HOST_BOUNDARY_OOM_PROBE").is_none() {
        return;
    }
    use knot_protocol::declarations::{DeclaredResponse, EncodedValue};

    let pool = RuntimePool::new(PoolConfig::with_manual_timers(
        NonZeroUsize::new(2).unwrap(),
    ));
    let call_exhausted = key(320);
    let response_exhausted = key(321);
    let return_exhausted = key(322);
    let neighbor = key(323);
    let limit = IsolateConfig::with_heap_limit(16 * 1024 * 1024);

    pool.load(call_exhausted, limit.clone()).unwrap();
    pool.load(response_exhausted, limit.clone()).unwrap();
    pool.load(return_exhausted, limit).unwrap();
    pool.load(neighbor, IsolateConfig::default()).unwrap();
    let mut inbox = pool.take_event_inbox().unwrap();

    let mut oom_ended = HashSet::new();
    fn record_event(
        event: EngineEvent,
        oom_ended: &mut HashSet<ExtensionKey>,
    ) -> Option<HostRequest> {
        match event {
            EngineEvent::Request(request) => Some(request),
            EngineEvent::LifecycleEnded {
                key,
                reason: LifecycleEnd::Failed(failure),
            } => {
                assert_eq!(
                    failure.cause(),
                    FailureCause::OutOfMemory,
                    "{key:?}: {failure:?}"
                );
                oom_ended.insert(key);
                None
            }
            EngineEvent::LifecycleEnded { key, reason } => {
                panic!("unexpected lifecycle end for {key:?}: {reason:?}");
            }
        }
    }

    // 1. Heap exhaustion while host calls are in flight and issuing new ones.
    let call_execution = pool
        .execute_fixture_module(
            call_exhausted,
            "file:///fixtures/call-oom.js",
            r#"
                import { workbench } from "knot";
                const pending = [workbench.readClipboardText()];
                const chunks = [];
                while (true) {
                  const text = `${chunks.length}:` + "0123456789abcdef".repeat(4096);
                  chunks.push({ text });
                  pending.push(workbench.readClipboardText());
                }
            "#,
        )
        .unwrap();
    assert_eq!(
        call_execution.wait().unwrap_err().kind(),
        RuntimeErrorKind::HeapLimitExceeded
    );

    // 2. Heap exhaustion while marshalling a host response back into V8.
    let response_execution = pool
        .execute_fixture_module(
            response_exhausted,
            "file:///fixtures/response-oom.js",
            r#"
                import { workbench } from "knot";
                const text = await workbench.readClipboardText();
                globalThis.length = text.length;
            "#,
        )
        .unwrap();
    let mut response_request = None;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Some(event) = inbox.receive_timeout(Duration::from_millis(100))
            && let Some(request) = record_event(event, &mut oom_ended)
            && request.extension == response_exhausted.extension
        {
            response_request = Some(request);
            break;
        }
    }
    let request = response_request.expect("response_exhausted must issue readClipboardText");
    pool.respond(HostResponse {
        extension: response_exhausted.extension,
        lifecycle: response_exhausted.lifecycle,
        id: request.id,
        result: Ok(DeclaredResponse {
            operation: "readClipboardText",
            result: Ok(Ok(EncodedValue::Json(serde_json::Value::String(
                "x".repeat(16 * 1024 * 1024),
            )))),
        }),
    })
    .unwrap();
    assert_eq!(
        response_execution.wait().unwrap_err().kind(),
        RuntimeErrorKind::HeapLimitExceeded
    );

    // 3. Heap exhaustion during synchronous non-promise script evaluation/return.
    let return_execution = pool
        .execute(
            return_exhausted,
            "return-oom.js",
            "Array.from({ length: 1_000_000 }, (_, index) => ({ index, label: `item-${index}` })).length",
        )
        .unwrap();
    assert_eq!(
        return_execution.wait().unwrap_err().kind(),
        RuntimeErrorKind::HeapLimitExceeded
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    while oom_ended.len() < 3 && Instant::now() < deadline {
        if let Some(event) = inbox.receive_timeout(Duration::from_millis(100)) {
            let _ = record_event(event, &mut oom_ended);
        }
    }
    assert_eq!(
        oom_ended,
        HashSet::from([call_exhausted, response_exhausted, return_exhausted])
    );

    assert_eq!(run(&pool, neighbor, "6 * 7"), "42");

    // Non-promise return wrapping and status mapping preserve the lifecycle cause.
    let neighbor_capsule = pool.capsule(neighbor).unwrap();
    assert_eq!(
        neighbor_capsule.status_error().kind(),
        RuntimeErrorKind::Engine
    );
    neighbor_capsule
        .status
        .store(HEAP_LIMIT_EXCEEDED, Ordering::Release);
    assert_eq!(
        neighbor_capsule.status_error().kind(),
        RuntimeErrorKind::HeapLimitExceeded
    );
    neighbor_capsule.status.store(TERMINATED, Ordering::Release);
    assert_eq!(
        neighbor_capsule.status_error().kind(),
        RuntimeErrorKind::Terminated
    );
    neighbor_capsule.status.store(ACTIVE, Ordering::Release);
    pool.shutdown();
}

#[test]
fn heap_exhaustion_at_host_boundaries_reports_oom_and_spares_neighbor() {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("engine::tests::heap_exhaustion_at_host_boundaries_child")
        .arg("--nocapture")
        .env("KNOT_RUN_HOST_BOUNDARY_OOM_PROBE", "1")
        .output()
        .expect("host-boundary OOM probe process must start");
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "boundary heap limit must report OutOfMemory and spare neighbor; status: {:?}\n--- stdout ---\n{}\n--- stderr ---\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn oversized_host_response_and_failure_strings_reject_only_the_offending_call() {
    use knot_protocol::declarations::{DeclaredResponse, EncodedValue, HostFailure};

    // Exceeds V8's maximum string length (~512 MiB on 64-bit) without
    // exhausting the isolate's JS heap, so V8 refuses the boundary string
    // allocation while the isolate stays ACTIVE.
    let oversized = "x".repeat(536_870_912);

    let pool = RuntimePool::new(PoolConfig::single_worker());
    let runtime = key(324);
    pool.load(runtime, IsolateConfig::default()).unwrap();

    let execution = pool
        .execute_fixture_module(
            runtime,
            "file:///fixtures/oversized-response.js",
            r#"
                import { workbench } from "knot";
                const outcomes = [];
                try {
                  await workbench.readClipboardText();
                  outcomes.push("resolved");
                } catch (error) {
                  outcomes.push(`${error.name}:${error.message}`);
                }
                try {
                  await workbench.readClipboardText();
                  outcomes.push("resolved");
                } catch (error) {
                  outcomes.push(`${error.name}:${error.code}:${error.message}:${error.details?.ok}`);
                }
                try {
                  await workbench.readClipboardText();
                  outcomes.push("resolved");
                } catch (error) {
                  outcomes.push(`${error.name}:${error.code}:${error.message}:${"details" in error}`);
                }
                outcomes.push(await workbench.readClipboardText());
                globalThis.outcomes = outcomes.join("|");
            "#,
        )
        .unwrap();

    let first = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: first.id,
        result: Ok(DeclaredResponse {
            operation: "readClipboardText",
            result: Ok(Ok(EncodedValue::Json(serde_json::Value::String(
                oversized.clone(),
            )))),
        }),
    })
    .unwrap();

    let second = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: second.id,
        result: Err(HostFailure {
            code: "ProbeFailed",
            message: oversized.clone(),
            details: serde_json::json!({ "ok": true }),
        }),
    })
    .unwrap();

    let third = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: third.id,
        result: Err(HostFailure {
            details: serde_json::Value::String(oversized),
            ..TestClipboardError::ProbeFailed {
                message: "short message".into(),
            }
            .into_failure()
        }),
    })
    .unwrap();

    let fourth = pool.receive_request().unwrap();
    pool.respond(HostResponse {
        extension: runtime.extension,
        lifecycle: runtime.lifecycle,
        id: fourth.id,
        result: Ok(DeclaredResponse {
            operation: "readClipboardText",
            result: Ok(Ok(EncodedValue::Json(serde_json::Value::String(
                "still alive".into(),
            )))),
        }),
    })
    .unwrap();

    execution.wait().unwrap();
    assert_eq!(
        run(&pool, runtime, "outcomes"),
        "RangeError:host response exceeds JavaScript string limit\
         |KnotHostError:ProbeFailed:ProbeFailed:true\
         |KnotHostError:ProbeFailed:short message:false\
         |still alive"
    );
    pool.shutdown();
}
