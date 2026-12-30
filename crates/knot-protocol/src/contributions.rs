//! Decoding of the parts of editor contributions that are not one field each:
//! text given in styled pieces, and styles whose fields sit beside others.

use crate::{
    Decoration, FontFace, GutterMark, StyledRange, TextStyle, VirtualText,
    arguments::{
        ArgumentValue, NamedTypes, ValueReader, check_not_empty, decode_field,
        decode_field_or_default, expect_record,
    },
    declarations::DecodeError,
};

/// The weight of a font, from 100 to 900.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct FontWeight(pub u16);

impl ArgumentValue for FontWeight {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        reader
            .number()
            .filter(|weight| weight.fract() == 0. && (100. ..=900.).contains(weight))
            .map(|weight| Self(weight as u16))
            .ok_or_else(|| DecodeError::invalid("must be an integer from 100 to 900"))
    }

    fn typescript(types: &mut NamedTypes) -> String {
        u64::typescript(types)
    }
}

#[derive(Clone, Copy, PartialEq, crate::declarations::HostArguments)]
enum Slant {
    Normal,
    Italic,
}

/// Reads the fields `fontWeight` and `fontStyle` of a record that has others.
impl ArgumentValue for FontFace {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        expect_record(reader)?;
        Ok(Self {
            weight: decode_field::<Option<FontWeight>>(reader, "fontWeight")?
                .map(|weight| weight.0),
            italic: decode_field::<Option<Slant>>(reader, "fontStyle")? == Some(Slant::Italic),
        })
    }

    fn typescript(types: &mut NamedTypes) -> String {
        types.declare(
            "FontFace",
            r#"{ fontWeight?: number | null | undefined; fontStyle?: "normal" | "italic" | null | undefined }"#
                .into(),
        )
    }
}

impl ArgumentValue for Decoration {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        Ok(Self {
            font: FontFace::decode(reader)?,
            color: decode_field(reader, "color")?,
            style: decode_field(reader, "style")?,
        })
    }

    fn typescript(types: &mut NamedTypes) -> String {
        let definition = format!(
            "{{ color: string; style: {} }} & {}",
            crate::DecorationStyle::typescript(types),
            FontFace::typescript(types)
        );
        types.declare("Decoration", definition)
    }
}

impl ArgumentValue for TextStyle {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        Ok(Self {
            font: FontFace::decode(reader)?,
            color: decode_field(reader, "color")?,
            underline: decode_field_or_default(reader, "underline")?,
            strikethrough: decode_field_or_default(reader, "strikethrough")?,
        })
    }

    fn typescript(types: &mut NamedTypes) -> String {
        let definition = format!(
            "{{ color?: string | null | undefined; underline?: boolean | null | undefined; strikethrough?: boolean | null | undefined }} & {}",
            FontFace::typescript(types)
        );
        types.declare("TextStyle", definition)
    }
}

/// Text given whole or as pieces in their own style, with the byte range of
/// each piece that has one.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StyledText {
    pub text: String,
    /// Sorted and apart, on char boundaries.
    pub styles: Vec<StyledRange>,
}

impl<T: Into<String>> From<T> for StyledText {
    fn from(text: T) -> Self {
        Self {
            text: text.into(),
            styles: Vec::new(),
        }
    }
}

struct TextPiece {
    text: String,
    style: TextStyle,
}

impl ArgumentValue for TextPiece {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        Ok(Self {
            style: TextStyle::decode(reader)?,
            text: decode_field(reader, "text")?,
        })
    }

    fn typescript(types: &mut NamedTypes) -> String {
        let definition = format!("{{ text: string }} & {}", TextStyle::typescript(types));
        types.declare("TextPiece", definition)
    }
}

impl ArgumentValue for StyledText {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        if let Some(text) = reader.text() {
            return Ok(Self {
                text,
                styles: Vec::new(),
            });
        }
        if reader.length().is_none() {
            return Err(DecodeError::invalid(
                "must be text or an array of { text } pieces",
            ));
        }
        let mut styled = Self {
            text: String::new(),
            styles: Vec::new(),
        };
        for piece in Vec::<TextPiece>::decode(reader)? {
            let start = styled.text.len();
            styled.text.push_str(&piece.text);
            if start < styled.text.len() && piece.style != TextStyle::default() {
                styled.styles.push(StyledRange {
                    range: start..styled.text.len(),
                    style: piece.style,
                });
            }
        }
        Ok(styled)
    }

    fn typescript(types: &mut NamedTypes) -> String {
        format!("string | {}", Vec::<TextPiece>::typescript(types))
    }
}

/// Checks that a tooltip has text when it is given.
pub fn check_hover(hover: Option<&String>) -> Result<(), DecodeError> {
    hover.map_or(Ok(()), |hover| check_not_empty("hover", hover))
}

/// Checks that the text of the field `text` has no line breaks.
pub fn check_one_line(text: &str) -> Result<(), DecodeError> {
    if text.contains(['\r', '\n']) {
        return Err(DecodeError::invalid("must be on one line").within("text"));
    }
    Ok(())
}

impl GutterMark {
    pub(crate) fn check(&self) -> Result<(), DecodeError> {
        check_hover(self.hover.as_ref())
    }
}

impl ArgumentValue for VirtualText {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        expect_record(reader)?;
        let StyledText { text, styles } = decode_field(reader, "text")?;
        check_not_empty("text", &text)?;
        check_one_line(&text)?;
        let value = Self {
            text,
            styles,
            placement: decode_field(reader, "placement")?,
            hover: decode_field(reader, "hover")?,
        };
        check_hover(value.hover.as_ref())?;
        Ok(value)
    }

    fn typescript(types: &mut NamedTypes) -> String {
        let definition = format!(
            "{{ text: {}; placement: {}; hover?: string | null | undefined }}",
            StyledText::typescript(types),
            crate::VirtualTextPlacement::typescript(types)
        );
        types.declare("VirtualText", definition)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        DecorationStyle, EditorContribution, VirtualTextPlacement, arguments::decode_test_value,
    };

    fn contribution(field: &str, value: serde_json::Value) -> serde_json::Value {
        let mut contribution = json!({ "range": { "startByteOffset": 0, "endByteOffset": 1 } });
        contribution[field] = value;
        contribution
    }

    #[test]
    fn styled_pieces_join_into_text_with_ranges() {
        let value = json!([
            { "text": "é" },
            { "text": "b", "fontWeight": 700, "underline": true },
            { "text": "", "color": "c" },
            { "text": "d", "color": "c", "fontStyle": "italic" },
        ]);
        let style = |range, style| StyledRange { range, style };
        assert_eq!(
            decode_test_value(&value),
            Ok(StyledText {
                text: "ébd".into(),
                styles: vec![
                    style(
                        2..3,
                        TextStyle {
                            font: FontFace {
                                weight: Some(700),
                                italic: false
                            },
                            underline: true,
                            ..TextStyle::default()
                        }
                    ),
                    style(
                        3..4,
                        TextStyle {
                            color: Some("c".into()),
                            font: FontFace {
                                weight: None,
                                italic: true
                            },
                            ..TextStyle::default()
                        }
                    ),
                ],
            })
        );
    }

    #[test]
    fn a_contribution_reads_its_parts() {
        let value = json!({
            "range": { "startByteOffset": 0, "endByteOffset": 1 },
            "decoration": { "color": "error", "style": "wavy", "fontWeight": 300 },
            "gutter": null,
            "command": "open",
            "virtualText": { "text": "hint", "placement": "endOfLine" },
        });
        let decoded: EditorContribution = decode_test_value(&value).unwrap();
        let decoration = decoded.decoration.unwrap();
        assert_eq!(decoration.style, DecorationStyle::Wavy);
        assert_eq!(decoration.font.weight, Some(300));
        assert_eq!(decoded.gutter, None);
        assert_eq!(decoded.command, Some("open".into()));
        assert_eq!(
            decoded.virtual_text.unwrap().placement,
            VirtualTextPlacement::EndOfLine
        );
    }

    #[test]
    fn a_wrong_part_of_a_contribution_is_named_by_its_path() {
        for (field, value, expected) in [
            (
                "decoration",
                json!({ "color": "c" }),
                "decoration.style is required",
            ),
            (
                "decoration",
                json!({ "color": "c", "style": "text", "fontWeight": 50 }),
                "decoration.fontWeight must be an integer from 100 to 900",
            ),
            (
                "gutter",
                json!({ "color": "c", "style": "line" }),
                r#"gutter.style must be "dot", "bar" or "deletion""#,
            ),
            (
                "gutter",
                json!({ "color": "c", "style": "dot", "hover": "" }),
                "gutter.hover must not be empty",
            ),
            (
                "change",
                json!("moved"),
                r#"change must be "added", "modified" or "removed""#,
            ),
            (
                "virtualText",
                json!({ "text": [], "placement": "after" }),
                "virtualText.text must not be empty",
            ),
            (
                "virtualText",
                json!({ "text": "a\nb", "placement": "after" }),
                "virtualText.text must be on one line",
            ),
            (
                "virtualText",
                json!({ "text": [{ "text": "a", "fontStyle": "bold" }], "placement": "after" }),
                r#"virtualText.text[0].fontStyle must be "normal" or "italic""#,
            ),
            (
                "virtualText",
                json!({ "text": 7, "placement": "after" }),
                "virtualText.text must be text or an array of { text } pieces",
            ),
        ] {
            let value = contribution(field, value);
            let Err(DecodeError::Field(error)) = decode_test_value::<EditorContribution>(&value)
            else {
                panic!("{value} is invalid");
            };
            assert_eq!(error.to_string(), expected);
            assert!(!error.out_of_range);
        }
    }
}
