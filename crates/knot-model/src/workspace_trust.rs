//! Folder trust decisions.
//!
//! A decision is stored on a normalized folder URI and covers every folder
//! below it; the nearest decided ancestor wins. Trust is consent that
//! packages read and honor, not a sandbox.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::resource::ResourceUri;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TrustDecision {
    Trusted,
    Denied,
}

/// Every recorded decision, by folder URI.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct WorkspaceTrust {
    folders: BTreeMap<String, TrustDecision>,
}

/// The identity of `folder`: its URI without a trailing slash, so
/// `file:///a/` and `file:///a` are one folder.
pub fn folder_key(folder: &ResourceUri) -> String {
    let text = folder.to_string();
    if folder.as_url().path() == "/" {
        text
    } else {
        text.trim_end_matches('/').to_owned()
    }
}

impl WorkspaceTrust {
    /// The decision covering `folder`: its own, or the nearest ancestor's.
    pub fn decision_for(&self, folder: &ResourceUri) -> Option<TrustDecision> {
        let mut current = Some(folder.clone());
        while let Some(uri) = current {
            if let Some(decision) = self.folders.get(&folder_key(&uri)) {
                return Some(*decision);
            }
            current = uri.parent();
        }
        None
    }

    pub fn is_trusted(&self, folder: &ResourceUri) -> bool {
        self.decision_for(folder) == Some(TrustDecision::Trusted)
    }

    /// Record `decision` on `folder`, replacing its earlier one.
    pub fn decide(&mut self, folder: &ResourceUri, decision: TrustDecision) {
        self.folders.insert(folder_key(folder), decision);
    }

    /// Switch the decision stored on `folder` itself between trusted and
    /// denied; whether it had one.
    pub fn toggle(&mut self, folder: &ResourceUri) -> bool {
        let Some(decision) = self.folders.get_mut(&folder_key(folder)) else {
            return false;
        };
        *decision = match decision {
            TrustDecision::Trusted => TrustDecision::Denied,
            TrustDecision::Denied => TrustDecision::Trusted,
        };
        true
    }

    /// Drop the decision stored on `folder` itself; whether there was one.
    pub fn forget(&mut self, folder: &ResourceUri) -> bool {
        self.folders.remove(&folder_key(folder)).is_some()
    }

    /// The stored decisions, in folder URI order.
    pub fn decisions(&self) -> impl Iterator<Item = (&str, TrustDecision)> {
        self.folders
            .iter()
            .map(|(folder, decision)| (folder.as_str(), *decision))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uri(text: &str) -> ResourceUri {
        ResourceUri::parse(text).unwrap()
    }

    #[test]
    fn a_decision_covers_the_folder_and_everything_below() {
        let mut trust = WorkspaceTrust::default();
        assert_eq!(trust.decision_for(&uri("file:///src/app")), None);
        trust.decide(&uri("file:///src"), TrustDecision::Trusted);
        assert!(trust.is_trusted(&uri("file:///src")));
        assert!(trust.is_trusted(&uri("file:///src/app/deep/er")));
        assert_eq!(trust.decision_for(&uri("file:///srcs")), None);
        assert_eq!(trust.decision_for(&uri("file:///")), None);
    }

    #[test]
    fn the_nearest_decided_ancestor_wins() {
        let mut trust = WorkspaceTrust::default();
        trust.decide(&uri("file:///src"), TrustDecision::Trusted);
        trust.decide(&uri("file:///src/vendor-drop"), TrustDecision::Denied);
        assert!(trust.is_trusted(&uri("file:///src/app")));
        assert_eq!(
            trust.decision_for(&uri("file:///src/vendor-drop/x")),
            Some(TrustDecision::Denied)
        );
        assert!(!trust.is_trusted(&uri("file:///src/vendor-drop")));
    }

    #[test]
    fn a_trailing_slash_names_the_same_folder() {
        let mut trust = WorkspaceTrust::default();
        trust.decide(&uri("file:///src/app/"), TrustDecision::Trusted);
        assert!(trust.is_trusted(&uri("file:///src/app")));
        assert!(trust.forget(&uri("file:///src/app")));
        assert!(!trust.forget(&uri("file:///src/app/")));
        assert_eq!(trust.decision_for(&uri("file:///src/app")), None);
    }

    #[test]
    fn toggling_switches_only_a_stored_decision() {
        let mut trust = WorkspaceTrust::default();
        trust.decide(&uri("file:///src"), TrustDecision::Trusted);
        assert!(!trust.toggle(&uri("file:///src/app")));
        assert!(trust.toggle(&uri("file:///src/")));
        assert_eq!(
            trust.decision_for(&uri("file:///src/app")),
            Some(TrustDecision::Denied)
        );
        assert!(trust.toggle(&uri("file:///src")));
        assert!(trust.is_trusted(&uri("file:///src")));
    }

    #[test]
    fn a_decision_on_the_root_covers_every_folder() {
        let mut trust = WorkspaceTrust::default();
        trust.decide(&uri("file:///"), TrustDecision::Denied);
        assert_eq!(
            trust.decision_for(&uri("file:///a/b")),
            Some(TrustDecision::Denied)
        );
    }

    #[test]
    fn decisions_replace_and_round_trip_through_serde() {
        let mut trust = WorkspaceTrust::default();
        trust.decide(&uri("file:///a"), TrustDecision::Denied);
        trust.decide(&uri("file:///a"), TrustDecision::Trusted);
        trust.decide(&uri("file:///b"), TrustDecision::Denied);
        let json = serde_json::to_string(&trust).unwrap();
        let back: WorkspaceTrust = serde_json::from_str(&json).unwrap();
        assert_eq!(back, trust);
        assert_eq!(
            back.decisions().collect::<Vec<_>>(),
            [
                ("file:///a", TrustDecision::Trusted),
                ("file:///b", TrustDecision::Denied)
            ]
        );
    }
}
