use super::startup::render_startup_report;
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
fn a_complete_report_groups_failures_first_with_their_causes() {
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
                LoadResult::Failed("activate threw\nat main.js:1".into()),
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
        "# Extension startup report\n\
         \n\
         Installed extensions: `/extensions`\n\
         \n\
         ## Failed\n\
         \n\
         - `@example/bad`, `/extensions/bad`\n  activate threw\n  at main.js:1\n\
         - `<invalid package>`, `/extensions/broken`\n  invalid manifest\n\
         \n\
         ## Not loaded\n\
         \n\
         - `@example/denied`, `/extensions/denied`\n  process access denied\n\
         \n\
         ## Loaded\n\
         \n\
         - `@knot/vim`, `/extensions/vim`\n"
    );
}

#[test]
fn an_unfinished_startup_says_so() {
    assert_eq!(
        render_startup_report(Some(&snapshot(StartupState::Scanning, Vec::new())), &[]),
        "# Extension startup report\n\nInstalled extensions: `/extensions`\nStatus: scanning\n"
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
        "# Extension startup report\n\
         \n\
         Installed extensions: `/extensions`\n\
         Status: loading — later entries pending\n\
         \n\
         ## Loaded\n\
         \n\
         - `@knot/vim`, `/extensions/vim`\n"
    );
}

#[test]
fn a_complete_scan_without_packages_says_there_are_none() {
    assert_eq!(
        render_startup_report(Some(&snapshot(StartupState::Complete, Vec::new())), &[]),
        "# Extension startup report\n\nInstalled extensions: `/extensions`\n\nNo installed extensions\n"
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
        "# Extension startup report\n\
         \n\
         Installed extensions: `/extensions`\n\
         \n\
         ## Loaded\n\
         \n\
         - `@knot/vim`, `/extensions/vim`\n\
         \n\
         ## Setting warnings\n\
         \n\
         - editor.tabSize: expected a number\n"
    );
}

#[test]
fn a_missing_scan_says_so() {
    assert_eq!(
        render_startup_report(None, &[]),
        "# Extension startup report\n\nNo installed extension scan\n"
    );
}
