//! The commands the lines of a generated buffer run when activated.
//!
//! A package that replaces a read-only buffer's text gives, with the text, the
//! command each line runs: a click on the line or Enter with the caret on it.
//! The actions sit beside the buffer, keyed by line, and a replacement
//! replaces them whole; since only the owner changes a read-only buffer's
//! text, lines never move under them.

use knot_protocol::ContributionCommand;

/// The command of each line of one buffer's text; lines past the last entry
/// have none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineActions(Vec<Option<ContributionCommand>>);

impl LineActions {
    /// The actions of a text's lines, from its first line on.
    pub fn new(mut actions: Vec<Option<ContributionCommand>>) -> Self {
        while actions.last().is_some_and(Option::is_none) {
            actions.pop();
        }
        Self(actions)
    }

    /// The command line `line` runs, if it has one.
    pub fn get(&self, line: usize) -> Option<&ContributionCommand> {
        self.0.get(line)?.as_ref()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_entry_is_the_command_of_its_line() {
        let actions = LineActions::new(vec![None, Some("open".into()), Some("close".into())]);
        assert_eq!(actions.get(0), None);
        assert_eq!(actions.get(1).unwrap().name, "open");
        assert_eq!(actions.get(2).unwrap().name, "close");
        // Lines past the list have none.
        assert_eq!(actions.get(3), None);
        assert_eq!(actions.get(100), None);
    }

    #[test]
    fn a_list_of_only_nulls_is_empty() {
        assert!(LineActions::new(vec![None; 3]).is_empty());
    }
}
