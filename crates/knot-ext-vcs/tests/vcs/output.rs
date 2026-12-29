//! The Version Control output over the fake backend.
use gpui::TestAppContext;
use serde_json::json;

use super::fake::Repository;
use knot::test_support::CommandOutcome;

const OUTPUT: &str = "vcs.output";

/// Reports that `backend` ran `command`.
fn log(repository: &Repository, backend: &str, command: &str, cx: &mut TestAppContext) {
    let entry = json!({
        "backend": backend,
        "repository": "file:///work",
        "command": command,
        "output": "",
        "failed": false,
    });
    assert_eq!(
        repository
            .window
            .run_command_json("test.vcs.log", entry, cx),
        CommandOutcome::Completed
    );
}

fn output(repository: &Repository, cx: &mut TestAppContext) -> String {
    repository.window.tool_text(OUTPUT, cx).unwrap()
}

#[gpui::test]
fn the_output_lists_the_commands_of_registered_backends_only(cx: &mut TestAppContext) {
    let repository = Repository::launch(&[], false, &[], cx);
    log(&repository, "fake", "first", cx);
    log(&repository, "other", "unknown", cx);
    log(&repository, "fake", "second", cx);
    let listed = "[fake] file:///work\n$ first\nDone\n\n[fake] file:///work\n$ second\nDone\n\n";
    assert_eq!(output(&repository, cx), listed);

    repository.run("withdraw", cx);
    log(&repository, "fake", "withdrawn", cx);
    assert_eq!(output(&repository, cx), listed);
}

#[gpui::test]
fn trace_lines_show_only_with_the_debug_setting(cx: &mut TestAppContext) {
    let repository = Repository::launch(&[], false, &[], cx);
    let trace = |message: &str, cx: &mut TestAppContext| {
        let line = json!({ "backend": "fake", "repository": "file:///work", "message": message });
        assert_eq!(
            repository
                .window
                .run_command_json("test.vcs.trace", line, cx),
            CommandOutcome::Completed
        );
    };
    trace("hidden", cx);
    assert_eq!(output(&repository, cx), "");
    repository.product.set_setting("vcs.debug", true.into(), cx);
    trace("shown", cx);
    let text = output(&repository, cx);
    assert!(text.contains(" [fake] file:///work shown\n"), "{text}");
    assert!(!text.contains("hidden"), "{text}");
}
