//! What the callbacks of pickers and text fields answer: the decoding the
//! facade asks for when a callback returns, and the rules between the fields of
//! an answer or of a picker's arguments.

use std::collections::HashSet;

use crate::{
    FieldFeedback, PickerAction, PickerAnswer, PickerItem, PickerLevel, PickerRow, PickerSection,
    PickerTab,
    arguments::{ArgumentValue, ValueReader, decode_field},
    declarations::DecodeError,
};

/// One kind of answer the facade can encode.
pub(crate) struct AnswerKind {
    pub(crate) name: &'static str,
    pub(crate) typescript: fn() -> String,
    encode: fn(&mut dyn ValueReader) -> Result<String, DecodeError>,
}

const fn kind<T: ArgumentValue + serde::Serialize>(name: &'static str) -> AnswerKind {
    AnswerKind {
        name,
        typescript: T::typescript,
        encode: |reader| {
            Ok(serde_json::to_string(&T::decode(reader)?).expect("an answer is plain data"))
        },
    }
}

pub(crate) const KINDS: [AnswerKind; 3] = [
    kind::<FieldFeedback>("fieldFeedback"),
    kind::<PickerAnswer>("pickerAnswer"),
    kind::<PickerLevel>("pickerLevel"),
];

/// Decodes the current value as an answer of the kind `name`, and returns it as
/// JSON text.
pub fn encode(name: &str, reader: &mut dyn ValueReader) -> Result<String, DecodeError> {
    let kind = KINDS
        .iter()
        .find(|kind| kind.name == name)
        .ok_or(DecodeError::Type("unknown kind of answer"))?;
    (kind.encode)(reader)
}

/// An item with the fields of a row beside its own.
impl ArgumentValue for PickerRow {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        Ok(Self {
            item: ArgumentValue::decode(reader)?,
            label_matches: decode_field(reader, "labelMatches")?,
            description_matches: decode_field(reader, "descriptionMatches")?,
        })
    }

    fn typescript() -> String {
        let matches = <Option<Vec<[usize; 2]>>>::typescript();
        format!(
            "{} & {{ labelMatches?: {matches} | undefined; descriptionMatches?: {matches} | undefined }}",
            PickerItem::typescript()
        )
    }
}

impl PickerLevel {
    pub(crate) fn check(&self) -> Result<(), DecodeError> {
        check_list(
            &self.items,
            &self.tabs,
            self.initial_tab.as_deref(),
            &self.sections,
            &self.actions,
        )
    }
}

impl PickerAnswer {
    pub(crate) fn check(&self) -> Result<(), DecodeError> {
        check_unique("sections", self.sections.iter().map(|section| &section.id))?;
        let items = || self.rows.iter().map(|row| &row.item);
        check_sections("rows", items(), &self.sections)?;
        if !self.opens {
            check_no_opening("rows", items())?;
        }
        Ok(())
    }
}

/// Checks the rules between the fields that describe one list of a picker.
pub fn check_list(
    items: &[PickerItem],
    tabs: &[PickerTab],
    initial_tab: Option<&str>,
    sections: &[PickerSection],
    actions: &[PickerAction],
) -> Result<(), DecodeError> {
    check_unique("tabs", tabs.iter().map(|tab| &tab.id))?;
    if initial_tab.is_some_and(|initial| tabs.iter().all(|tab| tab.id != initial)) {
        return Err(DecodeError::invalid("must be the ID of one of the tabs").within("initialTab"));
    }
    check_unique("sections", sections.iter().map(|section| &section.id))?;
    check_sections("items", items.iter(), sections)?;
    check_unique("actions", actions.iter().map(|action| &action.id))?;
    for (index, item) in items.iter().enumerate() {
        for (position, id) in item.actions.iter().enumerate() {
            if actions.iter().all(|action| action.id != *id) {
                return Err(DecodeError::invalid("must be the ID of one of the actions")
                    .within(&format!("items[{index}].actions[{position}]")));
            }
        }
    }
    Ok(())
}

/// Checks that no two values of the list `field` share an ID.
pub fn check_unique<'a>(
    field: &str,
    ids: impl Iterator<Item = &'a String>,
) -> Result<(), DecodeError> {
    let mut seen = HashSet::new();
    for (index, id) in ids.enumerate() {
        if !seen.insert(id) {
            return Err(
                DecodeError::invalid("must be unique").within(&format!("{field}[{index}].id"))
            );
        }
    }
    Ok(())
}

/// Checks that no row of the list `field` needs an `onOpen`.
pub fn check_no_opening<'a>(
    field: &str,
    items: impl Iterator<Item = &'a PickerItem>,
) -> Result<(), DecodeError> {
    for (index, item) in items.enumerate() {
        if item.opens && item.command.is_none() {
            return Err(DecodeError::invalid("requires the picker's onOpen")
                .within(&format!("{field}[{index}].opens")));
        }
    }
    Ok(())
}

fn check_sections<'a>(
    field: &str,
    items: impl Iterator<Item = &'a PickerItem>,
    sections: &[PickerSection],
) -> Result<(), DecodeError> {
    for (index, item) in items.enumerate() {
        if let Some(id) = &item.section
            && sections.iter().all(|section| section.id != *id)
        {
            return Err(
                DecodeError::invalid("must be the ID of one of the sections")
                    .within(&format!("{field}[{index}].section")),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> PickerItem {
        PickerItem {
            id: id.into(),
            label: id.into(),
            ..PickerItem::default()
        }
    }

    fn section(id: &str) -> PickerSection {
        PickerSection {
            id: id.into(),
            label: None,
        }
    }

    fn tab(id: &str) -> PickerTab {
        PickerTab {
            id: id.into(),
            label: id.into(),
            placeholder: None,
        }
    }

    fn action(id: &str) -> PickerAction {
        PickerAction {
            id: id.into(),
            label: id.into(),
            icon: None,
        }
    }

    fn problem(result: Result<(), DecodeError>) -> String {
        match result {
            Ok(()) => "none".into(),
            Err(DecodeError::Field(error)) => error.to_string(),
            Err(error) => panic!("a field error: {error:?}"),
        }
    }

    #[test]
    fn a_list_refers_only_to_what_it_declares() {
        let valid = PickerLevel {
            items: vec![
                item("a"),
                PickerItem {
                    section: Some("s".into()),
                    actions: vec!["x".into(), "y".into()],
                    ..item("b")
                },
            ],
            tabs: vec![tab("t"), tab("u")],
            initial_tab: Some("u".into()),
            sections: vec![section("s")],
            actions: vec![action("x"), action("y")],
            ..PickerLevel::default()
        };
        assert_eq!(problem(valid.check()), "none");
        for (level, expected) in [
            (
                PickerLevel {
                    tabs: vec![tab("u"), tab("u")],
                    ..valid.clone()
                },
                "tabs[1].id must be unique",
            ),
            (
                PickerLevel {
                    initial_tab: Some("v".into()),
                    ..valid.clone()
                },
                "initialTab must be the ID of one of the tabs",
            ),
            (
                PickerLevel {
                    sections: vec![section("s"), section("s")],
                    ..valid.clone()
                },
                "sections[1].id must be unique",
            ),
            (
                PickerLevel {
                    sections: Vec::new(),
                    ..valid.clone()
                },
                "items[1].section must be the ID of one of the sections",
            ),
            (
                PickerLevel {
                    actions: vec![action("x"), action("x")],
                    ..valid.clone()
                },
                "actions[1].id must be unique",
            ),
            (
                PickerLevel {
                    actions: vec![action("x")],
                    ..valid.clone()
                },
                "items[1].actions[1] must be the ID of one of the actions",
            ),
        ] {
            assert_eq!(problem(level.check()), expected);
        }
    }

    #[test]
    fn an_answer_opens_lists_only_with_on_open_or_a_command() {
        let answer = |item: PickerItem, opens| PickerAnswer {
            rows: vec![PickerRow {
                item,
                label_matches: None,
                description_matches: None,
            }],
            sections: Vec::new(),
            footer: None,
            tab: None,
            more: false,
            opens,
        };
        let opening = PickerItem {
            opens: true,
            ..item("a")
        };
        assert_eq!(
            problem(answer(opening.clone(), false).check()),
            "rows[0].opens requires the picker's onOpen"
        );
        assert_eq!(problem(answer(opening.clone(), true).check()), "none");
        let command = PickerItem {
            command: Some("demo.run".into()),
            ..opening
        };
        assert_eq!(problem(answer(command, false).check()), "none");
        let stray = PickerItem {
            section: Some("s".into()),
            ..item("a")
        };
        assert_eq!(
            problem(answer(stray, false).check()),
            "rows[0].section must be the ID of one of the sections"
        );
    }
}
