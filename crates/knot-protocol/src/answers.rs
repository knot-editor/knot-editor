//! What the callbacks of pickers, text fields, and trees answer: the decoding
//! the facade asks for when a callback returns, and the rules between the fields
//! of an answer or of a picker's arguments.

use std::collections::HashSet;

use crate::{
    FieldFeedback, PickerAction, PickerAnswer, PickerItem, PickerLevel, PickerRow, PickerSection,
    PickerTab, TreeChildrenPage, TreeItem,
    arguments::{ArgumentValue, NamedTypes, ValueReader, decode_field},
    declarations::{DecodeError, HostArguments},
};

/// One kind of answer the facade can encode.
struct AnswerKind {
    name: &'static str,
    encode: fn(&mut dyn ValueReader) -> Result<String, DecodeError>,
}

const fn kind<T: ArgumentValue + serde::Serialize>(name: &'static str) -> AnswerKind {
    AnswerKind {
        name,
        encode: |reader| {
            Ok(serde_json::to_string(&T::decode(reader)?).expect("an answer is plain data"))
        },
    }
}

const KINDS: [AnswerKind; 3] = [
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

/// The page a tree provider answered with, and how many columns its view has.
#[derive(Clone, Debug, PartialEq, HostArguments)]
#[argument(check = TreeAnswer::check)]
struct TreeAnswer {
    items: Vec<TreeItem>,
    more: bool,
    columns: usize,
}

impl TreeAnswer {
    fn check(&self) -> Result<(), DecodeError> {
        match self
            .items
            .iter()
            .position(|item| item.cells.len() > self.columns)
        {
            Some(index) => Err(
                DecodeError::out_of_range("must not outnumber the view's columns")
                    .within(&format!("items[{index}].cells")),
            ),
            None => Ok(()),
        }
    }
}

/// Decodes the current value as the answer of a tree provider.
pub fn tree_page(reader: &mut dyn ValueReader) -> Result<TreeChildrenPage, DecodeError> {
    let TreeAnswer { items, more, .. } = ArgumentValue::decode(reader)?;
    Ok(TreeChildrenPage { items, more })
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

    fn typescript(types: &mut NamedTypes) -> String {
        let matches = <Option<Vec<[usize; 2]>>>::typescript(types);
        let definition = format!(
            "{} & {{ labelMatches?: {matches} | undefined; descriptionMatches?: {matches} | undefined }}",
            <PickerItem as ArgumentValue>::typescript(types)
        );
        types.declare("PickerRow", definition)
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

    fn tree_page(item: serde_json::Value) -> Result<TreeItem, String> {
        let mut value = serde_json::json!({
            "items": [{ "id": "a", "label": "A", "collapsibleState": "none" }],
            "more": false,
            "columns": 1,
        });
        let fields = value["items"][0].as_object_mut().unwrap();
        fields.extend(item.as_object().unwrap().clone());
        match crate::arguments::decode_test_value::<TreeAnswer>(&value) {
            Ok(mut answer) => Ok(answer.items.remove(0)),
            Err(DecodeError::Field(error)) => Err(error.to_string()),
            Err(error) => panic!("a field error: {error:?}"),
        }
    }

    #[test]
    fn a_tree_item_needs_only_an_id_a_label_and_a_state() {
        use crate::{TreeDecorationColor, TreeGroupStyle, TreeItemKind};
        let item = tree_page(serde_json::json!({ "selectable": null, "unknown": 1 })).unwrap();
        assert!(item.selectable);
        assert!(!item.header && !item.draggable && item.cells.is_empty());
        assert_eq!(item.kind, TreeItemKind::Item);
        assert_eq!(item.group_style, TreeGroupStyle::Caps);
        assert_eq!(item.decoration_color, TreeDecorationColor::Label);
    }

    #[test]
    fn a_wrong_part_of_a_tree_item_is_named_by_its_path() {
        for (item, expected) in [
            (
                serde_json::json!({ "collapsibleState": null }),
                r#"items[0].collapsibleState must be "none", "collapsed" or "expanded""#,
            ),
            (
                serde_json::json!({ "detailMaxLines": 0 }),
                "items[0].detailMaxLines must be an integer from 1 to 255",
            ),
            (
                serde_json::json!({ "graph": { "dot": { "lane": 65536, "color": "c" } } }),
                "items[0].graph.dot.lane must be an integer from 0 to 65535",
            ),
            (
                serde_json::json!({ "icon": "bad icon" }),
                "items[0].icon must be a valid icon name",
            ),
            (
                serde_json::json!({ "actions": [{ "label": "A", "command": "c", "icon": "" }] }),
                "items[0].actions[0].icon must be a valid icon name",
            ),
            (
                serde_json::json!({ "decoration": { "badge": { "text": "ABC" } } }),
                "items[0].decoration.badge.text must be one or two characters",
            ),
            (
                serde_json::json!({ "decoration": { "propagate": true } }),
                "items[0].decoration.propagate is not a known field",
            ),
            (
                serde_json::json!({ "cells": ["a", "b"] }),
                "items[0].cells must not outnumber the view's columns",
            ),
        ] {
            assert_eq!(tree_page(item).unwrap_err(), expected);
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
