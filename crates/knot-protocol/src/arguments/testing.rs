//! Decoding argument values without a JavaScript engine.

use super::*;

/// Decodes a value from JSON instead of JavaScript.
pub fn decode_test_value<T: ArgumentValue>(value: &serde_json::Value) -> Result<T, DecodeError> {
    T::decode(&mut JsonReader(vec![Some(value)]))
}

/// The entered values, of which the last is the current one. A field left out
/// is `None`.
struct JsonReader<'a>(Vec<Option<&'a serde_json::Value>>);

impl<'a> JsonReader<'a> {
    fn current(&self) -> Option<&'a serde_json::Value> {
        *self.0.last().expect("an entered value")
    }
}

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
