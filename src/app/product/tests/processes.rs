//! Running programs from packages: the entitlement gate, `processes.run` and
//! `processes.spawn`, and teardown of what a package started.

use super::entitlements::declare;
use super::operations::empty_product_window;
use super::*;
use crate::app::extensions::entitlements;
use crate::app::extensions::host::ProductExtensionHost;
use crate::test_support::TestProduct;
use crate::test_support::git::git;
use knot_model::extensions::entitlements::Decision;
use knot_model::extensions::package::Entitlement;

const PACKAGE: &str = "@example/runner";

struct Loaded {
    host: Entity<ProductExtensionHost>,
    window: Entity<KnotWindow>,
    native_window: gpui::AnyWindowHandle,
    _extensions: tempfile::TempDir,
    _storage: tempfile::TempDir,
}

/// Installs a package running `main`, declaring `declared` and, when it
/// declares anything, granted it, and waits for its startup to finish.
fn load(main: &str, declared: &[&str], cx: &mut TestAppContext) -> Loaded {
    let extensions = tempfile::tempdir().unwrap();
    install_extension(extensions.path(), PACKAGE, &[], &[("main.js", main)]);
    declare(extensions.path(), PACKAGE, declared);
    if !declared.is_empty() {
        cx.update(|cx| {
            entitlements::decide(PACKAGE, &[Entitlement::Process], Decision::Granted, cx)
        });
    }
    let documents = install_globals(cx);
    let host = cx.update(crate::app::extensions::host::install);
    let storage = tempfile::tempdir().unwrap();
    host.update(cx, |host, cx| {
        host.set_test_storage_root(storage.path().to_owned(), cx)
    });
    let (window, native_window) = empty_product_window(&documents, cx);
    let root = extensions.path().to_owned();
    host.update(cx, |host, cx| host.start_installed_extensions(root, cx));
    let report = wait_for_extension_report(&host, cx);
    assert!(
        report
            .report
            .entries
            .iter()
            .all(|entry| entry.result == crate::app::extensions::load::LoadResult::Loaded),
        "{:?}",
        report.report.entries
    );
    Loaded {
        host,
        window,
        native_window,
        _extensions: extensions,
        _storage: storage,
    }
}

/// What the package wrote to the clipboard.
fn answer(cx: &mut TestAppContext) -> String {
    cx.read(|cx| cx.read_from_clipboard().unwrap().text().unwrap())
}

/// Runs `body` as the package's main module, which answers through the clipboard.
fn run_package(body: &str, declared: &[&str], cx: &mut TestAppContext) -> String {
    let main = format!(
        r#"import {{ processes, workbench }} from "knot";
const answer = async (value) => workbench.writeClipboardText(JSON.stringify(value));
{body}"#
    );
    load(&main, declared, cx);
    answer(cx)
}

fn json(value: impl serde::Serialize) -> String {
    serde_json::to_string(&value).unwrap()
}

/// The `command` and `args` options of a program running a script: `unix`
/// through `sh`, or `windows` through PowerShell. Windows scripts avoid double
/// quotes, which PowerShell mangles in its command line, and write `[char]10`
/// where a line feed is wanted.
fn script(unix: &str, windows: &str) -> String {
    if cfg!(unix) {
        format!(r#"command: "sh", args: ["-c", {}]"#, json(unix))
    } else {
        format!(
            r#"command: "powershell", args: ["-NoProfile", "-Command", {}]"#,
            json(windows)
        )
    }
}

/// The options of a program that copies its stdin to its stdout until it
/// closes.
fn echo() -> String {
    if cfg!(unix) {
        r#"command: "cat""#.to_owned()
    } else {
        script(
            "",
            "$b = New-Object char[] 4096; while (($n = [Console]::In.Read($b, 0, 4096)) -gt 0) { [Console]::Out.Write($b, 0, $n) }",
        )
    }
}

/// The options of a program that writes `text` to stdout.
fn say(text: &str) -> String {
    script(
        &format!("printf {text}"),
        &format!("[Console]::Out.Write('{text}')"),
    )
}

/// The options of a program that writes `out` to stdout and `err` to stderr.
fn write_both(out: &str, err: &str) -> String {
    script(
        &format!("printf {out}; printf {err} >&2"),
        &format!("[Console]::Out.Write('{out}'); [Console]::Error.Write('{err}')"),
    )
}

/// The options of a program that sleeps for five minutes.
fn sleeper() -> String {
    if cfg!(unix) {
        r#"command: "sleep", args: ["300"]"#.to_owned()
    } else {
        script("", "Start-Sleep 300")
    }
}

/// The options of a program that records its pid in `pid_file`, then sleeps
/// five minutes with a helper process running beside it. On Windows the file
/// holds the helper's pid on a second line.
pub(super) fn sleeper_script(pid_file: &Path) -> String {
    let path = pid_file.display();
    script(
        &format!("echo $$ > {path}; sleep 300 & wait"),
        &format!(
            "$h = Start-Process powershell -ArgumentList '-NoProfile','-Command','Start-Sleep 300' -PassThru -WindowStyle Hidden; \
             Set-Content -Path '{path}' -Value ([string]$PID + [char]10 + $h.Id) -Encoding ascii; \
             $h.WaitForExit()"
        ),
    )
}

#[gpui::test]
fn run_collects_output_and_the_exit_status(cx: &mut TestAppContext) {
    let directory = crate::test_support::resolved_tempdir();
    let cwd = url::Url::from_directory_path(directory.path()).unwrap();
    let script = script(
        "echo out; echo err >&2; echo $KNOT_X ${HOME-unset}; pwd -P; printf in:; cat; exit 3",
        "$n = [char]10; [Console]::Out.Write('out' + $n); [Console]::Error.Write('err' + $n); \
         $h = if ($null -eq $env:HOME) { 'unset' } else { $env:HOME }; \
         [Console]::Out.Write($env:KNOT_X + ' ' + $h + $n); \
         [Console]::Out.Write((Get-Location).ProviderPath + $n); \
         [Console]::Out.Write('in:' + [Console]::In.ReadToEnd()); exit 3",
    );
    let written = run_package(
        &format!(
            r#"
const result = await processes.run({{
  {script},
  cwd: "{cwd}",
  env: {{ KNOT_X: "set", HOME: null }},
  stdin: "payload",
}});
await answer(result);
"#
        ),
        &["process"],
        cx,
    );
    let result: serde_json::Value = serde_json::from_str(&written).unwrap();
    // `pwd -P` and PowerShell report the resolved directory.
    let real = directory.path().to_owned();
    assert_eq!(result["exitCode"], 3);
    assert_eq!(result["signal"], serde_json::Value::Null);
    assert_eq!(
        result["stdout"],
        format!("out\nset unset\n{}\nin:payload", real.display())
    );
    assert_eq!(result["stderr"], "err\n");
}

#[gpui::test]
fn a_package_that_did_not_declare_the_entitlement_is_rejected(cx: &mut TestAppContext) {
    let written = run_package(
        r#"
const codes = [];
for (const call of [
  () => processes.run({ command: "true" }),
  () => processes.spawn({ command: "true" }),
]) {
  try { await call(); } catch (error) { codes.push(error.code); }
}
await answer(codes);
"#,
        &[],
        cx,
    );
    assert_eq!(
        written,
        r#"["EntitlementNotDeclared","EntitlementNotDeclared"]"#
    );
}

#[gpui::test]
fn failures_to_start_have_typed_codes(cx: &mut TestAppContext) {
    let written = run_package(
        r#"
const codes = [];
for (const options of [
  { command: "knot-no-such-program" },
  { command: "true", cwd: "file:///C:/knot/no/such/directory" },
  { command: "true", cwd: "https://example.com/" },
]) {
  try { await processes.run(options); } catch (error) { codes.push(error.code); }
}
await answer(codes);
"#,
        &["process"],
        cx,
    );
    assert_eq!(
        written,
        r#"["ProgramNotFound","WorkingDirectoryNotFound","InvalidUri"]"#
    );
}

#[gpui::test]
fn spawn_streams_output_and_input(cx: &mut TestAppContext) {
    let written = run_package(
        &r#"
const child = await processes.spawn({ ECHO });
let text = "";
let seen;
const complete = new Promise((resolve) => { seen = resolve; });
child.onStdout((chunk) => { text += chunk; if (text === "hello world") seen(); });
await child.write("hello ");
await child.write("world");
await child.closeStdin();
await complete;
const exit = await child.exited;
let late = null;
try { await child.write("more"); } catch (error) { late = error.code; }
await answer({ text, exit, late });
"#
        .replace("ECHO", &echo()),
        &["process"],
        cx,
    );
    let result: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert_eq!(result["text"], "hello world");
    assert_eq!(result["exit"]["exitCode"], 0);
    assert_eq!(result["late"], "ProcessInputClosed");
}

#[gpui::test]
fn output_before_a_listener_attaches_is_held(cx: &mut TestAppContext) {
    let written = run_package(
        &r#"
const child = await processes.spawn({ OUTPUT });
await child.exited;
let out = "";
let err = "";
let done;
const both = new Promise((resolve) => { done = resolve; });
child.onStdout((chunk) => { out += chunk; if (out && err) done(); });
child.onStderr((chunk) => { err += chunk; if (out && err) done(); });
await both;
await answer({ out, err });
"#
        .replace("OUTPUT", &write_both("early", "warn")),
        &["process"],
        cx,
    );
    assert_eq!(written, r#"{"out":"early","err":"warn"}"#);
}

#[gpui::test]
fn a_finished_spawn_leaves_the_registry_once_drained(cx: &mut TestAppContext) {
    let main = r#"import { processes, workbench } from "knot";
const child = await processes.spawn({ OUTPUT });
let out = "";
let err = "";
let done;
const both = new Promise((resolve) => { done = resolve; });
child.onStdout((chunk) => { out += chunk; if (out && err) done(); });
child.onStderr((chunk) => { err += chunk; if (out && err) done(); });
// The exit can be reported before the pumps deliver the output, so wait for
// both streams as well.
await child.exited;
await both;
await workbench.writeClipboardText(JSON.stringify({ out, err }));
"#
    .replace("OUTPUT", &write_both("out", "err"));
    let loaded = load(&main, &["process"], cx);
    assert_eq!(answer(cx), r#"{"out":"out","err":"err"}"#);
    // The pumps read both streams to their ends after the exit, so the host
    // releases the entry instead of holding it until unload.
    crate::test_support::wait_until(cx, |cx| {
        cx.read(|cx| loaded.host.read(cx).live_process_count_for_test()) == 0
    });
}

#[gpui::test]
fn disposing_a_handle_kills_its_running_process(cx: &mut TestAppContext) {
    let marker = tempfile::tempdir().unwrap();
    let pid_file = marker.path().join("pid");
    let path = pid_file.display();
    let wait = script(
        &format!("while [ ! -f {path} ]; do sleep 0.05; done"),
        &format!("while (-not (Test-Path '{path}')) {{ Start-Sleep -Milliseconds 50 }}"),
    );
    let main = format!(
        r#"import {{ processes, workbench }} from "knot";
const child = await processes.spawn({{ {} }});
// Wait until the shell recorded its pid, so disposing cannot win the race
// against its first command.
await processes.run({{ {wait} }});
await child[Symbol.asyncDispose]();
let late = null;
try {{ await child.kill(); }} catch (error) {{ late = error.code; }}
await workbench.writeClipboardText(late);
"#,
        sleeper_script(&pid_file)
    );
    let loaded = load(&main, &["process"], cx);
    assert_eq!(answer(cx), "InvalidTarget");
    wait_for_group_to_end(&pid_file, cx);
    let count = cx.read(|cx| loaded.host.read(cx).live_process_count_for_test());
    assert_eq!(count, 0);
}

#[gpui::test]
fn disposing_a_released_handle_is_rejected(cx: &mut TestAppContext) {
    let written = run_package(
        &r#"
const child = await processes.spawn({ SLEEPER });
await child[Symbol.asyncDispose]();
let code = null;
try { await child[Symbol.asyncDispose](); } catch (error) { code = error.code; }
await answer(code);
"#
        .replace("SLEEPER", &sleeper()),
        &["process"],
        cx,
    );
    assert_eq!(written, r#""InvalidTarget""#);
}

#[gpui::test]
fn a_flood_reaches_a_slow_listener_in_full(cx: &mut TestAppContext) {
    let flood = script(
        "head -c 3000000 /dev/zero | tr '\\0' x",
        "[Console]::Out.Write('x' * 3000000)",
    );
    let written = run_package(
        &r#"
const child = await processes.spawn({ FLOOD });
let bytes = 0;
let chunks = 0;
let drained;
const everything = new Promise((resolve) => { drained = resolve; });
child.onStdout(async (chunk) => {
  bytes += chunk.length;
  chunks++;
  await Promise.resolve();
  if (bytes === 3000000) drained();
});
await everything;
const exit = await child.exited;
await answer({ exit, bytes, chunks });
"#
        .replace("FLOOD", &flood),
        &["process"],
        cx,
    );
    let result: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert_eq!(result["bytes"], 3_000_000);
    assert_eq!(result["exit"]["exitCode"], 0);
    assert!(result["chunks"].as_u64().unwrap() > 1);
}

#[gpui::test]
fn kill_signals_the_process(cx: &mut TestAppContext) {
    let written = run_package(
        &r#"
const child = await processes.spawn({ SLEEPER });
await child.kill("SIGTERM");
await answer(await child.exited);
"#
        .replace("SLEEPER", &sleeper()),
        &["process"],
        cx,
    );
    // Windows has no signals: killing the process tree ends it with code 1.
    assert_eq!(
        written,
        if cfg!(unix) {
            r#"{"exitCode":null,"signal":"SIGTERM"}"#
        } else {
            r#"{"exitCode":1,"signal":null}"#
        }
    );
}

/// A package that starts `sleep` through a shell that records its pid, so the
/// tests can look for the process.
fn start_sleeper(cx: &mut TestAppContext) -> (Loaded, std::path::PathBuf, tempfile::TempDir) {
    let marker = tempfile::tempdir().unwrap();
    let pid_file = marker.path().join("pid");
    let main = format!(
        r#"import {{ processes }} from "knot";
await processes.spawn({{ {} }});
"#,
        sleeper_script(&pid_file)
    );
    let loaded = load(&main, &["process"], cx);
    (loaded, pid_file, marker)
}

/// The pids the sleeper recorded, once all of them are there.
fn recorded_pids(pid_file: &Path, cx: &mut TestAppContext) -> Vec<i32> {
    let expected = if cfg!(unix) { 1 } else { 2 };
    let mut pids = Vec::new();
    crate::test_support::wait_until(cx, |_| {
        pids = std::fs::read_to_string(pid_file)
            .map(|text| text.lines().filter_map(|l| l.trim().parse().ok()).collect())
            .unwrap_or_default();
        pids.len() == expected
    });
    pids
}

/// The pid of the shell the sleeper started.
pub(super) fn recorded_pid(pid_file: &Path, cx: &mut TestAppContext) -> i32 {
    recorded_pids(pid_file, cx)[0]
}

pub(super) fn is_alive(pid: i32) -> bool {
    #[cfg(unix)]
    {
        // SAFETY: signal 0 only probes for the process.
        unsafe { libc::kill(pid, 0) == 0 }
    }
    #[cfg(not(unix))]
    {
        let output = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\""))
    }
}

#[gpui::test]
fn unloading_a_package_kills_its_processes_and_their_helpers(cx: &mut TestAppContext) {
    let (loaded, pid_file, _marker) = start_sleeper(cx);
    let shell = recorded_pid(&pid_file, cx);
    assert!(is_alive(shell));
    loaded
        .host
        .update(cx, |host, cx| host.unload_package_for_test(PACKAGE, cx));
    wait_for_group_to_end(&pid_file, cx);
}

/// Wait until nothing is left of the process group the sleeper recorded in
/// `pid_file`.
///
/// Killing the group is asynchronous. On Unix the shell is reaped by the host,
/// but its `sleep` child is reparented to init and stays a zombie, which
/// `killpg` still counts, until init reaps it. That can take a while under
/// load, so the group is waited for rather than checked once. On Windows the
/// shell and its helper are both waited for.
#[track_caller]
pub(super) fn wait_for_group_to_end(pid_file: &Path, cx: &mut TestAppContext) {
    let pids = recorded_pids(pid_file, cx);
    crate::test_support::wait_until(cx, |_| {
        #[cfg(unix)]
        {
            // SAFETY: signal 0 only probes for the group.
            !is_alive(pids[0]) && unsafe { libc::killpg(pids[0], 0) != 0 }
        }
        #[cfg(not(unix))]
        {
            pids.iter().all(|pid| !is_alive(*pid))
        }
    });
}

#[gpui::test]
fn restarting_a_package_kills_the_processes_of_the_old_lifecycle(cx: &mut TestAppContext) {
    let (loaded, pid_file, _marker) = start_sleeper(cx);
    let first = recorded_pid(&pid_file, cx);
    std::fs::remove_file(&pid_file).unwrap();
    let outcome = Arc::new(Mutex::new(None));
    let sink = outcome.clone();
    cx.update(|cx| {
        loaded.host.update(cx, |host, cx| {
            let task = host.restart_package(PACKAGE.into(), None, cx);
            cx.spawn(async move |_, _| *sink.lock().unwrap() = Some(task.await))
                .detach();
        })
    });
    crate::test_support::wait_until(cx, |_| outcome.lock().unwrap().is_some());
    assert_eq!(
        outcome.lock().unwrap().take().unwrap().result,
        crate::app::extensions::load::LoadResult::Loaded
    );
    let second = recorded_pid(&pid_file, cx);
    assert_ne!(first, second);
    crate::test_support::wait_until(cx, |_| !is_alive(first));
    assert!(is_alive(second));
    loaded
        .host
        .update(cx, |host, cx| host.unload_package_for_test(PACKAGE, cx));
    crate::test_support::wait_until(cx, |_| !is_alive(second));
}

#[gpui::test]
fn the_personal_config_holds_every_entitlement(cx: &mut TestAppContext) {
    let config = tempfile::tempdir().unwrap();
    let extensions = tempfile::tempdir().unwrap();
    std::fs::write(
        config.path().join("post-init.js"),
        r#"
import { processes, workbench } from "knot";
const result = await processes.run({ COMMAND });
await workbench.writeClipboardText(result.stdout);
"#
        .replace("COMMAND", &say("config")),
    )
    .unwrap();
    install_globals(cx);
    install_launch_gate(cx);
    let host = cx.update(crate::app::extensions::host::install);
    host.update(cx, |host, cx| {
        host.start_product_startup(
            Ok(config.path().to_path_buf()),
            Ok(extensions.path().to_path_buf()),
            cx,
        )
    });
    assert!(wait_for_product_startup(cx));
    assert_eq!(answer(cx), "config");
}

/// A bundled package that runs the program `command` describes and copies its
/// output to the clipboard.
fn bundled_runner(command: &str) -> &'static [knot_bundled::BundledSource] {
    let main = r#"import { processes, workbench } from "knot";
const result = await processes.run({ COMMAND });
await workbench.writeClipboardText(result.stdout);"#
        .replace("COMMAND", command);
    // Bundled sources are static, so a test's are leaked.
    let main: &'static str = Box::leak(main.into_boxed_str());
    let sources: &'static [(&str, &str)] = Box::leak(Box::new([("dist/main.js", main)]));
    Box::leak(Box::new([knot_bundled::BundledSource {
        manifest: r#"{ "name": "@knot/runner", "apiVersion": 1, "version": "1.0.0", "main": "dist/main.js", "entitlements": ["process"] }"#,
        data: &[],
        assets: &[],
        sources,
    }]))
}

#[gpui::test]
fn a_bundled_package_that_declares_the_entitlement_may_run_programs(cx: &mut TestAppContext) {
    let extensions = tempfile::tempdir().unwrap();
    let bundled = bundled_runner(&say("bundled"));
    install_globals(cx);
    let host = cx.update(crate::app::extensions::host::install);
    let storage = tempfile::tempdir().unwrap();
    host.update(cx, |host, cx| {
        host.set_test_storage_root(storage.path().to_owned(), cx);
        host.set_bundled_packages(bundled);
        let root = extensions.path().to_owned();
        host.start_installed_extensions(root, cx);
    });
    wait_for_extension_report(&host, cx);
    assert_eq!(answer(cx), "bundled");
}

/// The options of a program that writes its `GIT_CONFIG_NOSYSTEM` to stdout.
fn say_git_isolation() -> String {
    script(
        "printf \"$GIT_CONFIG_NOSYSTEM\"",
        "[Console]::Out.Write($env:GIT_CONFIG_NOSYSTEM)",
    )
}

#[gpui::test]
fn a_process_of_a_launched_product_runs_git_isolated(cx: &mut TestAppContext) {
    let _product = TestProduct::launch(bundled_runner(&say_git_isolation()), cx);
    assert_eq!(answer(cx), "1");
}

#[gpui::test]
fn a_process_of_a_started_product_runs_git_isolated(cx: &mut TestAppContext) {
    let _product = TestProduct::start(bundled_runner(&say_git_isolation()), cx);
    assert_eq!(answer(cx), "1");
}

#[gpui::test]
fn quitting_kills_every_process(cx: &mut TestAppContext) {
    let (loaded, pid_file, _marker) = start_sleeper(cx);
    let shell = recorded_pid(&pid_file, cx);
    assert!(is_alive(shell));
    // `quit_after_storage` starts with this and then quits the application.
    loaded
        .host
        .update(cx, |host, _| host.kill_processes_for_quit());
    wait_for_group_to_end(&pid_file, cx);
}

#[gpui::test]
fn the_ended_promises_settle_after_the_last_chunk_is_handled(cx: &mut TestAppContext) {
    let written = run_package(
        &r#"
const child = await processes.spawn({ OUTPUT });
// Output is only read while a listener is attached, so with none on stderr
// its promise stays pending however long the process has been gone.
let out = "";
let handled = "";
child.onStdout(async (chunk) => {
  out += chunk;
  handled += chunk;
});
await child.exited;
await child.stdoutEnded;
let stderrEnded = false;
child.stderrEnded.then(() => { stderrEnded = true; });
// Host round trips give an unwanted settlement every chance to arrive.
for (let turn = 0; turn < 20; turn++) await workbench.writeClipboardText("");
const stderrBefore = stderrEnded ? "ended" : "pending";
let err = "";
child.onStderr((chunk) => { err += chunk; });
await child.stderrEnded;
await answer({ out, handled, stderrBefore, err });
"#
        .replace("OUTPUT", &write_both("out", "err")),
        &["process"],
        cx,
    );
    let result: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert_eq!(
        result,
        serde_json::json!({
            "out": "out",
            "handled": "out",
            "stderrBefore": "pending",
            "err": "err",
        })
    );
}

#[gpui::test]
fn the_checked_example_runs_git_and_follows_lines(cx: &mut TestAppContext) {
    let repository = tempfile::tempdir().unwrap();
    git(repository.path(), &["init", "-q"]);
    git(repository.path(), &["config", "core.fsmonitor", "false"]);
    std::fs::write(repository.path().join("new.txt"), "").unwrap();
    let uri = url::Url::from_directory_path(repository.path()).unwrap();
    // The program and arguments of `followLines`.
    let follow = if cfg!(unix) {
        format!(r#""sh", ["-c", {}]"#, json("printf 'a\nb\ntail'"))
    } else {
        let write = "$n = [char]10; [Console]::Out.Write('a' + $n + 'b' + $n + 'tail')";
        format!(
            r#""powershell", ["-NoProfile", "-Command", {}]"#,
            json(write)
        )
    };
    let extensions = tempfile::tempdir().unwrap();
    install_extension(
        extensions.path(),
        PACKAGE,
        &[],
        &[
            (
                "main.js",
                &format!(
                    r#"import {{ workbench }} from "knot";
import {{ gitStatus, followLines }} from "./processes.js";
const status = await gitStatus("{uri}");
const lines = [];
const exit = await followLines({follow}, (line) => lines.push(line), {{ addEventListener() {{}} }});
await workbench.writeClipboardText(JSON.stringify({{ status, lines, exit }}));"#
                ),
            ),
            (
                "processes.js",
                include_str!("../../../../scripts/extensions/examples/processes.js"),
            ),
        ],
    );
    declare(extensions.path(), PACKAGE, &["process"]);
    cx.update(|cx| entitlements::decide(PACKAGE, &[Entitlement::Process], Decision::Granted, cx));
    let documents = install_globals(cx);
    let host = cx.update(crate::app::extensions::host::install);
    let storage = tempfile::tempdir().unwrap();
    host.update(cx, |host, cx| {
        host.set_test_storage_root(storage.path().to_owned(), cx)
    });
    let _window = empty_product_window(&documents, cx);
    let root = extensions.path().to_owned();
    host.update(cx, |host, cx| host.start_installed_extensions(root, cx));
    wait_for_extension_report(&host, cx);
    let result: serde_json::Value = serde_json::from_str(&answer(cx)).unwrap();
    assert_eq!(result["status"], serde_json::json!(["?? new.txt"]));
    assert_eq!(result["lines"], serde_json::json!(["a", "b", "tail"]));
    assert_eq!(result["exit"]["exitCode"], 0);
}

/// The sessions of the terminals the window shows, in tab order.
fn terminal_sessions(
    window: &Entity<KnotWindow>,
    cx: &mut TestAppContext,
) -> Vec<Entity<crate::app::terminal::session::TerminalSession>> {
    cx.read(|cx| {
        let sessions = cx.global::<ApplicationTerminalSessions>().0.borrow();
        window
            .read(cx)
            .workbench
            .read(cx)
            .tab_snapshots()
            .into_iter()
            .filter_map(|tab| match tab.surface {
                TabSurfaceId::Terminal(id) => sessions.sessions.get(&id).cloned(),
                _ => None,
            })
            .collect()
    })
}

#[cfg(unix)]
#[gpui::test]
fn a_terminal_opened_with_a_command_runs_it_and_is_left_out_of_layouts(cx: &mut TestAppContext) {
    use crate::app::terminal::session::TerminalStatus;
    let main = r#"
import { commands, terminals, workbench } from "knot";
await commands.register("runner.go", async () => {
  await terminals.open();
  await terminals.open({ command: "sh", args: ["-c", "echo $KNOT_X-$SHELL_FREE; exit 3"],
    env: { KNOT_X: "x", SHELL_FREE: null }, name: "Job" });
  await terminals.open({ command: "no-such-program-anywhere" });
  await workbench.writeClipboardText("opened");
});
"#;
    let loaded = load(main, &["process"], cx);
    let go = dispatch_product_command(&loaded.window, loaded.native_window, "runner.go", cx);
    assert_eq!(wait_for_command(go, cx), CommandOutcome::Completed);
    assert_eq!(answer(cx), "opened");
    let sessions = terminal_sessions(&loaded.window, cx);
    assert_eq!(sessions.len(), 3);
    let (shell, job, missing) = (&sessions[0], &sessions[1], &sessions[2]);
    cx.read(|cx| {
        assert!(!shell.read(cx).runs_command());
        assert!(job.read(cx).runs_command());
        assert_eq!(job.read(cx).label(), "Job");
        assert!(matches!(
            missing.read(cx).status(),
            TerminalStatus::Failed(_)
        ));
        assert_eq!(missing.read(cx).label(), "no-such-program-anywhere");
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !cx.read(|cx| matches!(job.read(cx).status(), TerminalStatus::Exited(_))) {
        assert!(
            std::time::Instant::now() < deadline,
            "the command did not exit"
        );
        settle(cx);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    cx.read(|cx| {
        let text = job
            .read(cx)
            .with_terminal(|terminal| terminal.text())
            .unwrap_or_default();
        assert!(text.contains("x-"), "{text:?}");
    });
    // Only the plain shell is recorded.
    let layout = cx.read(|cx| loaded.window.read(cx).capture_layout(None, cx));
    let recorded = serde_json::to_string(&layout).unwrap();
    assert_eq!(recorded.matches("\"terminal\"").count(), 1, "{recorded}");
    for session in sessions {
        session.update(cx, |session, cx| session.close(cx));
    }
}

#[gpui::test]
fn opening_a_terminal_with_a_command_needs_the_entitlement(cx: &mut TestAppContext) {
    let main = r#"
import { commands, terminals, workbench } from "knot";
await commands.register("runner.go", async () => {
  let code = "none";
  try { await terminals.open({ command: "true" }); } catch (error) { code = error.code; }
  await terminals.open();
  await workbench.writeClipboardText(code);
});
"#;
    let loaded = load(main, &[], cx);
    let go = dispatch_product_command(&loaded.window, loaded.native_window, "runner.go", cx);
    assert_eq!(wait_for_command(go, cx), CommandOutcome::Completed);
    assert_eq!(answer(cx), "EntitlementNotDeclared");
    assert_eq!(terminal_sessions(&loaded.window, cx).len(), 1);
}

#[cfg(unix)]
#[gpui::test]
fn a_key_reuses_the_command_terminal_of_the_window(cx: &mut TestAppContext) {
    use crate::app::terminal::session::TerminalStatus;
    let main = r#"
import { commands, terminals } from "knot";
const run = (script, extra = {}) => terminals.open({ command: "sh", args: ["-c", script], key: "job", ...extra });
await commands.register("runner.long", async () => { await run("echo first; sleep 30"); });
await commands.register("runner.clear", async () => { await run("echo second"); });
await commands.register("runner.append", async () => { await run("echo third", { append: true }); });
await commands.register("runner.other", async () => { await terminals.open({ command: "sh", args: ["-c", "echo other"], key: "other" }); });
"#;
    let loaded = load(main, &["process"], cx);
    let go = |name: &'static str, cx: &mut TestAppContext| {
        let run = dispatch_product_command(&loaded.window, loaded.native_window, name, cx);
        assert_eq!(wait_for_command(run, cx), CommandOutcome::Completed);
    };
    let text = |session: &Entity<crate::app::terminal::session::TerminalSession>,
                cx: &mut TestAppContext| {
        cx.read(|cx| {
            session
                .read(cx)
                .with_terminal(|terminal| terminal.text())
                .unwrap_or_default()
        })
    };
    let wait = |session: &Entity<crate::app::terminal::session::TerminalSession>,
                needle: &str,
                cx: &mut TestAppContext| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !text(session, cx).contains(needle) {
            assert!(std::time::Instant::now() < deadline, "no {needle:?}");
            settle(cx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };

    go("runner.long", cx);
    let sessions = terminal_sessions(&loaded.window, cx);
    assert_eq!(sessions.len(), 1);
    let session = sessions[0].clone();
    wait(&session, "first", cx);
    cx.read(|cx| assert_eq!(session.read(cx).status(), TerminalStatus::Running));

    // The running process is killed and the output starts over.
    go("runner.clear", cx);
    assert_eq!(terminal_sessions(&loaded.window, cx).len(), 1);
    wait(&session, "second", cx);
    let cleared = text(&session, cx);
    assert!(!cleared.contains("first"), "{cleared:?}");

    // A different key opens another tab.
    go("runner.other", cx);
    assert_eq!(terminal_sessions(&loaded.window, cx).len(), 2);

    // `append` keeps the old output above a divider.
    go("runner.append", cx);
    assert_eq!(terminal_sessions(&loaded.window, cx).len(), 2);
    wait(&session, "third", cx);
    let appended = text(&session, cx);
    let second = appended.find("second").expect("old output kept");
    let divider = appended.find("---").expect("divider");
    let third = appended.find("third").expect("new output");
    assert!(second < divider && divider < third, "{appended:?}");

    // Once the terminal is gone the key opens a new tab.
    let id = cx.read(|cx| {
        let sessions = cx.global::<ApplicationTerminalSessions>().0.borrow();
        sessions
            .sessions
            .iter()
            .find(|(_, candidate)| **candidate == session)
            .map(|(id, _)| *id)
            .unwrap()
    });
    loaded
        .window
        .update(cx, |window, cx| window.close_terminal(id, cx));
    go("runner.clear", cx);
    let sessions = terminal_sessions(&loaded.window, cx);
    assert_eq!(sessions.len(), 2);
    assert!(sessions.iter().all(|candidate| *candidate != session));
    for session in sessions {
        session.update(cx, |session, cx| session.close(cx));
    }
}

#[cfg(windows)]
#[gpui::test]
fn windows_verbatim_arguments_preserve_cmd_quoting(cx: &mut TestAppContext) {
    use crate::app::terminal::session::TerminalStatus;
    let main = r#"
import { commands, processes, terminals, workbench } from "knot";
await commands.register("runner.go", async () => {
  const line = '"cmd.exe" /c echo "a b"';
  const args = ["/d", "/s", "/c", `"${line}"`];
  const result = await processes.run({ command: "cmd.exe", args, windowsVerbatimArguments: true });
  await terminals.open({ command: "cmd.exe", args, windowsVerbatimArguments: true, name: "Quoted" });
  await workbench.writeClipboardText(JSON.stringify(result));
});
"#;
    let loaded = load(main, &["process"], cx);
    let go = dispatch_product_command(&loaded.window, loaded.native_window, "runner.go", cx);
    assert_eq!(wait_for_command(go, cx), CommandOutcome::Completed);
    let result: serde_json::Value = serde_json::from_str(&answer(cx)).unwrap();
    assert_eq!(result["exitCode"], 0);
    assert_eq!(result["stdout"].as_str().unwrap().trim(), r#""a b""#);

    let sessions = terminal_sessions(&loaded.window, cx);
    assert_eq!(sessions.len(), 1);
    let session = &sessions[0];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !cx.read(|cx| matches!(session.read(cx).status(), TerminalStatus::Exited(_))) {
        assert!(
            std::time::Instant::now() < deadline,
            "the command did not exit"
        );
        settle(cx);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    cx.read(|cx| {
        let text = session
            .read(cx)
            .with_terminal(|terminal| terminal.text())
            .unwrap_or_default();
        assert!(text.contains(r#""a b""#), "{text:?}");
    });
    for session in sessions {
        session.update(cx, |session, cx| session.close(cx));
    }
}
