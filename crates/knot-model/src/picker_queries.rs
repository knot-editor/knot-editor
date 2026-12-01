//! The last query each kind of picker held in each workspace, which the
//! picker reopens with.
//!
//! A workspace is named by its roots and a picker kind by its title.
//! Remembering an empty query forgets the entry.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::workspace::WorkspaceSnapshot;

/// The key a workspace's remembered queries live under: its root URIs in
/// order, or `None` for a workspace without roots.
pub fn workspace_key(workspace: &WorkspaceSnapshot) -> Option<String> {
    let roots = workspace.roots();
    (!roots.is_empty()).then(|| {
        roots
            .iter()
            .map(|root| root.uri.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    })
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct PickerQueries {
    /// Workspace key, then picker title, to the last query.
    queries: BTreeMap<String, BTreeMap<String, String>>,
}

impl PickerQueries {
    pub fn get(&self, workspace: &str, picker: &str) -> Option<&str> {
        self.queries.get(workspace)?.get(picker).map(String::as_str)
    }

    /// Remember `query` for the picker, or forget it when empty. Returns
    /// whether anything changed.
    pub fn set(&mut self, workspace: &str, picker: &str, query: &str) -> bool {
        if query.is_empty() {
            let Some(pickers) = self.queries.get_mut(workspace) else {
                return false;
            };
            let removed = pickers.remove(picker).is_some();
            if pickers.is_empty() {
                self.queries.remove(workspace);
            }
            return removed;
        }
        let pickers = self.queries.entry(workspace.to_owned()).or_default();
        if pickers.get(picker).is_some_and(|known| known == query) {
            return false;
        }
        pickers.insert(picker.to_owned(), query.to_owned());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_are_kept_per_workspace_and_picker() {
        let mut queries = PickerQueries::default();
        assert!(queries.set("a", "Go to File", "main"));
        assert!(queries.set("a", "Search commands", "save"));
        assert!(queries.set("b", "Go to File", "lib"));
        assert_eq!(queries.get("a", "Go to File"), Some("main"));
        assert_eq!(queries.get("a", "Search commands"), Some("save"));
        assert_eq!(queries.get("b", "Go to File"), Some("lib"));
        assert_eq!(queries.get("b", "Search commands"), None);
        assert_eq!(queries.get("c", "Go to File"), None);
    }

    #[test]
    fn an_unchanged_query_reports_no_change() {
        let mut queries = PickerQueries::default();
        assert!(queries.set("a", "p", "x"));
        assert!(!queries.set("a", "p", "x"));
        assert!(queries.set("a", "p", "y"));
    }

    #[test]
    fn an_empty_query_forgets_the_entry() {
        let mut queries = PickerQueries::default();
        assert!(!queries.set("a", "p", ""));
        queries.set("a", "p", "x");
        assert!(queries.set("a", "p", ""));
        assert_eq!(queries, PickerQueries::default());
    }
}
