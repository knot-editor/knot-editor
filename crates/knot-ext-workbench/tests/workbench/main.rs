//! The bundled workbench packages (projects, chrome, Search Everywhere, themes, keymaps), run in the real editor.

mod bookmarks;
mod chrome;
mod explorer;
mod find;
mod keymaps;
mod notifications;
mod outline;
mod project_inference;
mod project_sessions;
mod project_settings;
mod projects;
mod search;
mod search_everywhere;
mod tasks;
mod themes;
mod welcome;
mod word_highlight;
mod words;

mod bundled {
    pub const PACKAGES: &[knot_bundled::BundledSource] = knot_ext_workbench::PACKAGES;

    /// The packages named `names`, for a test that exercises only those.
    pub fn only(names: &[&str]) -> &'static [knot_bundled::BundledSource] {
        let chosen: Vec<_> = PACKAGES
            .iter()
            .filter(|package| {
                names
                    .iter()
                    .any(|name| package.manifest.contains(&format!("\"name\": \"{name}\"")))
            })
            .copied()
            .collect();
        assert_eq!(chosen.len(), names.len(), "unknown package in {names:?}");
        Box::leak(chosen.into_boxed_slice())
    }
}
