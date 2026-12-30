//! Decoding of an operation's named arguments, and the TypeScript type of the
//! object that carries them.
//!
//! `#[derive(HostArguments)]` implements both from one struct. A leaf type with
//! rules of its own implements [`ArgumentValue`] by hand.

use std::{collections::BTreeMap, fmt};

use crate::declarations::DecodeError;

/// A cursor over one JavaScript value and what it contains.
///
/// Reading never converts a value. Entering a field or item is an ordinary
/// property read, so a getter runs, once; when it throws, the result is
/// [`DecodeError::Thrown`].
pub trait ValueReader {
    fn is_undefined(&self) -> bool;
    fn is_null(&self) -> bool;
    /// Whether the value is an object other than an array or a function.
    fn is_record(&self) -> bool;
    fn text(&mut self) -> Option<String>;
    fn boolean(&self) -> Option<bool>;
    fn number(&self) -> Option<f64>;
    /// The length of an array.
    fn length(&self) -> Option<u32>;
    /// The record's own enumerable string keys.
    fn keys(&mut self) -> Result<Vec<String>, DecodeError>;
    fn enter_field(&mut self, name: &str) -> Result<(), DecodeError>;
    fn enter_item(&mut self, index: u32) -> Result<(), DecodeError>;
    /// Returns to the value that contains the current one.
    fn leave(&mut self);
}

/// A value that breaks its declared shape: the path that leads to it, and what
/// is wrong, phrased to follow the path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldError {
    path: String,
    problem: String,
    /// Whether the value has the right type but is outside its range.
    pub out_of_range: bool,
}

impl fmt::Display for FieldError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = if self.path.is_empty() {
            "arguments"
        } else {
            &self.path
        };
        write!(formatter, "{path} {}", self.problem)
    }
}

impl DecodeError {
    /// The current value has the wrong shape. `problem` follows its path, as in
    /// "must be text".
    pub fn invalid(problem: impl Into<String>) -> Self {
        Self::Field(Box::new(FieldError {
            path: String::new(),
            problem: problem.into(),
            out_of_range: false,
        }))
    }

    /// The current value has the right type but is outside its range.
    pub fn out_of_range(problem: impl Into<String>) -> Self {
        Self::Field(Box::new(FieldError {
            path: String::new(),
            problem: problem.into(),
            out_of_range: true,
        }))
    }

    /// Prefixes the path of a field error with the `segment` that contains it.
    pub fn within(mut self, segment: &str) -> Self {
        if let Self::Field(error) = &mut self {
            let separator = if error.path.is_empty() || error.path.starts_with('[') {
                ""
            } else {
                "."
            };
            error.path = format!("{segment}{separator}{}", error.path);
        }
        self
    }
}

/// The TypeScript types that operations refer to by name, each written once.
#[derive(Default)]
pub struct NamedTypes(BTreeMap<&'static str, String>);

impl NamedTypes {
    /// Declares `name` as `definition`, and returns the name to refer to it.
    /// Two different types can't share a name.
    pub fn declare(&mut self, name: &'static str, definition: String) -> String {
        let declared = self.0.entry(name).or_insert_with(|| definition.clone());
        assert_eq!(*declared, definition, "two types are named {name}");
        name.into()
    }

    /// The declarations, in the order of their names.
    pub fn declarations(&self) -> String {
        self.0
            .iter()
            .map(|(name, definition)| format!("type {name} = {definition};\n\n"))
            .collect()
    }
}

/// A value inside an operation's arguments.
pub trait ArgumentValue: Sized {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError>;

    /// The TypeScript type of the values [`decode`](Self::decode) accepts. A
    /// type with fields declares itself in `types` and returns its name.
    fn typescript(types: &mut NamedTypes) -> String;

    /// The value of a field that is left out, unless the field is required.
    fn absent() -> Option<Self> {
        None
    }
}

impl ArgumentValue for String {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        reader
            .text()
            .ok_or_else(|| DecodeError::invalid("must be text"))
    }

    fn typescript(_: &mut NamedTypes) -> String {
        "string".into()
    }
}

impl ArgumentValue for bool {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        reader
            .boolean()
            .ok_or_else(|| DecodeError::invalid("must be a boolean"))
    }

    fn typescript(_: &mut NamedTypes) -> String {
        "boolean".into()
    }
}

impl ArgumentValue for u64 {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
        let number = reader
            .number()
            .ok_or_else(|| DecodeError::invalid("must be a number"))?;
        if (0.0..=MAX_SAFE).contains(&number) && number.fract() == 0.0 {
            Ok(number as u64)
        } else {
            Err(DecodeError::out_of_range(
                "must be a nonnegative safe integer",
            ))
        }
    }

    fn typescript(_: &mut NamedTypes) -> String {
        "number".into()
    }
}

impl ArgumentValue for usize {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        u64::decode(reader).map(|number| number as usize)
    }

    fn typescript(types: &mut NamedTypes) -> String {
        u64::typescript(types)
    }
}

/// An optional field takes `null` as left out.
impl<T: ArgumentValue> ArgumentValue for Option<T> {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        if reader.is_null() {
            Ok(None)
        } else {
            T::decode(reader).map(Some)
        }
    }

    fn typescript(types: &mut NamedTypes) -> String {
        format!("{} | null", T::typescript(types))
    }

    fn absent() -> Option<Self> {
        Some(None)
    }
}

impl<T: ArgumentValue> ArgumentValue for Vec<T> {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        let length = reader
            .length()
            .ok_or_else(|| DecodeError::invalid("must be an array"))?;
        (0..length)
            .map(|index| {
                reader.enter_item(index)?;
                let item =
                    T::decode(reader).map_err(|error| error.within(&format!("[{index}]")))?;
                reader.leave();
                Ok(item)
            })
            .collect()
    }

    fn typescript(types: &mut NamedTypes) -> String {
        format!("ReadonlyArray<{}>", T::typescript(types))
    }
}

impl<T: ArgumentValue> ArgumentValue for [T; 2] {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        Vec::decode(reader)?
            .try_into()
            .map_err(|_| DecodeError::invalid("must be a pair"))
    }

    fn typescript(types: &mut NamedTypes) -> String {
        format!("readonly [{0}, {0}]", T::typescript(types))
    }
}

impl<T: ArgumentValue> ArgumentValue for BTreeMap<String, T> {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        expect_record(reader)?;
        reader
            .keys()?
            .into_iter()
            .map(|key| {
                reader.enter_field(&key)?;
                let value = T::decode(reader).map_err(|error| error.within(&key))?;
                reader.leave();
                Ok((key, value))
            })
            .collect()
    }

    fn typescript(types: &mut NamedTypes) -> String {
        format!("Readonly<Record<string, {}>>", T::typescript(types))
    }
}

impl ArgumentValue for crate::IconRef {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        if let Some(name) = reader.text() {
            return Ok(Self::Name(name));
        }
        if reader.is_record() {
            if let Some(file) = decode_field(reader, "file")? {
                return Ok(Self::File { file });
            }
            if let Some(folder) = decode_field(reader, "folder")? {
                return Ok(Self::Folder { folder });
            }
        }
        Err(DecodeError::invalid(
            "must be a name, { file } or { folder }",
        ))
    }

    fn typescript(types: &mut NamedTypes) -> String {
        types.declare(
            "IconRef",
            "string | { file: string } | { folder: string }".into(),
        )
    }
}

/// The destinations the facade resolves its opaque targets to.
impl ArgumentValue for crate::DocumentDestination {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        expect_record(reader)?;
        let kind: String = decode_field(reader, "kind")?;
        let window = crate::WindowTarget {
            window: decode_field(reader, "window")?,
        };
        if kind == "window" {
            return Ok(Self::Window(window));
        }
        let pane = crate::PaneTarget {
            window,
            workbench: decode_field(reader, "workbench")?,
            pane: decode_field(reader, "pane")?,
        };
        match kind.as_str() {
            "pane" => Ok(Self::Pane(pane)),
            "view" => Ok(Self::View(crate::PresentationTarget {
                pane,
                tab: decode_field(reader, "tab")?,
                presentation: decode_field(reader, "presentation")?,
            })),
            _ => Err(DecodeError::invalid("has an unknown kind")),
        }
    }

    fn typescript(types: &mut NamedTypes) -> String {
        let kinds = [
            r#"{ kind: "window"; window: string }"#,
            r#"{ kind: "pane"; window: string; workbench: string; pane: string }"#,
            r#"{ kind: "view"; window: string; workbench: string; pane: string; tab: string; presentation: string }"#,
        ];
        types.declare("DocumentDestination", kinds.join(" | "))
    }
}

pub fn expect_record(reader: &dyn ValueReader) -> Result<(), DecodeError> {
    if reader.is_record() {
        Ok(())
    } else {
        Err(DecodeError::invalid("must be an object"))
    }
}

/// Decodes the field `name` of the current record.
pub fn decode_field<T: ArgumentValue>(
    reader: &mut dyn ValueReader,
    name: &str,
) -> Result<T, DecodeError> {
    reader.enter_field(name)?;
    let value = if reader.is_undefined() {
        T::absent().ok_or_else(|| DecodeError::invalid("is required"))
    } else {
        T::decode(reader)
    }
    .map_err(|error| error.within(name))?;
    reader.leave();
    Ok(value)
}

/// Decodes the field `name` of the current record, which has its default value
/// when it is left out or `null`.
pub fn decode_field_or_default<T: ArgumentValue + Default>(
    reader: &mut dyn ValueReader,
    name: &str,
) -> Result<T, DecodeError> {
    reader.enter_field(name)?;
    let value = if reader.is_undefined() || reader.is_null() {
        T::default()
    } else {
        T::decode(reader).map_err(|error| error.within(name))?
    };
    reader.leave();
    Ok(value)
}

/// Decodes the object that carries an operation's arguments. The facade builds
/// it, so a field outside `fields` is a mistake there. Values inside it may come
/// from an author, and ignore the fields they don't know.
pub fn decode_named<T: ArgumentValue>(
    reader: &mut dyn ValueReader,
    fields: &[&str],
) -> Result<T, DecodeError> {
    expect_record(reader)?;
    if let Some(unknown) = reader
        .keys()?
        .iter()
        .find(|key| !fields.contains(&key.as_str()))
    {
        return Err(DecodeError::invalid("is not a field of this operation").within(unknown));
    }
    T::decode(reader)
}

/// The TypeScript declaration of the field `name`.
pub fn field_type<T: ArgumentValue>(
    types: &mut NamedTypes,
    name: &str,
    has_default: bool,
) -> String {
    let value = T::typescript(types);
    if has_default {
        format!("{name}?: {value} | null | undefined;")
    } else if T::absent().is_some() {
        format!("{name}?: {value} | undefined;")
    } else {
        format!("{name}: {value};")
    }
}

/// The TypeScript type of an object with these field declarations.
pub fn object_type(fields: &[String]) -> String {
    let fields = fields.join("\n").replace('\n', "\n  ");
    format!("{{\n  {fields}\n}}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::declarations::HostArguments;

    #[derive(Clone, Debug, PartialEq, HostArguments)]
    struct Row {
        row_label: String,
        detail: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq, HostArguments)]
    struct Arguments {
        count: u64,
        #[argument(default)]
        rows: Vec<Row>,
        #[argument(default)]
        env: BTreeMap<String, Option<String>>,
    }

    #[test]
    fn the_typescript_type_follows_the_struct() {
        let mut types = NamedTypes::default();
        assert_eq!(
            <Arguments as HostArguments>::typescript(&mut types).unwrap(),
            "\
{
  count: number;
  rows?: ReadonlyArray<Row> | null | undefined;
  env?: Readonly<Record<string, string | null>> | null | undefined;
}"
        );
        assert_eq!(
            types.declarations(),
            "\
type Row = {
  rowLabel: string;
  detail?: string | null | undefined;
};

"
        );
    }

    #[test]
    #[should_panic(expected = "two types are named Row")]
    fn two_types_cannot_share_a_name() {
        let mut types = NamedTypes::default();
        types.declare("Row", "string".into());
        types.declare("Row", "string".into());
        types.declare("Row", "number".into());
    }

    #[test]
    fn a_path_joins_fields_and_items() {
        let error = DecodeError::invalid("must be text")
            .within("label")
            .within("[3]")
            .within("rows");
        let DecodeError::Field(error) = error else {
            panic!("a field error")
        };
        assert_eq!(error.to_string(), "rows[3].label must be text");
    }
}
