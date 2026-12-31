use super::*;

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
