//! Decoding of an operation's named arguments, and the TypeScript type of the
//! object that carries them.
//!
//! `#[derive(HostArguments)]` implements both from one struct. A leaf type with
//! rules of its own implements [`ArgumentValue`] by hand.

use std::{
    collections::BTreeMap,
    fmt,
    num::{NonZeroU8, NonZeroU32, NonZeroU64},
    ops::Range,
};

use unicode_segmentation::UnicodeSegmentation;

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

/// The largest integer below which every integer is an exact double.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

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

    /// Declares `name` as what `define` returns, unless it already is, and
    /// returns the name. The definition can refer to `name` itself.
    pub fn declare_nested(
        &mut self,
        name: &'static str,
        define: impl FnOnce(&mut Self) -> String,
    ) -> String {
        if !self.0.contains_key(name) {
            self.0.insert(name, String::new());
            let definition = define(self);
            self.0.insert(name, definition);
        }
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

/// One character, such as one that triggers a completion.
impl ArgumentValue for char {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        let text = reader.text().unwrap_or_default();
        let mut characters = text.chars();
        match (characters.next(), characters.next()) {
            (Some(character), None) => Ok(character),
            _ => Err(DecodeError::invalid("must be a single character")),
        }
    }

    fn typescript(types: &mut NamedTypes) -> String {
        String::typescript(types)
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
        let number = reader
            .number()
            .ok_or_else(|| DecodeError::invalid("must be a number"))?;
        if (0.0..=MAX_SAFE_INTEGER).contains(&number) && number.fract() == 0.0 {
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

impl ArgumentValue for NonZeroU64 {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        u64::decode(reader)
            .ok()
            .and_then(Self::new)
            .ok_or_else(|| DecodeError::invalid("must be a positive integer"))
    }

    fn typescript(types: &mut NamedTypes) -> String {
        u64::typescript(types)
    }
}

impl ArgumentValue for NonZeroU32 {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        NonZeroU64::decode(reader).map(|number| Self::try_from(number).unwrap_or(Self::MAX))
    }

    fn typescript(types: &mut NamedTypes) -> String {
        u64::typescript(types)
    }
}

/// Decodes an integer from `minimum` to `maximum`.
fn decode_between(
    reader: &mut dyn ValueReader,
    minimum: u64,
    maximum: u64,
) -> Result<u64, DecodeError> {
    let number = reader
        .number()
        .ok_or_else(|| DecodeError::invalid("must be a number"))?;
    if number.fract() == 0.0 && (minimum as f64..=maximum as f64).contains(&number) {
        Ok(number as u64)
    } else {
        Err(DecodeError::out_of_range(format!(
            "must be an integer from {minimum} to {maximum}"
        )))
    }
}

impl ArgumentValue for u16 {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        decode_between(reader, 0, Self::MAX.into()).map(|number| number as Self)
    }

    fn typescript(types: &mut NamedTypes) -> String {
        u64::typescript(types)
    }
}

impl ArgumentValue for NonZeroU8 {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        let number = decode_between(reader, 1, u8::MAX.into())?;
        Ok(Self::new(number as u8).expect("at least one"))
    }

    fn typescript(types: &mut NamedTypes) -> String {
        u64::typescript(types)
    }
}

impl ArgumentValue for i64 {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        reader
            .number()
            .filter(|number| number.abs() <= MAX_SAFE_INTEGER && number.fract() == 0.0)
            .map(|number| number as i64)
            .ok_or_else(|| DecodeError::invalid("must be a safe integer"))
    }

    fn typescript(types: &mut NamedTypes) -> String {
        u64::typescript(types)
    }
}

impl ArgumentValue for f64 {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        reader
            .number()
            .filter(|number| number.is_finite())
            .ok_or_else(|| DecodeError::invalid("must be a finite number"))
    }

    fn typescript(types: &mut NamedTypes) -> String {
        u64::typescript(types)
    }
}

impl ArgumentValue for f32 {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        f64::decode(reader).map(|number| number as f32)
    }

    fn typescript(types: &mut NamedTypes) -> String {
        u64::typescript(types)
    }
}

/// A line, row, column, or limit: a `u64` for which a number outside the range
/// is a `TypeError`, not a `RangeError`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Count(pub u64);

impl Count {
    /// The count as a native size, the largest one when it doesn't fit.
    pub fn saturating_size(self) -> usize {
        usize::try_from(self.0).unwrap_or(usize::MAX)
    }
}

impl ArgumentValue for Count {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        u64::decode(reader)
            .map(Self)
            .map_err(|_| DecodeError::invalid("must be a nonnegative safe integer"))
    }

    fn typescript(types: &mut NamedTypes) -> String {
        u64::typescript(types)
    }
}

/// Lines from `start` to `end`, exclusive. Whether they can be empty or out of
/// order is up to what holds them. A line too large for the type is its largest.
macro_rules! line_range_arguments {
    ($($line:ty),*) => {$(
        impl ArgumentValue for Range<$line> {
            fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
                expect_record(reader)?;
                let start: Count = decode_field(reader, "start")?;
                let end: Count = decode_field(reader, "end")?;
                let line = |count: Count| <$line>::try_from(count.0).unwrap_or(<$line>::MAX);
                Ok(line(start)..line(end))
            }

            fn typescript(types: &mut NamedTypes) -> String {
                types.declare("LineRange", "{ start: number; end: number }".into())
            }
        }
    )*};
}

line_range_arguments!(u32, usize);

/// The identities the host hands out travel as their numbers.
macro_rules! identity_arguments {
    ($($identity:ty),* $(,)?) => {$(
        impl ArgumentValue for $identity {
            fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
                u64::decode(reader).map(Self::new)
            }

            fn typescript(types: &mut NamedTypes) -> String {
                u64::typescript(types)
            }
        }
    )*};
}

identity_arguments!(
    crate::BufferHandle,
    crate::BufferSubscriptionId,
    crate::CommandInvocationId,
    crate::CommandRegistrationId,
    crate::ContractClientId,
    crate::ProviderRegistrationId,
    crate::SettingsSubscriptionId,
    crate::SymbolsSubscriptionId,
    crate::TreeProviderRegistrationId,
    crate::WatchSubscriptionId,
    crate::WorkbenchSubscriptionId,
);

/// How deep a JSON value may nest, which also ends the decoding of a cycle.
const MAXIMUM_JSON_DEPTH: usize = 128;

/// Plain data, read like any other value: a function or an `undefined` inside
/// it is an error. JavaScript has one kind of number, so a safe integer is
/// read as one.
impl ArgumentValue for serde_json::Value {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        decode_json(reader, 0)
    }

    fn typescript(_: &mut NamedTypes) -> String {
        "unknown".into()
    }
}

fn decode_json(
    reader: &mut dyn ValueReader,
    depth: usize,
) -> Result<serde_json::Value, DecodeError> {
    use serde_json::Value;
    if depth > MAXIMUM_JSON_DEPTH {
        return Err(DecodeError::invalid("is nested too deeply"));
    }
    if reader.is_null() {
        return Ok(Value::Null);
    }
    if let Some(text) = reader.text() {
        return Ok(text.into());
    }
    if let Some(boolean) = reader.boolean() {
        return Ok(boolean.into());
    }
    if let Some(number) = reader.number() {
        if number.fract() == 0.0 && number.abs() <= MAX_SAFE_INTEGER {
            return Ok((number as i64).into());
        }
        return serde_json::Number::from_f64(number)
            .map(Value::Number)
            .ok_or_else(|| DecodeError::invalid("must be a finite number"));
    }
    if let Some(length) = reader.length() {
        return (0..length)
            .map(|index| {
                reader.enter_item(index)?;
                let item = decode_json(reader, depth + 1)
                    .map_err(|error| error.within(&format!("[{index}]")))?;
                reader.leave();
                Ok(item)
            })
            .collect::<Result<_, _>>()
            .map(Value::Array);
    }
    if !reader.is_record() {
        return Err(DecodeError::invalid("must be JSON data"));
    }
    reader
        .keys()?
        .into_iter()
        .map(|key| {
            reader.enter_field(&key)?;
            let value = decode_json(reader, depth + 1).map_err(|error| error.within(&key))?;
            reader.leave();
            Ok((key, value))
        })
        .collect::<Result<_, _>>()
        .map(Value::Object)
}

impl ArgumentValue for crate::CommandArgumentValue {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        serde_json::Value::decode(reader).map(Self::from)
    }

    fn typescript(types: &mut NamedTypes) -> String {
        serde_json::Value::typescript(types)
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

/// What an update does with a part it can clear: a part left out stays.
#[derive(Clone, Debug, PartialEq)]
pub enum Change<T> {
    Keep,
    Clear,
    Set(T),
}

impl<T> Change<T> {
    /// Changes `part` as told.
    pub fn apply(self, part: &mut Option<T>) {
        match self {
            Self::Keep => {}
            Self::Clear => *part = None,
            Self::Set(value) => *part = Some(value),
        }
    }
}

impl<T: ArgumentValue> ArgumentValue for Change<T> {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        Ok(Option::decode(reader)?.map_or(Self::Clear, Self::Set))
    }

    fn typescript(types: &mut NamedTypes) -> String {
        Option::<T>::typescript(types)
    }

    fn absent() -> Option<Self> {
        Some(Self::Keep)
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

impl<T: ArgumentValue> ArgumentValue for (T, T) {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        <[T; 2]>::decode(reader).map(Self::from)
    }

    fn typescript(types: &mut NamedTypes) -> String {
        <[T; 2]>::typescript(types)
    }
}

impl<T: ArgumentValue> ArgumentValue for BTreeMap<String, T> {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        decode_entries(reader, |_| true)
    }

    fn typescript(types: &mut NamedTypes) -> String {
        format!("Readonly<Record<string, {}>>", T::typescript(types))
    }
}

/// A record whose `undefined` entries count as left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Entries<T>(pub BTreeMap<String, T>);

impl<T> Default for Entries<T> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<T: ArgumentValue> ArgumentValue for Entries<T> {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        decode_entries(reader, |entry| !entry.is_undefined()).map(Self)
    }

    fn typescript(types: &mut NamedTypes) -> String {
        format!(
            "Readonly<Record<string, {} | undefined>>",
            T::typescript(types)
        )
    }
}

/// Decodes the entries of the current record that `included` holds for.
fn decode_entries<T: ArgumentValue>(
    reader: &mut dyn ValueReader,
    included: impl Fn(&dyn ValueReader) -> bool,
) -> Result<BTreeMap<String, T>, DecodeError> {
    expect_record(reader)?;
    let mut entries = BTreeMap::new();
    for key in reader.keys()? {
        reader.enter_field(&key)?;
        if included(reader) {
            let value = T::decode(reader).map_err(|error| error.within(&key))?;
            entries.insert(key, value);
        }
        reader.leave();
    }
    Ok(entries)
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

/// The longest text badge, in grapheme clusters.
const MAXIMUM_BADGE_GRAPHEMES: usize = 2;

impl ArgumentValue for crate::Badge {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        let problem = || DecodeError::invalid("must be { icon } or { text }");
        if !reader.is_record() {
            return Err(problem());
        }
        check_fields(reader, &["icon", "text"])?;
        let icon: Option<String> = decode_field(reader, "icon")?;
        let text: Option<String> = decode_field(reader, "text")?;
        match (icon, text) {
            (Some(icon), None) => {
                check_not_empty("icon", &icon)?;
                Ok(Self::Icon(icon))
            }
            (None, Some(text)) => {
                if !(1..=MAXIMUM_BADGE_GRAPHEMES).contains(&text.graphemes(true).count()) {
                    return Err(
                        DecodeError::invalid("must be one or two characters").within("text")
                    );
                }
                Ok(Self::Text(text))
            }
            _ => Err(problem()),
        }
    }

    fn typescript(types: &mut NamedTypes) -> String {
        types.declare("Badge", "{ icon: string } | { text: string }".into())
    }
}

impl ArgumentValue for crate::CommandName {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        String::decode(reader).map(Self::from)
    }

    fn typescript(types: &mut NamedTypes) -> String {
        String::typescript(types)
    }
}

/// A command given by its name alone has no arguments.
impl ArgumentValue for crate::ContributionCommand {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        if let Some(name) = reader.text() {
            return Ok(name.as_str().into());
        }
        if !reader.is_record() {
            return Err(DecodeError::invalid(
                "must be a name or { name, arguments }",
            ));
        }
        Ok(Self {
            name: decode_field(reader, "name")?,
            arguments: decode_field_or_default(reader, "arguments")?,
        })
    }

    fn typescript(types: &mut NamedTypes) -> String {
        let arguments = <BTreeMap<String, crate::CommandArgumentValue>>::typescript(types);
        types.declare(
            "ContributionCommand",
            format!("string | {{ name: string; arguments?: {arguments} | null | undefined }}"),
        )
    }
}

/// A window's target travels as its identity.
impl ArgumentValue for crate::WindowTarget {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        String::decode(reader).map(|window| Self { window })
    }

    fn typescript(types: &mut NamedTypes) -> String {
        String::typescript(types)
    }
}

impl ArgumentValue for crate::PaneTarget {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        expect_record(reader)?;
        Ok(Self {
            window: decode_field(reader, "window")?,
            workbench: decode_field(reader, "workbench")?,
            pane: decode_field(reader, "pane")?,
        })
    }

    fn typescript(types: &mut NamedTypes) -> String {
        types.declare(
            "PaneTarget",
            "{ window: string; workbench: string; pane: string }".into(),
        )
    }
}

impl ArgumentValue for crate::PresentationTarget {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        expect_record(reader)?;
        Ok(Self {
            window: decode_field(reader, "window")?,
            workbench: decode_field(reader, "workbench")?,
            tab: decode_field(reader, "tab")?,
            presentation: decode_field(reader, "presentation")?,
        })
    }

    fn typescript(types: &mut NamedTypes) -> String {
        types.declare(
            "PresentationTarget",
            "{ window: string; workbench: string; tab: string; presentation: string }".into(),
        )
    }
}

/// The destinations the facade resolves its opaque targets to.
impl ArgumentValue for crate::DocumentDestination {
    fn decode(reader: &mut dyn ValueReader) -> Result<Self, DecodeError> {
        expect_record(reader)?;
        match decode_field::<String>(reader, "kind")?.as_str() {
            "window" => decode_field(reader, "window").map(Self::Window),
            "pane" => crate::PaneTarget::decode(reader).map(Self::Pane),
            "view" => crate::PresentationTarget::decode(reader).map(Self::View),
            _ => Err(DecodeError::invalid("has an unknown kind")),
        }
    }

    fn typescript(types: &mut NamedTypes) -> String {
        let pane = crate::PaneTarget::typescript(types);
        let view = crate::PresentationTarget::typescript(types);
        types.declare(
            "DocumentDestination",
            format!(
                r#"{{ kind: "window"; window: string }} | {{ kind: "pane" }} & {pane} | {{ kind: "view" }} & {view}"#
            ),
        )
    }
}

pub fn expect_record(reader: &dyn ValueReader) -> Result<(), DecodeError> {
    if reader.is_record() {
        Ok(())
    } else {
        Err(DecodeError::invalid("must be an object"))
    }
}

/// Checks that the text of the field `name` is not empty.
pub fn check_not_empty(name: &str, text: &str) -> Result<(), DecodeError> {
    if text.is_empty() {
        return Err(DecodeError::invalid("must not be empty").within(name));
    }
    Ok(())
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

/// Checks that the current record has no field outside `fields`.
pub fn check_fields(reader: &mut dyn ValueReader, fields: &[&str]) -> Result<(), DecodeError> {
    match reader
        .keys()?
        .iter()
        .find(|key| !fields.contains(&key.as_str()))
    {
        Some(unknown) => Err(DecodeError::invalid("is not a known field").within(unknown)),
        None => Ok(()),
    }
}

/// Decodes the object that carries an operation's arguments. The facade builds
/// it, so a field outside `fields` is a mistake there. Values inside it may come
/// from an author, and ignore the fields they don't know.
pub fn decode_named<T: ArgumentValue>(
    reader: &mut dyn ValueReader,
    fields: &[&str],
) -> Result<T, DecodeError> {
    expect_record(reader)?;
    check_fields(reader, fields)?;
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

/// Decodes a value from JSON instead of JavaScript.
#[cfg(any(test, feature = "test-support"))]
pub fn decode_test_value<T: ArgumentValue>(value: &serde_json::Value) -> Result<T, DecodeError> {
    T::decode(&mut JsonReader(vec![Some(value)]))
}

/// The entered values, of which the last is the current one. A field left out
/// is `None`.
#[cfg(any(test, feature = "test-support"))]
struct JsonReader<'a>(Vec<Option<&'a serde_json::Value>>);

#[cfg(any(test, feature = "test-support"))]
impl<'a> JsonReader<'a> {
    fn current(&self) -> Option<&'a serde_json::Value> {
        *self.0.last().expect("an entered value")
    }
}

#[cfg(any(test, feature = "test-support"))]
impl ValueReader for JsonReader<'_> {
    fn is_undefined(&self) -> bool {
        self.current().is_none()
    }

    fn is_null(&self) -> bool {
        self.current().is_some_and(serde_json::Value::is_null)
    }

    fn is_record(&self) -> bool {
        self.current().is_some_and(serde_json::Value::is_object)
    }

    fn text(&mut self) -> Option<String> {
        self.current()?.as_str().map(str::to_owned)
    }

    fn boolean(&self) -> Option<bool> {
        self.current()?.as_bool()
    }

    fn number(&self) -> Option<f64> {
        self.current()?.as_f64()
    }

    fn length(&self) -> Option<u32> {
        self.current()?.as_array().map(|items| items.len() as u32)
    }

    fn keys(&mut self) -> Result<Vec<String>, DecodeError> {
        let fields = self.current().and_then(serde_json::Value::as_object);
        Ok(fields.expect("a record").keys().cloned().collect())
    }

    fn enter_field(&mut self, name: &str) -> Result<(), DecodeError> {
        self.0
            .push(self.current().and_then(|value| value.get(name)));
        Ok(())
    }

    fn enter_item(&mut self, index: u32) -> Result<(), DecodeError> {
        self.0
            .push(self.current().and_then(|value| value.get(index as usize)));
        Ok(())
    }

    fn leave(&mut self) {
        self.0.pop();
    }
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

    #[derive(Clone, Debug, PartialEq, HostArguments)]
    enum Side {
        Left,
        FarRight,
    }

    #[derive(Clone, Debug, PartialEq, HostArguments)]
    #[argument(tag = "type", check = Shape::check)]
    enum Shape {
        Nothing,
        Labeled(Row),
        Group {
            children: Vec<Shape>,
            side: Option<Side>,
            #[argument(default = true)]
            open: bool,
        },
    }

    impl Shape {
        fn check(&self) -> Result<(), DecodeError> {
            match self {
                Self::Group { children, .. } if children.is_empty() => {
                    Err(DecodeError::invalid("must not be empty").within("children"))
                }
                _ => Ok(()),
            }
        }
    }

    #[test]
    fn an_enum_is_a_name_or_an_object_tagged_with_one() {
        let value = serde_json::json!({ "type": "group", "side": "farRight", "children": [
            { "type": "nothing" },
            { "type": "labeled", "rowLabel": "a" },
        ] });
        let expected = Shape::Group {
            children: vec![
                Shape::Nothing,
                Shape::Labeled(Row {
                    row_label: "a".into(),
                    detail: None,
                }),
            ],
            side: Some(Side::FarRight),
            open: true,
        };
        assert_eq!(decode_test_value(&value), Ok(expected));
        for (value, expected) in [
            (
                serde_json::json!({ "type": "far" }),
                r#"type must be "nothing", "labeled" or "group""#,
            ),
            (serde_json::json!({}), "type is required"),
            (
                serde_json::json!({ "type": "labeled" }),
                "rowLabel is required",
            ),
            (
                serde_json::json!({ "type": "group", "side": 1, "children": [{ "type": "nothing" }] }),
                r#"side must be "left" or "farRight""#,
            ),
            (
                serde_json::json!({ "type": "group", "children": [{ "type": "group", "children": [] }] }),
                "children[0].children must not be empty",
            ),
        ] {
            assert_eq!(error::<Shape>(value), expected);
        }
    }

    #[test]
    fn the_typescript_type_of_an_enum_can_hold_itself() {
        let mut types = NamedTypes::default();
        assert_eq!(<Shape as ArgumentValue>::typescript(&mut types), "Shape");
        let declarations = types.declarations();
        for expected in [
            r#"{ type: "labeled"; } & Row"#,
            "children: ReadonlyArray<Shape>;",
            r#"side?: "left" | "farRight" | null | undefined;"#,
            "open?: boolean | null | undefined;",
        ] {
            assert!(
                declarations.contains(expected),
                "{expected}:\n{declarations}"
            );
        }
    }

    #[derive(Clone, Debug, PartialEq, HostArguments)]
    #[argument(tag = "type", strict)]
    enum StrictShape {
        Nothing,
        Dot { size: Option<u64> },
    }

    #[derive(Clone, Debug, PartialEq, HostArguments)]
    #[argument(strict)]
    struct StrictRow {
        label: String,
    }

    #[test]
    fn a_strict_type_refuses_unknown_fields() {
        let dot = serde_json::json!({ "type": "dot", "size": 2 });
        assert_eq!(
            decode_test_value(&dot),
            Ok(StrictShape::Dot { size: Some(2) })
        );
        for value in [
            serde_json::json!({ "type": "nothing", "size": 2 }),
            serde_json::json!({ "type": "dot", "size": 2, "color": "red" }),
        ] {
            assert!(error::<StrictShape>(value).ends_with(" is not a known field"));
        }
        assert_eq!(
            error::<StrictRow>(serde_json::json!({ "label": "a", "detail": "b" })),
            "detail is not a known field"
        );
    }

    #[derive(Clone, Debug, PartialEq, HostArguments)]
    struct Mutation {
        #[argument(mutates = Tree)]
        registration: crate::TreeProviderRegistrationId,
    }

    #[test]
    fn arguments_name_the_provider_their_operation_changes() {
        let registration = crate::TreeProviderRegistrationId::new(3);
        assert_eq!(
            HostArguments::provider_mutation(&Mutation { registration }),
            Some(crate::ProviderIdentity::Tree(registration))
        );
    }

    #[derive(Clone, Debug, PartialEq, HostArguments)]
    struct Update {
        icon: Change<String>,
    }

    #[test]
    fn an_update_keeps_clears_or_sets_a_part() {
        for (value, expected) in [
            (serde_json::json!({}), Some("old")),
            (serde_json::json!({ "icon": null }), None),
            (serde_json::json!({ "icon": "new" }), Some("new")),
        ] {
            let mut icon = Some("old".to_owned());
            let update: Update = decode_test_value(&value).unwrap();
            update.icon.apply(&mut icon);
            assert_eq!(icon.as_deref(), expected);
        }
    }

    #[test]
    #[should_panic(expected = "two types are named Row")]
    fn two_types_cannot_share_a_name() {
        let mut types = NamedTypes::default();
        types.declare("Row", "string".into());
        types.declare("Row", "string".into());
        types.declare("Row", "number".into());
    }

    /// The message of the error that decoding `value` gives.
    fn error<T: ArgumentValue + fmt::Debug>(value: serde_json::Value) -> String {
        match decode_test_value::<T>(&value) {
            Err(DecodeError::Field(error)) => error.to_string(),
            other => panic!("expected a field error, got {other:?}"),
        }
    }

    #[test]
    fn a_positive_integer_excludes_zero() {
        assert_eq!(
            decode_test_value(&serde_json::json!(2)),
            Ok(NonZeroU64::new(2).unwrap())
        );
        for value in [serde_json::json!(0), serde_json::json!(1.5), "1".into()] {
            assert_eq!(
                error::<NonZeroU64>(value),
                "arguments must be a positive integer"
            );
        }
    }

    #[test]
    fn a_number_outside_its_type_is_refused() {
        assert_eq!(decode_test_value(&serde_json::json!(-4)), Ok(-4_i64));
        assert_eq!(decode_test_value(&serde_json::json!(-1.5)), Ok(-1.5_f64));
        assert_eq!(decode_test_value(&serde_json::json!(4)), Ok(Count(4)));
        for value in [0.5, 9_007_199_254_740_992.0, -9_007_199_254_740_992.0] {
            assert_eq!(
                error::<i64>(value.into()),
                "arguments must be a safe integer"
            );
        }
        assert_eq!(
            error::<f64>("1".into()),
            "arguments must be a finite number"
        );
        for value in [serde_json::json!(-1), serde_json::json!(1.5), "1".into()] {
            let Err(DecodeError::Field(error)) = decode_test_value::<Count>(&value) else {
                panic!("{value} is not a count");
            };
            assert!(!error.out_of_range);
        }
    }

    #[test]
    fn a_byte_range_must_not_end_before_it_starts() {
        let range = |start: u64, end: u64| {
            decode_test_value::<crate::ByteRange>(
                &serde_json::json!({ "startByteOffset": start, "endByteOffset": end }),
            )
        };
        assert!(range(2, 2).is_ok());
        let Err(DecodeError::Field(error)) = range(3, 2) else {
            panic!("a field error")
        };
        assert!(error.out_of_range);
        assert_eq!(error.to_string(), "arguments must not end before it starts");
    }

    #[test]
    fn a_contribution_command_is_a_name_or_an_object() {
        use crate::{CommandArgumentValue, ContributionCommand};
        for value in [
            serde_json::json!("open"),
            serde_json::json!({ "name": "open" }),
        ] {
            assert_eq!(
                decode_test_value(&value),
                Ok(ContributionCommand::from("open"))
            );
        }
        let value = serde_json::json!({ "name": "open", "arguments": { "ids": [1.0, null] } });
        let command: ContributionCommand = decode_test_value(&value).unwrap();
        assert_eq!(
            command.arguments["ids"],
            CommandArgumentValue::Array(vec![
                CommandArgumentValue::Number(1.0),
                CommandArgumentValue::Null
            ])
        );
        assert_eq!(
            error::<ContributionCommand>(serde_json::json!(7)),
            "arguments must be a name or { name, arguments }"
        );
        assert_eq!(
            error::<ContributionCommand>(serde_json::json!({ "name": "open", "arguments": [] })),
            "arguments must be an object"
        );
    }

    #[test]
    fn json_data_keeps_its_shape_with_safe_integers_restored() {
        let value = |integer: serde_json::Value| {
            serde_json::json!({
                "list": [integer, "a", null, { "on": true }], "half": 0.5, "large": 1e17,
            })
        };
        assert_eq!(
            decode_test_value(&value((-2.0).into())),
            Ok(value((-2).into()))
        );
    }

    #[test]
    fn json_data_has_a_depth_limit() {
        let nested = |depth| (0..depth).fold(serde_json::json!(1), |value, _| [value].into());
        let deepest: serde_json::Value = nested(MAXIMUM_JSON_DEPTH);
        assert_eq!(decode_test_value(&deepest), Ok(deepest));
        assert!(
            error::<serde_json::Value>(nested(MAXIMUM_JSON_DEPTH + 1))
                .ends_with(" is nested too deeply")
        );
    }

    #[test]
    fn a_destination_has_the_fields_of_its_kind() {
        use crate::{DocumentDestination, PaneTarget, PresentationTarget, WindowTarget};
        let pane = PaneTarget {
            window: WindowTarget { window: "w".into() },
            workbench: "b".into(),
            pane: "p".into(),
        };
        let mut value = serde_json::json!({
            "kind": "view", "window": "w", "workbench": "b", "pane": "p",
            "tab": "t", "presentation": "v",
        });
        for (kind, expected) in [
            (
                "window",
                DocumentDestination::Window(WindowTarget { window: "w".into() }),
            ),
            ("pane", DocumentDestination::Pane(pane)),
            (
                "view",
                DocumentDestination::View(PresentationTarget {
                    window: WindowTarget { window: "w".into() },
                    workbench: "b".into(),
                    tab: "t".into(),
                    presentation: "v".into(),
                }),
            ),
        ] {
            value["kind"] = kind.into();
            assert_eq!(decode_test_value(&value), Ok(expected));
        }
        value["kind"] = "tab".into();
        assert_eq!(
            error::<DocumentDestination>(value),
            "arguments has an unknown kind"
        );
    }

    #[test]
    fn a_badge_has_an_icon_or_a_text() {
        use crate::Badge;
        assert_eq!(
            decode_test_value(&serde_json::json!({ "icon": "file" })),
            Ok(Badge::Icon("file".into()))
        );
        assert_eq!(
            decode_test_value(&serde_json::json!({ "text": "M" })),
            Ok(Badge::Text("M".into()))
        );
        for value in [
            serde_json::json!("M"),
            serde_json::json!({}),
            serde_json::json!({ "icon": "file", "text": "M" }),
        ] {
            assert_eq!(
                error::<Badge>(value),
                "arguments must be { icon } or { text }"
            );
        }
        assert_eq!(
            error::<Badge>(serde_json::json!({ "text": "M", "color": "error" })),
            "color is not a known field"
        );
    }

    #[test]
    fn a_badge_is_short_enough_to_paint() {
        use crate::Badge;
        for text in ["M", "MM", "👨‍👩‍👧é"] {
            assert_eq!(
                decode_test_value(&serde_json::json!({ "text": text })),
                Ok(Badge::Text(text.into()))
            );
        }
        for text in ["", "MMM"] {
            assert_eq!(
                error::<Badge>(serde_json::json!({ "text": text })),
                "text must be one or two characters"
            );
        }
        assert_eq!(
            error::<Badge>(serde_json::json!({ "icon": "" })),
            "icon must not be empty"
        );
    }

    #[test]
    fn a_character_is_text_of_one() {
        assert_eq!(decode_test_value(&"λ".into()), Ok('λ'));
        for value in ["".into(), "ab".into(), serde_json::json!(1)] {
            assert_eq!(error::<char>(value), "arguments must be a single character");
        }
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
