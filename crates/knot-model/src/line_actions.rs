//! The commands the lines of a generated buffer run when activated.
//!
//! A package that replaces a read-only buffer's text gives, with the text, the
//! command each line runs: a click on the line or Enter with the caret on it.
//! The actions sit beside the buffer, keyed by line, and a replacement
//! replaces them whole; since only the owner changes a read-only buffer's
//! text, lines never move under them.

use std::collections::BTreeMap;

use knot_protocol::{CommandArgumentValue, ContributionCommand};

/// The command of each line of one buffer's text; lines past the last entry
/// have none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineActions(Vec<Option<ContributionCommand>>);

/// Line actions cannot apply to the text they came with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LineActionsError {
    /// The value is not a list of commands and nulls.
    Malformed,
    /// More entries than the text has lines.
    TooManyLines,
}

impl LineActions {
    /// Decode the list a package sent, each entry null or a
    /// `{ name, arguments }` command, for a text of `line_count` lines.
    pub fn decode(
        value: &CommandArgumentValue,
        line_count: usize,
    ) -> Result<Self, LineActionsError> {
        let CommandArgumentValue::Array(entries) = value else {
            return Err(LineActionsError::Malformed);
        };
        if entries.len() > line_count {
            return Err(LineActionsError::TooManyLines);
        }
        let mut actions = entries
            .iter()
            .map(|entry| match entry {
                CommandArgumentValue::Null => Ok(None),
                CommandArgumentValue::Object(command) => decode_command(command).map(Some),
                _ => Err(LineActionsError::Malformed),
            })
            .collect::<Result<Vec<_>, _>>()?;
        while actions.last().is_some_and(Option::is_none) {
            actions.pop();
        }
        Ok(Self(actions))
    }

    /// The command line `line` runs, if it has one.
    pub fn get(&self, line: usize) -> Option<&ContributionCommand> {
        self.0.get(line)?.as_ref()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

fn decode_command(
    command: &BTreeMap<String, CommandArgumentValue>,
) -> Result<ContributionCommand, LineActionsError> {
    let Some(CommandArgumentValue::String(name)) = command.get("name") else {
        return Err(LineActionsError::Malformed);
    };
    let arguments = match command.get("arguments") {
        None | Some(CommandArgumentValue::Null) => BTreeMap::new(),
        Some(CommandArgumentValue::Object(arguments)) => arguments.clone(),
        Some(_) => return Err(LineActionsError::Malformed),
    };
    Ok(ContributionCommand {
        name: name.clone(),
        arguments,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(name: &str, id: f64) -> CommandArgumentValue {
        CommandArgumentValue::Object(BTreeMap::from([
            ("name".to_owned(), CommandArgumentValue::String(name.into())),
            (
                "arguments".to_owned(),
                CommandArgumentValue::Object(BTreeMap::from([(
                    "id".to_owned(),
                    CommandArgumentValue::Number(id),
                )])),
            ),
        ]))
    }

    #[test]
    fn each_entry_is_the_command_of_its_line() {
        let value = CommandArgumentValue::Array(vec![
            CommandArgumentValue::Null,
            command("open", 1.),
            command("open", 2.),
        ]);
        let actions = LineActions::decode(&value, 4).unwrap();
        assert_eq!(actions.get(0), None);
        let second = actions.get(1).unwrap();
        assert_eq!(second.name, "open");
        assert_eq!(second.arguments["id"], CommandArgumentValue::Number(1.));
        assert_eq!(
            actions.get(2).unwrap().arguments["id"],
            CommandArgumentValue::Number(2.)
        );
        // Lines past the list have none.
        assert_eq!(actions.get(3), None);
        assert_eq!(actions.get(100), None);
    }

    #[test]
    fn a_command_without_arguments_has_an_empty_object() {
        let value = CommandArgumentValue::Array(vec![CommandArgumentValue::Object(
            BTreeMap::from([("name".to_owned(), CommandArgumentValue::String("go".into()))]),
        )]);
        let actions = LineActions::decode(&value, 1).unwrap();
        assert!(actions.get(0).unwrap().arguments.is_empty());
    }

    #[test]
    fn a_list_of_only_nulls_is_empty() {
        let value = CommandArgumentValue::Array(vec![CommandArgumentValue::Null; 3]);
        assert!(LineActions::decode(&value, 3).unwrap().is_empty());
    }

    #[test]
    fn more_entries_than_lines_or_a_malformed_entry_is_refused() {
        let value = CommandArgumentValue::Array(vec![command("open", 1.); 3]);
        assert_eq!(
            LineActions::decode(&value, 2),
            Err(LineActionsError::TooManyLines)
        );
        for value in [
            CommandArgumentValue::Null,
            CommandArgumentValue::Array(vec![CommandArgumentValue::String("open".into())]),
            CommandArgumentValue::Array(vec![CommandArgumentValue::Object(BTreeMap::new())]),
            CommandArgumentValue::Array(vec![CommandArgumentValue::Object(BTreeMap::from([
                (
                    "name".to_owned(),
                    CommandArgumentValue::String("open".into()),
                ),
                ("arguments".to_owned(), CommandArgumentValue::Number(1.)),
            ]))]),
        ] {
            assert_eq!(
                LineActions::decode(&value, 5),
                Err(LineActionsError::Malformed)
            );
        }
    }
}
