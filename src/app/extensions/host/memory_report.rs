//! The report of Show Extension Memory.

use super::*;

/// The process's resident size and each live lifecycle's heap, one list item
/// per lifecycle sorted by name, as Markdown for Show Extension Memory.
pub(crate) fn memory_report(cx: &App) -> String {
    pub(super) fn mib(bytes: u64) -> String {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    }
    let resident =
        knot_host::pool::process_resident_bytes().map_or_else(|| "unavailable".into(), mib);
    let mut report = format!("# Extension memory\n\nProcess resident size: {resident}\n");
    let Some(host) = entity(cx) else {
        return report;
    };
    let host = host.read(cx);
    let mut lines = host
        .pool
        .heap_usage()
        .into_iter()
        .map(|(key, usage)| {
            let label = lifecycle_label(key.extension, key.lifecycle, cx)
                .unwrap_or_else(|| format!("{:?}", key.extension));
            let usage = usage.map_or_else(
                || "running a turn".into(),
                |usage| {
                    format!(
                        "{} used of {}, {} external",
                        mib(usage.used as u64),
                        mib(usage.total as u64),
                        mib(usage.external as u64)
                    )
                },
            );
            format!("- {label}: {usage}")
        })
        .collect::<Vec<_>>();
    lines.sort();
    report.push('\n');
    for line in lines {
        report.push_str(&line);
        report.push('\n');
    }
    report
}
