use super::*;

fn entry(name: Option<&str>, directory: &str, result: LoadResult) -> LoadEntry {
    LoadEntry {
        directory: PathBuf::from(directory),
        name: name.map(str::to_owned),
        result,
    }
}

fn snapshot(state: StartupState, entries: Vec<LoadEntry>) -> StartupReportSnapshot {
    StartupReportSnapshot {
        root: PathBuf::from("/extensions"),
        state,
        report: LoadReport { entries },
    }
}

#[test]
fn a_complete_report_lists_each_entry_in_order_with_its_cause() {
    let snapshot = snapshot(
        StartupState::Complete,
        vec![
            entry(Some("@knot/vim"), "/extensions/vim", LoadResult::Loaded),
            entry(
                Some("@example/denied"),
                "/extensions/denied",
                LoadResult::NotLoaded("process access denied".into()),
            ),
            entry(
                Some("@example/bad"),
                "/extensions/bad",
                LoadResult::Failed("activate threw".into()),
            ),
            entry(
                None,
                "/extensions/broken",
                LoadResult::Failed("invalid manifest".into()),
            ),
        ],
    );
    assert_eq!(
        render_startup_report(Some(&snapshot), &[]),
        "Installed extensions: /extensions\n\
         \n\
         Loaded: @knot/vim\n  /extensions/vim\n\
         Not loaded: @example/denied\n  /extensions/denied\n  process access denied\n\
         Failed: @example/bad\n  /extensions/bad\n  activate threw\n\
         Failed: <invalid package>\n  /extensions/broken\n  invalid manifest\n"
    );
}

#[test]
fn an_unfinished_startup_says_so() {
    assert_eq!(
        render_startup_report(Some(&snapshot(StartupState::Scanning, Vec::new())), &[]),
        "Installed extensions: /extensions\nStatus: scanning\n"
    );
    let loading = snapshot(
        StartupState::Loading,
        vec![entry(
            Some("@knot/vim"),
            "/extensions/vim",
            LoadResult::Loaded,
        )],
    );
    assert_eq!(
        render_startup_report(Some(&loading), &[]),
        "Installed extensions: /extensions\n\
         Status: loading — later entries pending\n\
         \n\
         Loaded: @knot/vim\n  /extensions/vim\n"
    );
}

#[test]
fn a_complete_scan_without_packages_says_there_are_none() {
    assert_eq!(
        render_startup_report(Some(&snapshot(StartupState::Complete, Vec::new())), &[]),
        "Installed extensions: /extensions\n\nNo installed extensions\n"
    );
}

#[test]
fn setting_warnings_follow_the_entries_only_when_present() {
    let snapshot = snapshot(
        StartupState::Complete,
        vec![entry(
            Some("@knot/vim"),
            "/extensions/vim",
            LoadResult::Loaded,
        )],
    );
    assert_eq!(
        render_startup_report(
            Some(&snapshot),
            &["editor.tabSize: expected a number".into()]
        ),
        "Installed extensions: /extensions\n\
         \n\
         Loaded: @knot/vim\n  /extensions/vim\n\
         \n\
         Setting warnings\n  editor.tabSize: expected a number\n"
    );
}

#[test]
fn a_missing_scan_says_so() {
    assert_eq!(
        render_startup_report(None, &[]),
        "No installed extension scan\n"
    );
}
