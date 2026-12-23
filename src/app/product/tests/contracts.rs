//! Contracts between packages: a provider serves a contract its contract
//! module defines, a consumer that requires the provider imports it and calls
//! it across isolates, and the host validates every argument and result.

use super::extension_restart::{Fixture, start_with_contracts, start_with_optional};
use super::*;

const PROVIDER: &str = "@example/provider";
const CONSUMER: &str = "@example/consumer";

const GREETER: &str = r#"
import { defineContract, s } from "knot/contract";
export const greeter = defineContract("greeter", {
  greet: s.fn(s.string(), s.object({ greeting: s.string(), window: s.boolean() })),
  broken: s.fn(s.void(), s.string()),
  fail: s.fn(s.void(), s.void()),
});
"#;

const SERVES_GREETER: &str = r#"
import { commands, windows, workbench } from "knot";
import { greeter } from "./contract.js";
const registration = await greeter.serve({
  async greet(name, context) {
    const window = context.window === null ? null : await windows.get(context.window);
    return { greeting: `hello ${name}`, window: window !== null };
  },
  broken() { return 42; },
  fail() { throw new Error("provider broke"); },
});
await commands.register("provider.dispose", async () => { await registration[Symbol.asyncDispose](); });
await commands.register("provider.self", async () => {
  try { await (await greeter.client()).greet("me"); }
  catch (error) { await workbench.writeClipboardText(error.code); }
});
await commands.register("provider.run", async () => { await commands.invoke("consumer.greet"); });
"#;

/// The provider at a later revision, whose `greet` answers text.
const GREETER_V2: &str = r#"
import { defineContract, s } from "knot/contract";
export const greeter = defineContract("greeter", {
  greet: s.fn(s.string(), s.string()),
  broken: s.fn(s.void(), s.string()),
  fail: s.fn(s.void(), s.void()),
});
"#;

const SERVES_GREETER_V2: &str = r#"
import { greeter } from "./contract.js";
await greeter.serve({ greet: (name) => `v2 ${name}`, broken: () => "", fail() {} });
"#;

const CONSUMES_GREETER: &str = r#"
import { commands, workbench } from "knot";
import { greeter } from "@example/provider";
let held = null;
const show = (value) => workbench.writeClipboardText(JSON.stringify(value ?? null));
const attempt = async (run) => {
  try { await show(await run()); }
  catch (error) { await show({ code: error.code, message: error.message }); }
};
await commands.register("consumer.greet", () => attempt(async () => {
  held = await greeter.client();
  return held.greet("knot");
}));
await commands.register("consumer.held", () => attempt(() => held.greet("again")));
await commands.register("consumer.invalid", () => attempt(async () => (await greeter.client()).greet(1)));
await commands.register("consumer.broken", () => attempt(async () => (await greeter.client()).broken()));
await commands.register("consumer.fail", () => attempt(async () => (await greeter.client()).fail()));
"#;

const OVERRIDES_GREETER: &str = r#"
import { commands } from "knot";
import { greeter } from "@example/provider";
const registration = await greeter.serve({
  greet: (name) => ({ greeting: `hi ${name}`, window: false }),
  broken: () => "",
  fail() {},
});
await commands.register("override.dispose", async () => { await registration[Symbol.asyncDispose](); });
"#;

fn start(cx: &mut TestAppContext) -> Fixture {
    start_with_contracts(
        &[
            (PROVIDER, &[], SERVES_GREETER, Some(GREETER)),
            (CONSUMER, &[PROVIDER], CONSUMES_GREETER, None),
        ],
        cx,
    )
}

fn json(fixture: &Fixture, command: &'static str, cx: &mut TestAppContext) -> serde_json::Value {
    serde_json::from_str(&fixture.clipboard_after(command, cx)).unwrap()
}

fn failure(fixture: &Fixture, command: &'static str, cx: &mut TestAppContext) -> (String, String) {
    let answer = json(fixture, command, cx);
    let field = |name: &str| answer[name].as_str().unwrap_or_default().to_owned();
    (field("code"), field("message"))
}

#[gpui::test]
fn a_call_runs_in_the_provider_package_with_the_callers_window(cx: &mut TestAppContext) {
    let fixture = start(cx);
    assert_eq!(
        json(&fixture, "consumer.greet", cx),
        serde_json::json!({ "greeting": "hello knot", "window": true })
    );
    let (code, message) = failure(&fixture, "consumer.fail", cx);
    assert_eq!(code, "ProviderFailure");
    assert!(message.contains("provider broke"), "{message}");
    assert_eq!(
        fixture.clipboard_after("provider.self", cx),
        "UnsupportedOperation"
    );
}

#[gpui::test]
fn arguments_and_results_outside_the_schema_reject_the_call(cx: &mut TestAppContext) {
    let fixture = start(cx);
    assert_eq!(
        failure(&fixture, "consumer.invalid", cx),
        (
            "ContractViolation".into(),
            "@example/provider greeter: greet: argument: expected string, found number 1 \
             (the provider's schema)"
                .into()
        )
    );
    assert_eq!(
        failure(&fixture, "consumer.broken", cx),
        (
            "ContractViolation".into(),
            "@example/provider greeter: broken: result: expected string, found number 42 \
             (the provider's schema)"
                .into()
        )
    );
}

#[gpui::test]
fn a_consumer_built_against_another_revision_fails_per_call(cx: &mut TestAppContext) {
    let fixture = start(cx);
    fixture.rewrite_file(PROVIDER, "contract.js", GREETER_V2);
    fixture.rewrite(PROVIDER, SERVES_GREETER_V2);
    assert_eq!(
        fixture.restart(PROVIDER, cx).0,
        "Restarted @example/provider"
    );
    // The consumer still holds the first revision's contract module.
    assert_eq!(
        failure(&fixture, "consumer.greet", cx),
        (
            "ContractViolation".into(),
            "@example/provider greeter: greet: result: expected object, found string \"v2 knot\" \
             (the consumer's schema)"
                .into()
        )
    );
}

#[gpui::test]
fn a_disposed_or_restarted_registration_rejects_held_clients(cx: &mut TestAppContext) {
    let fixture = start(cx);
    json(&fixture, "consumer.greet", cx);
    assert_eq!(
        fixture.restart(PROVIDER, cx).0,
        "Restarted @example/provider"
    );
    assert_eq!(failure(&fixture, "consumer.held", cx).0, "ContractNotFound");
    assert_eq!(
        json(&fixture, "consumer.greet", cx)["greeting"],
        "hello knot"
    );

    fixture.clipboard_after("provider.dispose", cx);
    assert_eq!(failure(&fixture, "consumer.held", cx).0, "ContractNotFound");
    assert_eq!(
        failure(&fixture, "consumer.greet", cx),
        (
            "ContractNotFound".into(),
            "no package serves @example/provider greeter".into()
        )
    );
}

#[gpui::test]
fn a_client_binds_the_latest_registration_and_disposal_uncovers_the_previous(
    cx: &mut TestAppContext,
) {
    let fixture = start_with_contracts(
        &[
            (PROVIDER, &[], SERVES_GREETER, Some(GREETER)),
            ("@example/override", &[PROVIDER], OVERRIDES_GREETER, None),
            (
                CONSUMER,
                &[PROVIDER, "@example/override"],
                CONSUMES_GREETER,
                None,
            ),
        ],
        cx,
    );
    assert_eq!(
        json(&fixture, "consumer.greet", cx),
        serde_json::json!({ "greeting": "hi knot", "window": false })
    );
    fixture.clipboard_after("override.dispose", cx);
    assert_eq!(failure(&fixture, "consumer.held", cx).0, "ContractNotFound");
    assert_eq!(
        json(&fixture, "consumer.greet", cx)["greeting"],
        "hello knot"
    );
}

#[gpui::test]
fn a_call_back_into_a_package_waiting_on_the_caller_runs(cx: &mut TestAppContext) {
    let fixture = start(cx);
    assert_eq!(
        json(&fixture, "provider.run", cx),
        serde_json::json!({ "greeting": "hello knot", "window": true })
    );
}

#[gpui::test]
fn importing_a_package_that_is_not_required_fails_to_load(cx: &mut TestAppContext) {
    let fixture = start_with_contracts(
        &[
            (PROVIDER, &[], SERVES_GREETER, Some(GREETER)),
            (CONSUMER, &[], CONSUMES_GREETER, None),
        ],
        cx,
    );
    match fixture.report_entry(CONSUMER, cx) {
        crate::app::extensions::load::LoadResult::Failed(cause) => {
            assert!(cause.contains("or a required package"), "{cause}")
        }
        result => panic!("the consumer loaded: {result:?}"),
    }
}

#[gpui::test]
fn a_package_requiring_a_provider_that_failed_to_start_does_not_load(cx: &mut TestAppContext) {
    let broken = format!("{SERVES_GREETER}\nthrow new Error('broken provider');");
    let fixture = start_with_contracts(
        &[
            (PROVIDER, &[], &broken, Some(GREETER)),
            (CONSUMER, &[PROVIDER], CONSUMES_GREETER, None),
        ],
        cx,
    );
    use crate::app::extensions::load::LoadResult;
    assert!(matches!(
        fixture.report_entry(PROVIDER, cx),
        LoadResult::Failed(_)
    ));
    assert!(!matches!(
        fixture.report_entry(CONSUMER, cx),
        LoadResult::Loaded
    ));
}

#[gpui::test]
fn an_optional_provider_that_failed_to_start_leaves_the_consumer_loaded(cx: &mut TestAppContext) {
    use crate::app::extensions::load::LoadResult;
    let broken = format!("{SERVES_GREETER}\nthrow new Error('broken provider');");
    let fixture = start_with_optional(
        &[
            (PROVIDER, &[], &broken, Some(GREETER)),
            (CONSUMER, &[], IMPORTS_GREETER, None),
        ],
        &[(CONSUMER, &[PROVIDER])],
        cx,
    );
    assert!(matches!(
        fixture.report_entry(PROVIDER, cx),
        LoadResult::Failed(_)
    ));
    assert!(matches!(
        fixture.report_entry(CONSUMER, cx),
        LoadResult::Loaded
    ));
    assert_eq!(
        failure(&fixture, "consumer.greet", cx),
        (
            "ContractNotFound".into(),
            "no package serves @example/provider greeter".into()
        )
    );
    // Restarting the consumer ignores the optional dependency that is not loaded.
    assert_eq!(
        fixture.restart(CONSUMER, cx).0,
        "Restarted @example/consumer"
    );
}

/// A consumer that reaches the provider's contract module through `import()`.
const IMPORTS_GREETER: &str = r#"
import { commands, workbench } from "knot";
const show = (value) => workbench.writeClipboardText(JSON.stringify(value ?? null));
await commands.register("consumer.greet", async () => {
  try {
    const { greeter } = await import("@example/provider");
    await show(await (await greeter.client()).greet("knot"));
  } catch (error) {
    await show({ code: error.code, message: error.message });
  }
});
"#;

#[gpui::test]
fn an_imported_optional_provider_is_served_to_the_consumer(cx: &mut TestAppContext) {
    let fixture = start_with_optional(
        &[
            (PROVIDER, &[], SERVES_GREETER, Some(GREETER)),
            (CONSUMER, &[], IMPORTS_GREETER, None),
        ],
        &[(CONSUMER, &[PROVIDER])],
        cx,
    );
    assert_eq!(
        json(&fixture, "consumer.greet", cx),
        serde_json::json!({ "greeting": "hello knot", "window": true })
    );
}

#[gpui::test]
fn importing_an_optional_provider_that_failed_to_start_finds_no_server(cx: &mut TestAppContext) {
    let broken = format!("{SERVES_GREETER}\nthrow new Error('broken provider');");
    let fixture = start_with_optional(
        &[
            (PROVIDER, &[], &broken, Some(GREETER)),
            (CONSUMER, &[], IMPORTS_GREETER, None),
        ],
        &[(CONSUMER, &[PROVIDER])],
        cx,
    );
    assert_eq!(
        failure(&fixture, "consumer.greet", cx),
        (
            "ContractNotFound".into(),
            "no package serves @example/provider greeter".into()
        )
    );
}

#[gpui::test]
fn importing_an_optional_package_that_is_not_installed_rejects(cx: &mut TestAppContext) {
    let fixture = start_with_optional(
        &[(CONSUMER, &[], IMPORTS_GREETER, None)],
        &[(CONSUMER, &[PROVIDER])],
        cx,
    );
    assert_eq!(
        fixture.report_entry(CONSUMER, cx),
        crate::app::extensions::load::LoadResult::Loaded
    );
    let (_, message) = failure(&fixture, "consumer.greet", cx);
    assert!(
        message.contains("optional package @example/provider is not installed"),
        "{message}"
    );
}

#[gpui::test]
fn a_static_import_of_an_optional_package_fails_to_load(cx: &mut TestAppContext) {
    let fixture = start_with_optional(
        &[(CONSUMER, &[], CONSUMES_GREETER, None)],
        &[(CONSUMER, &[PROVIDER])],
        cx,
    );
    match fixture.report_entry(CONSUMER, cx) {
        crate::app::extensions::load::LoadResult::Failed(cause) => {
            assert!(cause.contains("await import("), "{cause}")
        }
        result => panic!("the consumer loaded: {result:?}"),
    }
}

/// Personal config serves a contract of an installed package from post-init,
/// without a manifest to require it, so every consumer reaches the override.
#[gpui::test]
fn personal_config_replaces_an_installed_provider_for_every_consumer(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    let extensions = tempfile::tempdir().unwrap();
    std::fs::write(config.path().join("post-init.js"), OVERRIDES_GREETER).unwrap();
    install_package(
        extensions.path(),
        PROVIDER,
        &[],
        Some("contract.js"),
        &[("main.js", SERVES_GREETER), ("contract.js", GREETER)],
    );
    install_extension(
        extensions.path(),
        CONSUMER,
        &[PROVIDER],
        &[("main.js", CONSUMES_GREETER)],
    );
    install_globals(cx);
    install_launch_gate(cx);
    let host = cx.update(crate::app::extensions::host::install);
    cx.update(|cx| super::super::dispatch_launch_request(None, cx));
    host.update(cx, |host, cx| {
        host.start_product_startup(
            Ok(config.path().to_path_buf()),
            Ok(extensions.path().to_path_buf()),
            cx,
        )
    });
    assert!(wait_for_product_startup(cx));
    let native_window = cx.windows()[0];
    let window = cx.read(|cx| {
        native_window
            .downcast::<KnotWindow>()
            .unwrap()
            .entity(cx)
            .unwrap()
    });
    let execution = dispatch_product_command(&window, native_window, "consumer.greet", cx);
    assert_eq!(wait_for_command(execution, cx), CommandOutcome::Completed);
    assert_eq!(
        cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        r#"{"greeting":"hi knot","window":false}"#
    );
}

/// The authoring example, whose contract and provider modules a consumer
/// outside the package imports and calls.
#[gpui::test]
fn the_authoring_example_serves_and_is_called_across_packages(cx: &mut TestAppContext) {
    const EXAMPLE_CONTRACT: &str =
        include_str!("../../../../scripts/extensions/examples/contract.js");
    const EXAMPLE_PROVIDER: &str = include_str!("../../../../scripts/extensions/examples/serve.js");
    const CALLS_EXAMPLE: &str = r#"
import { commands, workbench } from "knot";
import { greeter } from "@example/provider";
await commands.register("consumer.example", async () => {
  const client = await greeter.client();
  const answer = await client.greet({ name: "knot", shout: true });
  await client.reset();
  await workbench.writeClipboardText(JSON.stringify(answer));
});
"#;
    let fixture = start_with_contracts(
        &[
            (PROVIDER, &[], EXAMPLE_PROVIDER, Some(EXAMPLE_CONTRACT)),
            (CONSUMER, &[PROVIDER], CALLS_EXAMPLE, None),
        ],
        cx,
    );
    assert_eq!(
        json(&fixture, "consumer.example", cx),
        serde_json::json!({ "greeting": "HELLO KNOT", "window": true })
    );
}

const JOBS: &str = r#"
import { defineContract, s } from "knot/contract";
export const jobs = defineContract("jobs", {
  define: s.fn(s.object({ id: s.string(), command: s.callback(s.string(), s.string()) }), s.disposable()),
  run: s.fn(s.string(), s.string()),
});
"#;

const SERVES_JOBS: &str = r#"
import { jobs } from "./contract.js";
const defined = new Map();
await jobs.serve({
  define({ id, command }) {
    defined.set(id, command);
    return { [Symbol.asyncDispose]() { defined.delete(id); } };
  },
  async run(id) {
    const command = defined.get(id);
    return command === undefined ? "none" : await command("make");
  },
});
"#;

const DEFINES_JOBS: &str = r#"
import { commands, workbench } from "knot";
import { jobs } from "@example/provider";
let handle = null;
const show = (value) => workbench.writeClipboardText(JSON.stringify(value ?? null));
const attempt = async (run) => {
  try { await show(await run()); }
  catch (error) { await show({ code: error.code, message: error.message }); }
};
await commands.register("consumer.define", () => attempt(async () => {
  handle = await (await jobs.client()).define({ id: "build", command: (line) => `ran ${line}` });
  return (await jobs.client()).run("build");
}));
await commands.register("consumer.run", () => attempt(async () => (await jobs.client()).run("build")));
await commands.register("consumer.remove", () => attempt(async () => {
  await handle[Symbol.asyncDispose]();
  return (await jobs.client()).run("build");
}));
"#;

fn start_jobs(cx: &mut TestAppContext) -> Fixture {
    start_with_contracts(
        &[
            (PROVIDER, &[], SERVES_JOBS, Some(JOBS)),
            (CONSUMER, &[PROVIDER], DEFINES_JOBS, None),
        ],
        cx,
    )
}

#[gpui::test]
fn a_provider_runs_a_function_the_consumer_sent_and_its_disposable_ends_it(
    cx: &mut TestAppContext,
) {
    let fixture = start_jobs(cx);
    assert_eq!(json(&fixture, "consumer.define", cx), "ran make");
    assert_eq!(json(&fixture, "consumer.run", cx), "ran make");
    assert_eq!(json(&fixture, "consumer.remove", cx), "none");
}

#[gpui::test]
fn a_callback_prompts_in_the_window_of_the_command_that_calls_it(cx: &mut TestAppContext) {
    let runs = SERVES_JOBS.to_owned()
        + r#"
import { commands, workbench } from "knot";
await commands.register("provider.ask", async () =>
  workbench.writeClipboardText(JSON.stringify(await defined.get("ask")("make"))));
"#;
    let asks = r#"
import { commands, workbench } from "knot";
import { jobs } from "@example/provider";
await commands.register("consumer.define", async () => {
  await (await jobs.client()).define({
    id: "ask",
    async command(line, { window, signal }) {
      const answer = await workbench.showConfirmation({ title: line, target: window });
      return `${answer.kind} ${signal.aborted}`;
    },
  });
});
"#;
    let fixture = start_with_contracts(
        &[
            (PROVIDER, &[], &runs, Some(JOBS)),
            (CONSUMER, &[PROVIDER], asks, None),
        ],
        cx,
    );
    let defined = fixture.command("consumer.define", cx);
    assert_eq!(wait_for_command(defined, cx), CommandOutcome::Completed);
    let asked = fixture.command("provider.ask", cx);
    crate::test_support::wait_until(cx, |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("OK");
    assert_eq!(wait_for_command(asked, cx), CommandOutcome::Completed);
    let text = cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
    assert_eq!(text, r#""confirmed false""#);
}

#[gpui::test]
fn a_callback_ends_with_the_lifecycle_that_sent_it(cx: &mut TestAppContext) {
    let keeps = SERVES_JOBS.replace("defined.delete(id);", "");
    let fixture = start_with_contracts(
        &[
            (PROVIDER, &[], &keeps, Some(JOBS)),
            (CONSUMER, &[PROVIDER], DEFINES_JOBS, None),
        ],
        cx,
    );
    assert_eq!(json(&fixture, "consumer.define", cx), "ran make");
    fixture.restart(CONSUMER, cx);
    let (code, message) = failure(&fixture, "consumer.run", cx);
    assert_eq!(code, "ProviderFailure");
    assert!(message.contains("no longer served"), "{message}");
}

#[gpui::test]
fn a_disposable_is_disposed_when_the_lifecycle_holding_it_ends(cx: &mut TestAppContext) {
    let fixture = start_jobs(cx);
    assert_eq!(json(&fixture, "consumer.define", cx), "ran make");
    fixture.restart(CONSUMER, cx);
    assert_eq!(json(&fixture, "consumer.run", cx), "none");
}

#[gpui::test]
fn a_disposable_answered_after_its_caller_ended_is_disposed(cx: &mut TestAppContext) {
    let slow = SERVES_JOBS
        .replace(
            "  define({ id, command }) {",
            "  async define({ id, command }) {",
        )
        .replace("    return { [", "    await released;\n    return { [")
        + r#"
import { commands } from "knot";
await commands.register("provider.release", () => release());
"#;
    let slow = format!(
        "let release;\nconst released = new Promise((resolve) => {{ release = resolve; }});\n{slow}"
    );
    let starts = DEFINES_JOBS.to_owned()
        + r#"
await commands.register("consumer.start", async () => {
  const client = await jobs.client();
  void client.define({ id: "build", command: (line) => `ran ${line}` });
});
"#;
    let fixture = start_with_contracts(
        &[
            (PROVIDER, &[], &slow, Some(JOBS)),
            (CONSUMER, &[PROVIDER], &starts, None),
        ],
        cx,
    );
    let started = fixture.command("consumer.start", cx);
    assert_eq!(wait_for_command(started, cx), CommandOutcome::Completed);
    crate::test_support::wait_until(cx, |cx| json(&fixture, "consumer.run", cx) == "ran make");

    fixture.restart(CONSUMER, cx);
    assert_eq!(failure(&fixture, "consumer.run", cx).0, "ProviderFailure");
    let released = fixture.command("provider.release", cx);
    assert_eq!(wait_for_command(released, cx), CommandOutcome::Completed);
    crate::test_support::wait_until(cx, |cx| json(&fixture, "consumer.run", cx) == "none");
}

/// The jobs provider, recording each disposal, which `provider.disposals`
/// shows.
fn records_disposals() -> String {
    SERVES_JOBS.replace(
        "defined.delete(id);",
        "disposals.push(id); defined.delete(id);",
    ) + r#"
import { commands, workbench } from "knot";
const disposals = [];
await commands.register("provider.disposals", () =>
  workbench.writeClipboardText(JSON.stringify(disposals)));
"#
}

fn start_recording(consumer: &str, cx: &mut TestAppContext) -> Fixture {
    start_with_contracts(
        &[
            (PROVIDER, &[], &records_disposals(), Some(JOBS)),
            (CONSUMER, &[PROVIDER], consumer, None),
        ],
        cx,
    )
}

#[gpui::test]
fn unloading_a_package_disposes_what_it_holds(cx: &mut TestAppContext) {
    let fixture = start_recording(DEFINES_JOBS, cx);
    assert_eq!(json(&fixture, "consumer.define", cx), "ran make");
    fixture
        .host
        .update(cx, |host, cx| host.unload_package_for_test(CONSUMER, cx));
    assert_eq!(
        json(&fixture, "provider.disposals", cx),
        serde_json::json!(["build"])
    );
}

#[gpui::test]
fn a_failed_activation_disposes_what_it_received(cx: &mut TestAppContext) {
    let fails = r#"
import { jobs } from "@example/provider";
await (await jobs.client()).define({ id: "build", command: (line) => line });
throw new Error("consumer broke");
"#;
    let fixture = start_recording(fails, cx);
    assert!(matches!(
        fixture.report_entry(CONSUMER, cx),
        crate::app::extensions::load::LoadResult::Failed(_)
    ));
    assert_eq!(
        json(&fixture, "provider.disposals", cx),
        serde_json::json!(["build"])
    );
}

#[gpui::test]
fn a_disposable_already_disposed_is_not_disposed_again(cx: &mut TestAppContext) {
    let fixture = start_recording(DEFINES_JOBS, cx);
    assert_eq!(json(&fixture, "consumer.define", cx), "ran make");
    assert_eq!(json(&fixture, "consumer.remove", cx), "none");
    fixture.restart(CONSUMER, cx);
    assert_eq!(
        json(&fixture, "provider.disposals", cx),
        serde_json::json!(["build"])
    );
}

#[gpui::test]
fn a_restarted_provider_is_not_asked_to_dispose_for_its_predecessor(cx: &mut TestAppContext) {
    let fixture = start_recording(DEFINES_JOBS, cx);
    assert_eq!(json(&fixture, "consumer.define", cx), "ran make");
    fixture.restart(PROVIDER, cx);
    fixture.restart(CONSUMER, cx);
    assert_eq!(
        json(&fixture, "provider.disposals", cx),
        serde_json::json!([])
    );
}
