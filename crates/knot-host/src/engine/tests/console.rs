use super::*;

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
    let captured = CapturedLog::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(captured.writer())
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
    let text = captured.text();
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
