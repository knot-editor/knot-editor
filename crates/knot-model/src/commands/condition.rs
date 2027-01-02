//! Command availability: a condition of key-context, view-kind, language,
//! and resource-kind terms, and the scope it is evaluated against.

use std::sync::Arc;

use knot_protocol::{
    CommandResourceKind, ExtensionKey,
    arguments::{ArgumentValue, NamedTypes, ValueReader},
    declarations::DecodeError,
};

use crate::folder_config::OwnerScope;
use crate::resource::ResourceUri;

/// The key contexts one scope holds, each owned by a lifecycle or, with no
/// owner, by Knot itself.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KeyContexts {
    entries: Vec<(Option<ExtensionKey>, Arc<str>)>,
}

impl KeyContexts {
    /// Set or clear `owner`'s key context `name`. Owners hold their contexts
    /// independently, so one clearing a name leaves another's. Returns
    /// whether the set of names in effect may have changed.
    pub fn set(&mut self, owner: Option<ExtensionKey>, name: &str, active: bool) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|(key, context)| *key != owner || context.as_ref() != name);
        let removed = self.entries.len() != before;
        if active {
            self.entries.push((owner, Arc::from(name)));
        }
        active != removed
    }

    /// Clear every context `owner` set; true when it had any.
    pub fn remove_owner(&mut self, owner: Option<ExtensionKey>) -> bool {
        let before = self.entries.len();
        self.entries.retain(|(key, _)| *key != owner);
        self.entries.len() != before
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries
            .iter()
            .any(|(_, context)| context.as_ref() == name)
    }
}

/// What a condition is evaluated against: the focused view's kind and live
/// contexts, the language of the editor it targets, the kind that all the
/// resources the command acts on share, and the keys of its window and the application. The
/// window's roots and the owner scope decide which owners' commands show.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ContextScope {
    pub view: Option<String>,
    pub view_contexts: Vec<String>,
    pub language: Option<String>,
    pub resource: Option<CommandResourceKind>,
    pub window: KeyContexts,
    pub application: KeyContexts,
    pub roots: Vec<ResourceUri>,
    pub owners: OwnerScope,
}

impl ContextScope {
    /// Whether what `owner` registered shows here; with no owner, Knot's own
    /// does.
    pub fn admits(&self, owner: Option<ExtensionKey>) -> bool {
        owner.is_none_or(|owner| self.owners.visible_in(owner, &self.roots))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Subject {
    Key(String),
    View(String),
    Language(String),
    Resource(CommandResourceKind),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Term {
    subject: Subject,
    negated: bool,
}

/// Terms that must all hold. A term is a key context name, `!name`,
/// `view:<kind>`, `!view:<kind>`, `language:<id>`, `!language:<id>`,
/// `resource:<kind>`, or `!resource:<kind>`, a resource kind being `file`,
/// `folder`, or `root`. The empty condition always holds.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Condition {
    terms: Vec<Term>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConditionError(pub String);

impl std::fmt::Display for ConditionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "invalid condition term {:?}", self.0)
    }
}

impl std::error::Error for ConditionError {}

/// A condition travels as the list of its terms.
impl ArgumentValue for Condition {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        let terms = Vec::<String>::decode(reader)?;
        terms
            .iter()
            .enumerate()
            .map(|(index, term)| {
                Self::parse_term(term).map_err(|_| {
                    DecodeError::out_of_range("must be a valid condition term")
                        .within(&format!("[{index}]"))
                })
            })
            .collect::<Result<_, _>>()
            .map(|terms| Self { terms })
    }

    fn typescript(types: &mut NamedTypes) -> String {
        Vec::<String>::typescript(types)
    }
}

impl Condition {
    pub fn parse<S: AsRef<str>>(terms: &[S]) -> Result<Self, ConditionError> {
        terms
            .iter()
            .map(|term| Self::parse_term(term.as_ref()))
            .collect::<Result<Vec<_>, _>>()
            .map(|terms| Self { terms })
    }

    fn parse_term(text: &str) -> Result<Term, ConditionError> {
        let error = || ConditionError(text.to_owned());
        let (negated, name) = match text.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let subject = if let Some(kind) = name.strip_prefix("view:") {
            Subject::View(kind.to_owned())
        } else if let Some(id) = name.strip_prefix("language:") {
            Subject::Language(id.to_owned())
        } else if let Some(kind) = name.strip_prefix("resource:") {
            Subject::Resource(match kind {
                "file" => CommandResourceKind::File,
                "folder" => CommandResourceKind::Folder,
                "root" => CommandResourceKind::Root,
                _ => return Err(error()),
            })
        } else {
            Subject::Key(name.to_owned())
        };
        if let Subject::View(text) | Subject::Language(text) | Subject::Key(text) = &subject
            && !is_name(text)
        {
            return Err(error());
        }
        Ok(Term { subject, negated })
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    pub fn holds(&self, scope: &ContextScope) -> bool {
        self.terms.iter().all(|term| {
            let present = match &term.subject {
                Subject::View(kind) => scope.view.as_deref() == Some(kind),
                Subject::Language(id) => scope.language.as_deref() == Some(id),
                Subject::Resource(kind) => scope.resource == Some(*kind),
                Subject::Key(name) => {
                    scope.application.contains(name)
                        || scope.window.contains(name)
                        || scope.view_contexts.iter().any(|context| context == name)
                }
            };
            present != term.negated
        })
    }
}

/// Key context and view-kind names are nonempty runs of letters, digits, and
/// `.`, `-`, `_`, `:`.
fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use knot_protocol::{ExtensionId, ExtensionLifecycleId};

    fn condition(terms: &[&str]) -> Condition {
        Condition::parse(terms).unwrap()
    }

    #[test]
    fn terms_are_names_negations_and_view_kinds() {
        assert!(Condition::parse::<&str>(&[]).unwrap().is_empty());
        assert!(!condition(&["a", "!b", "view:editor", "!view:terminal"]).is_empty());
        assert!(!condition(&["language:markdown", "!language:rust"]).is_empty());
        for bad in [
            "",
            "!",
            "view:",
            "!view:",
            "language:",
            "!language:",
            "resource:",
            "resource:files",
            "!resource:tab",
            "a b",
            "a||b",
            "a=1",
            "!!a",
        ] {
            assert_eq!(
                Condition::parse(&[bad]),
                Err(ConditionError(bad.to_owned()))
            );
        }
    }

    #[test]
    fn an_empty_condition_always_holds() {
        assert!(Condition::default().holds(&ContextScope::default()));
    }

    #[test]
    fn a_key_holds_in_any_of_the_three_scopes() {
        let wanted = condition(&["on"]);
        let mut scope = ContextScope::default();
        assert!(!wanted.holds(&scope));
        scope.view_contexts.push("on".into());
        assert!(wanted.holds(&scope));

        let mut scope = ContextScope::default();
        scope.window.set(None, "on", true);
        assert!(wanted.holds(&scope));

        let mut scope = ContextScope::default();
        scope.application.set(None, "on", true);
        assert!(wanted.holds(&scope));
    }

    #[test]
    fn negation_and_conjunction() {
        let mut scope = ContextScope::default();
        scope.window.set(None, "a", true);
        assert!(condition(&["a", "!b"]).holds(&scope));
        assert!(!condition(&["a", "b"]).holds(&scope));
        scope.application.set(None, "b", true);
        assert!(!condition(&["a", "!b"]).holds(&scope));
        assert!(condition(&["a", "b"]).holds(&scope));
    }

    #[test]
    fn view_terms_match_the_focused_view_kind() {
        let mut scope = ContextScope::default();
        assert!(!condition(&["view:editor"]).holds(&scope));
        assert!(condition(&["!view:editor"]).holds(&scope));
        scope.view = Some("editor".into());
        assert!(condition(&["view:editor"]).holds(&scope));
        assert!(!condition(&["!view:editor"]).holds(&scope));
        assert!(!condition(&["view:terminal"]).holds(&scope));
        // A key named like a view kind is not the view.
        assert!(!condition(&["editor"]).holds(&scope));
    }

    #[test]
    fn language_terms_match_the_targeted_editor_language() {
        let mut scope = ContextScope::default();
        assert!(!condition(&["language:markdown"]).holds(&scope));
        assert!(condition(&["!language:markdown"]).holds(&scope));
        scope.language = Some("markdown".into());
        assert!(condition(&["language:markdown"]).holds(&scope));
        assert!(!condition(&["!language:markdown"]).holds(&scope));
        assert!(!condition(&["language:rust"]).holds(&scope));
        // A key named like the language is not the language.
        assert!(!condition(&["markdown"]).holds(&scope));
    }

    #[test]
    fn resource_terms_match_the_kind_of_the_targeted_resource() {
        let mut scope = ContextScope::default();
        assert!(!condition(&["resource:file"]).holds(&scope));
        assert!(condition(&["!resource:file"]).holds(&scope));
        scope.resource = Some(CommandResourceKind::Folder);
        assert!(condition(&["resource:folder"]).holds(&scope));
        assert!(condition(&["!resource:file", "!resource:root"]).holds(&scope));
        assert!(!condition(&["resource:root"]).holds(&scope));
        scope.resource = Some(CommandResourceKind::Root);
        assert!(condition(&["resource:root", "!resource:folder"]).holds(&scope));
    }

    #[test]
    fn owners_hold_their_keys_independently() {
        let first = Some(ExtensionKey::new(
            ExtensionId::new(1),
            ExtensionLifecycleId::new(1),
        ));
        let second = Some(ExtensionKey::new(
            ExtensionId::new(2),
            ExtensionLifecycleId::new(1),
        ));
        let mut keys = KeyContexts::default();
        assert!(keys.set(first, "on", true));
        assert!(keys.set(second, "on", true));
        assert!(keys.set(first, "on", false));
        assert!(keys.contains("on"));
        assert!(!keys.set(first, "on", false));
        assert!(keys.remove_owner(second));
        assert!(!keys.contains("on"));
        assert!(!keys.remove_owner(second));
    }
}
