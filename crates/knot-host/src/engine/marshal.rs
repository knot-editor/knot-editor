//! Conversion between V8 values and Knot's typed host protocol.

use super::*;
use knot_protocol::{arguments::ValueReader, declarations::DecodeError};

#[derive(Clone, Copy, Debug)]
pub enum BoundaryError {
    Type(&'static str),
    Range(&'static str),
    Host(TransportError),
}

impl From<&'static str> for BoundaryError {
    fn from(message: &'static str) -> Self {
        Self::Type(message)
    }
}

impl fmt::Display for BoundaryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Type(message) | Self::Range(message) => formatter.write_str(message),
            Self::Host(error) => formatter.write_str(error.code()),
        }
    }
}

pub(super) fn boundary_exception<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    error: BoundaryError,
) -> v8::Local<'s, v8::Value> {
    let text = match error {
        BoundaryError::Type(message) | BoundaryError::Range(message) => message,
        BoundaryError::Host(code) => code.code(),
    };
    let message = v8::String::new(scope, text).unwrap_or_else(|| v8::String::empty(scope));
    match error {
        BoundaryError::Type(_) => v8::Exception::type_error(scope, message),
        BoundaryError::Range(_) => v8::Exception::range_error(scope, message),
        BoundaryError::Host(code) => {
            let exception = v8::Exception::error(scope, message);
            if let Ok(object) = v8::Local::<v8::Object>::try_from(exception) {
                for (key, value) in [("name", "KnotHostError"), ("code", code.code())] {
                    if let (Some(key), Some(value)) =
                        (v8::String::new(scope, key), v8::String::new(scope, value))
                    {
                        let _ = object.set(scope, key.into(), value.into());
                    }
                }
            }
            exception
        }
    }
}

/// The author-side exception for `error`.
fn decode_exception<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    error: &DecodeError,
) -> v8::Local<'s, v8::Value> {
    match error {
        DecodeError::Type(message) => boundary_exception(scope, BoundaryError::Type(message)),
        DecodeError::Range(message) => boundary_exception(scope, BoundaryError::Range(message)),
        DecodeError::Host(error) => boundary_exception(scope, BoundaryError::Host(*error)),
        DecodeError::Field(error) => {
            let message = dynamic_v8_string(scope, &error.to_string())
                .unwrap_or_else(|| v8::String::empty(scope));
            if error.out_of_range {
                v8::Exception::range_error(scope, message)
            } else {
                v8::Exception::type_error(scope, message)
            }
        }
        DecodeError::Thrown => unreachable!("a pending exception is left to V8"),
    }
}

/// Allocates a dynamic V8 string, clearing any non-termination exception V8
/// raises when the text exceeds its string limit.
fn dynamic_v8_string<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    text: &str,
) -> Option<v8::Local<'s, v8::String>> {
    v8::tc_scope!(let try_catch, scope);
    let value = v8::String::new(try_catch, text);
    if value.is_none() && !try_catch.has_terminated() {
        try_catch.reset();
    }
    value
}

fn parse_v8_json_string<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    json: v8::Local<'s, v8::String>,
) -> Option<v8::Local<'s, v8::Value>> {
    v8::tc_scope!(let try_catch, scope);
    let value = v8::json::parse(try_catch, json);
    if value.is_none() && !try_catch.has_terminated() {
        try_catch.reset();
    }
    value
}

fn parse_v8_json<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    json: &str,
) -> Option<v8::Local<'s, v8::Value>> {
    let json = dynamic_v8_string(scope, json)?;
    parse_v8_json_string(scope, json)
}

pub fn host_request_callback<'s, 'i>(
    scope: &mut v8::PinnedRef<'s, v8::HandleScope<'i>>,
    arguments: v8::FunctionCallbackArguments<'s>,
    mut result: v8::ReturnValue,
) {
    #[cfg(any(test, feature = "test-support"))]
    let configured_error = scope
        .get_slot::<Arc<RuntimeLocalState>>()
        .and_then(|state| state.host_error.lock().take());
    #[cfg(not(any(test, feature = "test-support")))]
    let configured_error: Option<HostFailure> = None;
    let Some(resolver) = v8::PromiseResolver::new(scope) else {
        if !scope.is_execution_terminating() {
            scope.terminate_execution();
        }
        return;
    };
    let reject = |scope: &mut v8::PinnedRef<'s, v8::HandleScope<'i>>,
                  active: bool,
                  exception: v8::Local<'s, v8::Value>,
                  mut result: v8::ReturnValue| {
        if resolver.reject(scope, exception) != Some(true)
            && active
            && !scope.is_execution_terminating()
        {
            scope.terminate_execution();
            return;
        }
        result.set(resolver.get_promise(scope).into());
    };
    if let Some(error) = configured_error {
        let active = scope
            .get_slot::<Arc<RuntimeLocalState>>()
            .is_none_or(|state| state.status.load(Ordering::Acquire) == ACTIVE);
        let exception = host_failure_exception(scope, &error);
        reject(scope, active, exception, result);
        return;
    }
    let Some(state) = scope.get_slot::<Arc<RuntimeLocalState>>().cloned() else {
        let exception = boundary_exception(
            scope,
            BoundaryError::Host(TransportError::UnsupportedOperation),
        );
        reject(scope, true, exception, result);
        return;
    };
    if state.status.load(Ordering::Acquire) != ACTIVE {
        let exception = boundary_exception(scope, BoundaryError::Host(TransportError::Cancelled));
        reject(scope, false, exception, result);
        return;
    }
    let invocation = match optional_u64(scope, arguments.get(0), "UnsupportedOperation") {
        Ok(value) => value.map(CommandInvocationId::new),
        Err(error) => {
            let active = state.status.load(Ordering::Acquire) == ACTIVE;
            let exception = boundary_exception(scope, error);
            reject(scope, active, exception, result);
            return;
        }
    };
    let parsed = parse_host_operation(scope, &arguments);
    let sender = state.event_sender.lock().clone();
    let root = frame_root(scope);
    let (operation, kind) = match parsed {
        Ok(parsed) => parsed,
        // The facade's async request turns the pending exception into a rejection.
        Err(DecodeError::Thrown) => return,
        Err(error) => {
            let active = state.status.load(Ordering::Acquire) == ACTIVE;
            let exception = decode_exception(scope, &error);
            reject(scope, active, exception, result);
            return;
        }
    };
    if state.status.load(Ordering::Acquire) != ACTIVE || scope.is_execution_terminating() {
        let exception = boundary_exception(scope, BoundaryError::Host(TransportError::Cancelled));
        reject(scope, false, exception, result);
        return;
    }
    let Some(sender) = sender else {
        let exception = boundary_exception(
            scope,
            BoundaryError::Host(TransportError::UnsupportedOperation),
        );
        reject(scope, true, exception, result);
        return;
    };
    let Ok(request_value) =
        state
            .next_request
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |next| {
                next.checked_add(1)
            })
    else {
        let exception = boundary_exception(
            scope,
            BoundaryError::Host(TransportError::UnsupportedOperation),
        );
        reject(scope, true, exception, result);
        return;
    };
    let id = RequestId::new(request_value);
    state.pending.lock().insert(
        id,
        PendingRequest {
            root,
            invocation,
            operation: kind,
            resolver: Some(v8::Global::new(scope, resolver)),
            response_queued: false,
            provider_mutation: operation.provider_mutation(),
        },
    );
    if sender
        .send(EngineEvent::Request(HostRequest {
            extension: state.key.extension,
            lifecycle: state.key.lifecycle,
            id,
            invocation,
            operation,
        }))
        .is_err()
    {
        state.pending.lock().remove(&id);
        let active = state.status.load(Ordering::Acquire) == ACTIVE;
        let exception = boundary_exception(scope, BoundaryError::Host(TransportError::Cancelled));
        reject(scope, active, exception, result);
        return;
    }
    result.set(resolver.get_promise(scope).into());
}

/// `encodeAnswer(kind, value)` checks what a surface's callback returned and returns
/// it as JSON text, or throws with the path of the bad field.
pub(super) fn encode_answer_callback<'s, 'i>(
    scope: &mut v8::PinnedRef<'s, v8::HandleScope<'i>>,
    arguments: v8::FunctionCallbackArguments<'s>,
    mut result: v8::ReturnValue,
) {
    let kind = arguments.get(0).to_rust_string_lossy(scope);
    let mut reader = DeclarationReader {
        scope,
        arguments: &arguments,
        entered: vec![arguments.get(1)],
    };
    let error = match knot_protocol::answers::encode(&kind, &mut reader) {
        Ok(text) => match dynamic_v8_string(scope, &text) {
            Some(text) => return result.set(text.into()),
            None => DecodeError::Range("the answer is too large"),
        },
        Err(DecodeError::Thrown) => return,
        Err(error) => error,
    };
    if !scope.is_execution_terminating() {
        let exception = decode_exception(scope, &error);
        scope.throw_exception(exception);
    }
}

/// Record one `console` call at the level that matches its method; `log` is
/// `info`. The target is fixed because a record's target is static, so the
/// package travels as a field.
fn console(package: &str, method: &str, message: &str) {
    let text = format!("console.{method}: {message}");
    match method {
        "debug" => tracing::debug!(target: "knot::extension", package, "{text}"),
        "warn" => tracing::warn!(target: "knot::extension", package, "{text}"),
        "error" => tracing::error!(target: "knot::extension", package, "{text}"),
        _ => tracing::info!(target: "knot::extension", package, "{text}"),
    }
}

/// Writes `console` output to the application log.
pub(super) fn log_callback<'s, 'i>(
    scope: &mut v8::PinnedRef<'s, v8::HandleScope<'i>>,
    arguments: v8::FunctionCallbackArguments<'s>,
    _result: v8::ReturnValue,
) {
    if arguments.get(0).is_string() && arguments.get(1).is_string() {
        let name = scope
            .get_slot::<Arc<RuntimeLocalState>>()
            .and_then(|state| state.name.clone());
        console(
            name.as_deref().unwrap_or("extension"),
            &arguments.get(0).to_rust_string_lossy(scope),
            &arguments.get(1).to_rust_string_lossy(scope),
        );
    }
}

pub(super) fn cancellation_listener_failure_callback<'s, 'i>(
    scope: &mut v8::PinnedRef<'s, v8::HandleScope<'i>>,
    arguments: v8::FunctionCallbackArguments<'s>,
    _result: v8::ReturnValue,
) {
    if !arguments.get(0).is_string() {
        return;
    }
    let message = arguments.get(0).to_rust_string_lossy(scope);
    let task = frame_task(scope);
    let package = scope
        .get_slot::<Arc<RuntimeLocalState>>()
        .map_or_else(|| "unknown".to_owned(), |state| state.package_label());
    tracing::error!(
        target: "knot::extensions",
        package,
        "cancellation listener of {} failed: {message}",
        task.as_deref().unwrap_or("an unknown task"),
    );
}

/// `timer("start", delay)` returns a new timer's ID, `timer("restart", id,
/// delay)` arms it again, and `timer("cancel", id)` disarms it. A delay is in
/// milliseconds; an undefined one expires immediately.
pub(super) fn timer_callback<'s, 'i>(
    scope: &mut v8::PinnedRef<'s, v8::HandleScope<'i>>,
    arguments: v8::FunctionCallbackArguments<'s>,
    mut result: v8::ReturnValue,
) {
    let Some(state) = scope.get_slot::<Arc<RuntimeLocalState>>().cloned() else {
        return;
    };
    let delay = |value: v8::Local<v8::Value>| {
        value
            .is_number()
            .then(|| value.number_value(scope))
            .flatten()
            .map(|milliseconds| Duration::from_secs_f64(milliseconds.max(0.0) / 1000.0))
    };
    let operation = arguments.get(0).to_rust_string_lossy(scope);
    let id = arguments
        .get(1)
        .is_number()
        .then(|| arguments.get(1).integer_value(scope))
        .flatten()
        .and_then(|id| u64::try_from(id).ok());
    let mut timers = state.timers.lock();
    let Some(timers) = timers.as_mut() else {
        return;
    };
    match (operation.as_str(), id) {
        ("start", _) => {
            let delay = delay(arguments.get(1));
            result.set_double(timers.start(delay) as f64);
        }
        ("restart", Some(id)) => timers.restart(id, delay(arguments.get(2))),
        ("cancel", Some(id)) => timers.cancel(id),
        _ => {}
    }
}

/// Reads, and with an argument replaces, the frame carried by the running
/// continuation; the previous value is returned.
pub(super) fn frame_callback<'s, 'i>(
    scope: &mut v8::PinnedRef<'s, v8::HandleScope<'i>>,
    arguments: v8::FunctionCallbackArguments<'s>,
    mut result: v8::ReturnValue,
) {
    result.set(scope.get_continuation_preserved_embedder_data());
    if arguments.length() > 0 {
        scope.set_continuation_preserved_embedder_data(arguments.get(0));
    }
}

/// The invocation the running continuation belongs to, read from the frame
/// that rides with it.
fn frame_root(scope: &mut v8::PinnedRef<'_, v8::HandleScope<'_>>) -> Option<RootId> {
    let frame =
        v8::Local::<v8::Object>::try_from(scope.get_continuation_preserved_embedder_data()).ok()?;
    let key = v8::String::new(scope, "root")?;
    let value = frame.get(scope, key.into())?;
    let root = value.number_value(scope).filter(|_| value.is_number())?;
    Some(RootId::new(root as u64))
}

/// The label of the task the running continuation serves, read from its
/// frame.
fn frame_task(scope: &mut v8::PinnedRef<'_, v8::HandleScope<'_>>) -> Option<String> {
    let frame =
        v8::Local::<v8::Object>::try_from(scope.get_continuation_preserved_embedder_data()).ok()?;
    let key = v8::String::new(scope, "task")?;
    let value = frame.get(scope, key.into())?;
    value.is_string().then(|| value.to_rust_string_lossy(scope))
}

/// Starts a turn of `root`, which serves the task `label`: continuations
/// created from here on carry its frame.
pub(super) fn enter_root_frame(scope: &mut v8::PinScope<'_, '_>, root: RootId, label: &str) {
    let frame = task_frame(scope, label);
    if let Some(key) = v8::String::new(scope, "root") {
        let value = v8::Number::new(scope, root.value() as f64);
        frame.set(scope, key.into(), value.into());
    }
    scope.set_continuation_preserved_embedder_data(frame.into());
}

/// Starts a turn that serves the task `label` outside any root, such as a
/// cancellation.
pub(super) fn enter_task_frame(scope: &mut v8::PinScope<'_, '_>, label: &str) {
    let frame = task_frame(scope, label);
    scope.set_continuation_preserved_embedder_data(frame.into());
}

fn task_frame<'s>(scope: &mut v8::PinScope<'s, '_>, label: &str) -> v8::Local<'s, v8::Object> {
    let frame = v8::Object::new(scope);
    if let (Some(key), Some(value)) = (
        v8::String::new(scope, "task"),
        v8::String::new(scope, label),
    ) {
        frame.set(scope, key.into(), value.into());
    }
    frame
}

/// Ends a turn: the next synchronous code runs with no frame.
pub(super) fn leave_frame(scope: &mut v8::PinScope<'_, '_>) {
    let undefined = v8::undefined(scope);
    scope.set_continuation_preserved_embedder_data(undefined.into());
}

pub(super) fn keybinding_callback<'s, 'i>(
    scope: &mut v8::PinnedRef<'s, v8::HandleScope<'i>>,
    arguments: v8::FunctionCallbackArguments<'s>,
    _result: v8::ReturnValue,
) {
    let Some(state) = scope.get_slot::<Arc<RuntimeLocalState>>().cloned() else {
        return;
    };
    let mutation = parse_keybinding_mutation(scope, &arguments)
        .unwrap_or_else(|message| KeybindingMutation::Invalid(message.to_string()));
    state.keybinding_mutations.lock().push(mutation);
}

pub(super) fn parse_keybinding_mutation<'s, 'i>(
    scope: &mut v8::PinnedRef<'s, v8::HandleScope<'i>>,
    arguments: &v8::FunctionCallbackArguments<'s>,
) -> Result<KeybindingMutation, BoundaryError> {
    let operation = required_string(scope, arguments.get(0), "invalid keybinding operation")?;
    let key = required_string(scope, arguments.get(1), "key must be a string")?;
    if operation == "invalid" {
        return Ok(KeybindingMutation::Invalid(key));
    }
    let options = arguments.get(3);
    let (view, context) = if options.is_null_or_undefined() {
        (None, None)
    } else {
        if options.is_array() || options.is_function() {
            return Err("options must be an object".into());
        }
        let object =
            v8::Local::<v8::Object>::try_from(options).map_err(|_| "options must be an object")?;
        let view = property(scope, object, "view", "invalid view selector")?;
        let view = optional_string(scope, view, "view must be a string")?;
        let context = property(scope, object, "context", "invalid key context")?;
        let context = optional_string(scope, context, "context must be a string")?;
        (view, context)
    };
    match operation.as_str() {
        "remove" => Ok(KeybindingMutation::Remove { key, view, context }),
        "removeText" => Ok(KeybindingMutation::RemoveText { view, context }),
        "setText" => {
            let value = arguments.get(2);
            let command = if value.is_null() {
                None
            } else if value.is_string() {
                Some(required_string(scope, value, "text command must be a string or null")?.into())
            } else {
                return Err("text command must be a string or null".into());
            };
            Ok(KeybindingMutation::SetText {
                view,
                context,
                command,
            })
        }
        "set" => {
            let value = arguments.get(2);
            let command = if value.is_null() {
                None
            } else if value.is_string() {
                Some(Command {
                    name: required_string(scope, value, "command must be a string or object")?
                        .into(),
                    arguments: CommandArgumentValue::Null,
                })
            } else {
                if value.is_array() || value.is_function() {
                    return Err("command must be a string or object".into());
                }
                let object = v8::Local::<v8::Object>::try_from(value)
                    .map_err(|_| "command must be a string or object")?;
                let name = property(scope, object, "name", "invalid command name")?;
                let name = required_string(scope, name, "command name must be a string")?;
                let arguments_value =
                    property(scope, object, "arguments", "invalid command arguments")?;
                let command_arguments = if arguments_value.is_undefined() {
                    CommandArgumentValue::Null
                } else {
                    command_argument_from_v8(scope, arguments_value)
                        .map_err(|_| "command arguments must be JSON-compatible")?
                };
                Some(Command {
                    name: name.into(),
                    arguments: command_arguments,
                })
            };
            Ok(KeybindingMutation::Set {
                key,
                view,
                context,
                command,
            })
        }
        _ => Err("invalid keybinding operation".into()),
    }
}

pub(super) fn document_destination_from_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> Result<Option<knot_protocol::DocumentDestination>, BoundaryError> {
    use knot_protocol::{DocumentDestination, PaneTarget, PresentationTarget, WindowTarget};
    if value.is_null_or_undefined() {
        return Ok(None);
    }
    let object = v8::Local::<v8::Object>::try_from(value)
        .map_err(|_| BoundaryError::Type("invalid destination"))?;
    let window = WindowTarget {
        window: string_property(scope, object, "window")?,
    };
    let kind = string_property(scope, object, "kind")?;
    if kind == "window" {
        return Ok(Some(DocumentDestination::Window(window)));
    }
    let pane = PaneTarget {
        window,
        workbench: string_property(scope, object, "workbench")?,
        pane: string_property(scope, object, "pane")?,
    };
    match kind.as_str() {
        "pane" => Ok(Some(DocumentDestination::Pane(pane))),
        "view" => Ok(Some(DocumentDestination::View(PresentationTarget {
            pane,
            tab: string_property(scope, object, "tab")?,
            presentation: string_property(scope, object, "presentation")?,
        }))),
        _ => Err(BoundaryError::Type("invalid destination kind")),
    }
}

pub(super) fn workspace_root_uris<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> Result<Vec<String>, BoundaryError> {
    let array = v8::Local::<v8::Array>::try_from(value)
        .map_err(|_| BoundaryError::Type("workspace roots must be an array"))?;
    let mut roots = Vec::with_capacity(array.length() as usize);
    for index in 0..array.length() {
        let uri = array
            .get_index(scope, index)
            .ok_or("invalid workspace root")?;
        roots.push(required_string(
            scope,
            uri,
            "workspace root URI must be text",
        )?);
    }
    Ok(roots)
}

/// How deep the values of one call may nest, which bounds the stack that
/// decoding a value holding its own kind takes.
const MAXIMUM_VALUE_DEPTH: usize = 256;

pub(super) struct DeclarationReader<'a, 's, 'i> {
    scope: &'a mut v8::PinnedRef<'s, v8::HandleScope<'i>>,
    arguments: &'a v8::FunctionCallbackArguments<'s>,
    /// The named arguments followed by the values entered inside them.
    entered: Vec<v8::Local<'s, v8::Value>>,
}

impl<'s> DeclarationReader<'_, 's, '_> {
    fn current(&self) -> v8::Local<'s, v8::Value> {
        *self.entered.last().expect("a value to read")
    }

    fn enter(&mut self, value: Option<v8::Local<'s, v8::Value>>) -> Result<(), DecodeError> {
        let value = value.ok_or(DecodeError::Thrown)?;
        if self.entered.len() > MAXIMUM_VALUE_DEPTH {
            return Err(DecodeError::invalid("is nested too deeply"));
        }
        self.entered.push(value);
        Ok(())
    }
}

impl ValueReader for DeclarationReader<'_, '_, '_> {
    fn is_undefined(&self) -> bool {
        self.current().is_undefined()
    }

    fn is_null(&self) -> bool {
        self.current().is_null()
    }

    fn is_record(&self) -> bool {
        let value = self.current();
        value.is_object() && !value.is_array() && !value.is_function()
    }

    fn text(&mut self) -> Option<String> {
        let value = self.current();
        value
            .is_string()
            .then(|| value.to_rust_string_lossy(self.scope))
    }

    fn boolean(&self) -> Option<bool> {
        let value = self.current();
        value.is_boolean().then(|| value.is_true())
    }

    fn number(&self) -> Option<f64> {
        v8::Local::<v8::Number>::try_from(self.current())
            .ok()
            .map(|number| number.value())
    }

    fn length(&self) -> Option<u32> {
        v8::Local::<v8::Array>::try_from(self.current())
            .ok()
            .map(|array| array.length())
    }

    fn keys(&mut self) -> Result<Vec<String>, DecodeError> {
        let object = v8::Local::<v8::Object>::try_from(self.current()).expect("a record");
        let names = object
            .get_own_property_names(
                self.scope,
                v8::GetPropertyNamesArgs {
                    key_conversion: v8::KeyConversionMode::ConvertToString,
                    ..Default::default()
                },
            )
            .ok_or(DecodeError::Thrown)?;
        (0..names.length())
            .map(|index| {
                let name = names
                    .get_index(self.scope, index)
                    .ok_or(DecodeError::Thrown)?;
                Ok(name.to_rust_string_lossy(self.scope))
            })
            .collect()
    }

    fn enter_field(&mut self, name: &str) -> Result<(), DecodeError> {
        let object = v8::Local::<v8::Object>::try_from(self.current()).expect("a record");
        let key =
            v8::String::new_from_utf8(self.scope, name.as_bytes(), v8::NewStringType::Internalized)
                .ok_or(DecodeError::Thrown)?;
        let value = object.get(self.scope, key.into());
        self.enter(value)
    }

    fn enter_item(&mut self, index: u32) -> Result<(), DecodeError> {
        let array = v8::Local::<v8::Array>::try_from(self.current()).expect("an array");
        let value = array.get_index(self.scope, index);
        self.enter(value)
    }

    fn leave(&mut self) {
        self.entered.pop();
    }
}

impl knot_protocol::declarations::ArgumentReader for DeclarationReader<'_, '_, '_> {
    fn named(&mut self) -> &mut dyn ValueReader {
        self.entered = vec![self.arguments.get(2)];
        self
    }

    fn optional_integer(&mut self, index: usize) -> Result<Option<u64>, DecodeError> {
        optional_u64(
            self.scope,
            self.arguments.get(index as i32),
            "InvalidTarget",
        )
        .map_err(declaration_decode_error)
    }
    fn command_arguments(&mut self, index: usize) -> Result<CommandArgumentValue, DecodeError> {
        command_argument_from_v8(self.scope, self.arguments.get(index as i32))
            .map_err(declaration_decode_error)
    }
    fn outcome(&mut self, index: usize) -> Result<CommandOutcome, DecodeError> {
        command_outcome_from_v8(self.scope, self.arguments.get(index as i32))
            .map_err(|_| DecodeError::Type("UnsupportedOperation"))
    }

    fn range(&mut self, index: usize) -> Result<Option<ByteRange>, DecodeError> {
        optional_byte_range(self.scope, self.arguments.get(index as i32))
            .map_err(declaration_decode_error)
    }
    fn edits(&mut self, index: usize) -> Result<Vec<TextEdit>, DecodeError> {
        text_edits(self.scope, self.arguments.get(index as i32)).map_err(declaration_decode_error)
    }
    fn contributions(&mut self, index: usize) -> Result<Vec<EditorContribution>, DecodeError> {
        editor_contributions(self.scope, self.arguments.get(index as i32))
            .map_err(declaration_decode_error)
    }

    fn optional_text(
        &mut self,
        index: usize,
        message: &'static str,
    ) -> Result<Option<String>, DecodeError> {
        optional_string(self.scope, self.arguments.get(index as i32), message)
            .map_err(declaration_decode_error)
    }
    fn optional_boolean(
        &mut self,
        index: usize,
        message: &'static str,
    ) -> Result<Option<bool>, DecodeError> {
        let value = self.arguments.get(index as i32);
        if value.is_null_or_undefined() {
            Ok(None)
        } else if value.is_boolean() {
            Ok(Some(value.is_true()))
        } else {
            Err(DecodeError::Type(message))
        }
    }
    fn text_list(&mut self, index: usize) -> Result<Vec<String>, DecodeError> {
        workspace_root_uris(self.scope, self.arguments.get(index as i32))
            .map_err(declaration_decode_error)
    }

    fn integer(&mut self, index: usize) -> Result<u64, DecodeError> {
        argument_u64(self.scope, self.arguments, index as i32).map_err(declaration_decode_error)
    }

    fn text(&mut self, index: usize, message: &'static str) -> Result<String, DecodeError> {
        required_string(self.scope, self.arguments.get(index as i32), message)
            .map_err(declaration_decode_error)
    }
    fn destination(
        &mut self,
        index: usize,
    ) -> Result<Option<knot_protocol::DocumentDestination>, DecodeError> {
        document_destination_from_v8(self.scope, self.arguments.get(index as i32))
            .map_err(declaration_decode_error)
    }
}

pub(super) fn declaration_decode_error(error: BoundaryError) -> DecodeError {
    match error {
        BoundaryError::Type(message) => DecodeError::Type(message),
        BoundaryError::Range(message) => DecodeError::Range(message),
        BoundaryError::Host(_) => unreachable!("argument decoding returns author errors"),
    }
}

pub(super) fn parse_host_operation<'s, 'i>(
    scope: &mut v8::PinnedRef<'s, v8::HandleScope<'i>>,
    arguments: &v8::FunctionCallbackArguments<'s>,
) -> Result<(knot_protocol::declarations::DeclaredRequest, &'static str), DecodeError> {
    let operation = required_string(scope, arguments.get(1), "operation must be text")
        .map_err(declaration_decode_error)?;
    if let Some(descriptor) = knot_protocol::declarations::registry().get(&operation) {
        let request = descriptor.decode(&mut DeclarationReader {
            scope,
            arguments,
            entered: Vec::new(),
        })?;
        return Ok((request, descriptor.name));
    }
    Err(DecodeError::Host(TransportError::UnsupportedOperation))
}

pub(super) fn optional_u64(
    scope: &mut v8::PinnedRef<'_, v8::HandleScope>,
    value: v8::Local<'_, v8::Value>,
    error: &'static str,
) -> Result<Option<u64>, BoundaryError> {
    if value.is_null_or_undefined() {
        Ok(None)
    } else {
        value_u64(scope, value, error).map(Some)
    }
}

pub(super) fn argument_u64(
    scope: &mut v8::PinnedRef<'_, v8::HandleScope>,
    arguments: &v8::FunctionCallbackArguments,
    index: i32,
) -> Result<u64, BoundaryError> {
    value_u64(scope, arguments.get(index), "UnsupportedOperation")
}

pub fn value_u64(
    scope: &mut v8::PinnedRef<'_, v8::HandleScope>,
    value: v8::Local<'_, v8::Value>,
    _error: &'static str,
) -> Result<u64, BoundaryError> {
    if !value.is_number() {
        return Err(BoundaryError::Type("expected a number"));
    }
    let number = value
        .number_value(scope)
        .ok_or(BoundaryError::Type("expected a number"))?;
    if !number.is_finite()
        || number < 0.0
        || number.fract() != 0.0
        || number > 9_007_199_254_740_991.0
    {
        return Err(BoundaryError::Range("expected a nonnegative safe integer"));
    }
    Ok(number as u64)
}

pub(super) fn value_usize(
    scope: &mut v8::PinnedRef<'_, v8::HandleScope>,
    value: v8::Local<'_, v8::Value>,
    error: &'static str,
) -> Result<usize, BoundaryError> {
    usize::try_from(value_u64(scope, value, error)?)
        .map_err(|_| BoundaryError::Range("integer exceeds native coordinates"))
}

pub(super) fn property<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
    error: &'static str,
) -> Result<v8::Local<'s, v8::Value>, BoundaryError> {
    let key = v8::String::new(scope, name).ok_or(error)?;
    object.get(scope, key.into()).ok_or(error.into())
}

pub(super) fn required_string(
    scope: &mut v8::PinnedRef<'_, v8::HandleScope>,
    value: v8::Local<'_, v8::Value>,
    error: &'static str,
) -> Result<String, BoundaryError> {
    if !value.is_string() {
        return Err(error.into());
    }
    Ok(value.to_rust_string_lossy(scope))
}

pub(super) fn optional_string(
    scope: &mut v8::PinnedRef<'_, v8::HandleScope>,
    value: v8::Local<'_, v8::Value>,
    error: &'static str,
) -> Result<Option<String>, BoundaryError> {
    if value.is_null_or_undefined() {
        Ok(None)
    } else {
        required_string(scope, value, error).map(Some)
    }
}

pub(super) fn optional_byte_range<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> Result<Option<ByteRange>, BoundaryError> {
    if value.is_null_or_undefined() {
        return Ok(None);
    }
    byte_range(scope, value).map(Some)
}

pub(super) fn byte_range<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> Result<ByteRange, BoundaryError> {
    let object = v8::Local::<v8::Object>::try_from(value).map_err(|_| "InvalidRange")?;
    let start = property(scope, object, "startByteOffset", "InvalidRange")?;
    let start_byte_offset = value_usize(scope, start, "InvalidRange")?;
    let end = property(scope, object, "endByteOffset", "InvalidRange")?;
    let end_byte_offset = value_usize(scope, end, "InvalidRange")?;
    if start_byte_offset > end_byte_offset {
        return Err(BoundaryError::Range("range endpoints must be ordered"));
    }
    Ok(ByteRange {
        start_byte_offset,
        end_byte_offset,
    })
}

pub(super) fn text_edits(
    scope: &mut v8::PinnedRef<'_, v8::HandleScope>,
    value: v8::Local<'_, v8::Value>,
) -> Result<Vec<TextEdit>, BoundaryError> {
    let array = v8::Local::<v8::Array>::try_from(value).map_err(|_| "InvalidEditBatch")?;
    let mut edits = Vec::with_capacity(array.length() as usize);
    for index in 0..array.length() {
        let value = array.get_index(scope, index).ok_or("InvalidEditBatch")?;
        let object = v8::Local::<v8::Object>::try_from(value).map_err(|_| "InvalidEditBatch")?;
        let range = property(scope, object, "range", "InvalidEditBatch")?;
        let range = byte_range(scope, range)?;
        let text = property(scope, object, "text", "InvalidEditBatch")?;
        edits.push(TextEdit {
            range,
            text: required_string(scope, text, "InvalidEditBatch")?,
        });
    }
    Ok(edits)
}

pub(super) fn editor_contributions(
    scope: &mut v8::PinnedRef<'_, v8::HandleScope>,
    value: v8::Local<'_, v8::Value>,
) -> Result<Vec<EditorContribution>, BoundaryError> {
    let error = "UnsupportedOperation";
    let array = v8::Local::<v8::Array>::try_from(value).map_err(|_| error)?;
    let mut contributions = Vec::with_capacity(array.length() as usize);
    for index in 0..array.length() {
        let value = array.get_index(scope, index).ok_or(error)?;
        let object = v8::Local::<v8::Object>::try_from(value).map_err(|_| error)?;
        let range_value = property(scope, object, "range", error)?;
        let range = byte_range(scope, range_value)?;
        let decoration_value = property(scope, object, "decoration", error)?;
        let decoration = if decoration_value.is_null_or_undefined() {
            None
        } else {
            let decoration =
                v8::Local::<v8::Object>::try_from(decoration_value).map_err(|_| error)?;
            let color_value = property(scope, decoration, "color", error)?;
            let style_value = property(scope, decoration, "style", error)?;
            let style = match required_string(scope, style_value, error)?.as_str() {
                "background" => DecorationStyle::Background,
                "line" => DecorationStyle::Line,
                "underline" => DecorationStyle::Underline,
                "wavy" => DecorationStyle::Wavy,
                "text" => DecorationStyle::Text,
                _ => return Err(error.into()),
            };
            Some(Decoration {
                color: required_string(scope, color_value, error)?,
                style,
                font: font_face(scope, decoration)?,
            })
        };
        let gutter_value = property(scope, object, "gutter", error)?;
        let gutter = if gutter_value.is_null_or_undefined() {
            None
        } else {
            let gutter = v8::Local::<v8::Object>::try_from(gutter_value).map_err(|_| error)?;
            let color_value = property(scope, gutter, "color", error)?;
            let style_value = property(scope, gutter, "style", error)?;
            let style = match required_string(scope, style_value, error)?.as_str() {
                "dot" => GutterStyle::Dot,
                "bar" => GutterStyle::Bar,
                "deletion" => GutterStyle::Deletion,
                _ => return Err(error.into()),
            };
            let hover_value = property(scope, gutter, "hover", error)?;
            let hover = if hover_value.is_null_or_undefined() {
                None
            } else {
                Some(required_string(scope, hover_value, error)?)
            };
            Some(GutterMark {
                color: required_string(scope, color_value, error)?,
                style,
                hover,
            })
        };
        let command_value = property(scope, object, "command", error)?;
        let command = if command_value.is_null_or_undefined() {
            None
        } else {
            let command = v8::Local::<v8::Object>::try_from(command_value).map_err(|_| error)?;
            let name_value = property(scope, command, "name", error)?;
            let arguments_value = property(scope, command, "arguments", error)?;
            let CommandArgumentValue::Object(arguments) =
                command_argument_from_v8(scope, arguments_value)?
            else {
                return Err(error.into());
            };
            Some(ContributionCommand {
                name: required_string(scope, name_value, error)?,
                arguments,
            })
        };
        let change_value = property(scope, object, "change", error)?;
        let change = if change_value.is_null_or_undefined() {
            None
        } else {
            Some(
                match required_string(scope, change_value, error)?.as_str() {
                    "added" => ContributionChange::Added,
                    "modified" => ContributionChange::Modified,
                    "removed" => ContributionChange::Removed,
                    _ => return Err(error.into()),
                },
            )
        };
        let virtual_text_value = property(scope, object, "virtualText", error)?;
        let virtual_text = if virtual_text_value.is_null_or_undefined() {
            None
        } else {
            let virtual_text =
                v8::Local::<v8::Object>::try_from(virtual_text_value).map_err(|_| error)?;
            let (text, styles) = styled_text(scope, virtual_text, "text")?;
            let placement_value = property(scope, virtual_text, "placement", error)?;
            let placement = match required_string(scope, placement_value, error)?.as_str() {
                "before" => VirtualTextPlacement::Before,
                "after" => VirtualTextPlacement::After,
                "endOfLine" => VirtualTextPlacement::EndOfLine,
                "rightAligned" => VirtualTextPlacement::RightAligned,
                _ => return Err(error.into()),
            };
            let hover_value = property(scope, virtual_text, "hover", error)?;
            let hover = if hover_value.is_null_or_undefined() {
                None
            } else {
                Some(required_string(scope, hover_value, error)?)
            };
            Some(VirtualText {
                text,
                styles,
                placement,
                hover,
            })
        };
        contributions.push(EditorContribution {
            range,
            decoration,
            gutter,
            command,
            change,
            virtual_text,
        });
    }
    Ok(contributions)
}

pub(super) enum JsonFrame<'s> {
    Array {
        object: v8::Local<'s, v8::Object>,
        values: Vec<v8::Local<'s, v8::Value>>,
        next: usize,
        result: Vec<CommandArgumentValue>,
    },
    Object {
        object: v8::Local<'s, v8::Object>,
        keys: Vec<String>,
        values: Vec<v8::Local<'s, v8::Value>>,
        next: usize,
        result: std::collections::BTreeMap<String, CommandArgumentValue>,
    },
}

impl JsonFrame<'_> {
    fn object(&self) -> v8::Local<'_, v8::Object> {
        match self {
            Self::Array { object, .. } | Self::Object { object, .. } => *object,
        }
    }
}

pub(super) fn command_argument_from_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> Result<CommandArgumentValue, BoundaryError> {
    let mut frames: Vec<JsonFrame<'s>> = Vec::new();
    let mut current = value;
    loop {
        let mut decoded = if current.is_null() {
            CommandArgumentValue::Null
        } else if current.is_boolean() {
            CommandArgumentValue::Boolean(current.boolean_value(scope))
        } else if current.is_string() {
            CommandArgumentValue::String(current.to_rust_string_lossy(scope))
        } else if current.is_number() {
            let number = current
                .number_value(scope)
                .ok_or("expected a JSON number")?;
            if !number.is_finite() {
                return Err(BoundaryError::Type("JSON numbers must be finite"));
            }
            CommandArgumentValue::Number(number)
        } else {
            if current.is_function() || !current.is_object() {
                return Err(BoundaryError::Type(
                    "command arguments must be JSON-compatible",
                ));
            }
            let object =
                v8::Local::<v8::Object>::try_from(current).map_err(|_| "expected a JSON object")?;
            if frames
                .iter()
                .any(|frame| frame.object().strict_equals(object.into()))
            {
                return Err(BoundaryError::Type(
                    "command arguments cannot contain cycles",
                ));
            }
            let array = v8::Local::<v8::Array>::try_from(current).ok();
            let prototype = object
                .get_prototype(scope)
                .ok_or("invalid JSON prototype")?;
            let expected = if array.is_some() {
                v8::Array::new(scope, 0).get_prototype(scope)
            } else {
                v8::Object::new(scope).get_prototype(scope)
            }
            .ok_or("invalid JSON prototype")?;
            if !prototype.is_null() && !prototype.strict_equals(expected) {
                return Err(BoundaryError::Type(
                    "command arguments require plain JSON objects",
                ));
            }
            let to_json = property(scope, object, "toJSON", "invalid JSON conversion")?;
            if to_json.is_function() {
                return Err(BoundaryError::Type("custom JSON conversion is unavailable"));
            }
            let all_keys = object
                .get_own_property_names(
                    scope,
                    v8::GetPropertyNamesArgs {
                        property_filter: v8::PropertyFilter::ALL_PROPERTIES,
                        ..Default::default()
                    },
                )
                .ok_or("invalid JSON keys")?;
            for index in 0..all_keys.length() {
                let key = all_keys.get_index(scope, index).ok_or("invalid JSON key")?;
                if key.is_symbol() {
                    return Err(BoundaryError::Type("JSON keys must be strings"));
                }
                if let Some(array) = array {
                    if key.is_number() {
                        if value_u64(scope, key, "JSON index")? >= array.length() as u64 {
                            return Err(BoundaryError::Type("invalid JSON array index"));
                        }
                    } else {
                        let key = required_string(scope, key, "JSON keys must be strings")?;
                        if key != "length" && !(key == "toJSON" && to_json.is_undefined()) {
                            return Err(BoundaryError::Type(
                                "JSON arrays must contain only indexed data",
                            ));
                        }
                    }
                }
            }
            if let Some(array) = array {
                let mut values = Vec::with_capacity(array.length() as usize);
                for index in 0..array.length() {
                    let key =
                        v8::String::new(scope, &index.to_string()).ok_or("invalid JSON index")?;
                    if object.has_own_property(scope, key.into()) != Some(true) {
                        return Err(BoundaryError::Type("command arrays must be dense"));
                    }
                    values.push(
                        array
                            .get_index(scope, index)
                            .ok_or("invalid JSON array item")?,
                    );
                }
                if values.is_empty() {
                    CommandArgumentValue::Array(Vec::new())
                } else {
                    current = values[0];
                    frames.push(JsonFrame::Array {
                        object,
                        result: Vec::with_capacity(values.len()),
                        values,
                        next: 0,
                    });
                    continue;
                }
            } else {
                let names = object
                    .get_own_property_names(
                        scope,
                        v8::GetPropertyNamesArgs {
                            key_conversion: v8::KeyConversionMode::ConvertToString,
                            ..Default::default()
                        },
                    )
                    .ok_or("invalid JSON keys")?;
                let mut keys = Vec::with_capacity(names.length() as usize);
                let mut values = Vec::with_capacity(names.length() as usize);
                for index in 0..names.length() {
                    let key = names.get_index(scope, index).ok_or("invalid JSON key")?;
                    keys.push(required_string(scope, key, "JSON keys must be strings")?);
                    values.push(object.get(scope, key).ok_or("invalid JSON value")?);
                }
                if values.is_empty() {
                    CommandArgumentValue::Object(Default::default())
                } else {
                    current = values[0];
                    frames.push(JsonFrame::Object {
                        object,
                        keys,
                        values,
                        next: 0,
                        result: Default::default(),
                    });
                    continue;
                }
            }
        };
        loop {
            let Some(frame) = frames.last_mut() else {
                return Ok(decoded);
            };
            let next_value = match frame {
                JsonFrame::Array {
                    result,
                    values,
                    next,
                    ..
                } => {
                    result.push(decoded);
                    *next += 1;
                    values.get(*next).copied()
                }
                JsonFrame::Object {
                    result,
                    keys,
                    values,
                    next,
                    ..
                } => {
                    result.insert(keys[*next].clone(), decoded);
                    *next += 1;
                    values.get(*next).copied()
                }
            };
            if let Some(value) = next_value {
                current = value;
                break;
            }
            decoded = match frames.pop().unwrap() {
                JsonFrame::Array { result, .. } => CommandArgumentValue::Array(result),
                JsonFrame::Object { result, .. } => CommandArgumentValue::Object(result),
            };
        }
    }
}

pub(super) fn command_argument_to_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: &CommandArgumentValue,
) -> Result<v8::Local<'s, v8::Value>, &'static str> {
    if !command_argument_is_finite(value) {
        return Err("UnsupportedOperation");
    }
    let json = serde_json::to_string(value).map_err(|_| "UnsupportedOperation")?;
    let json = v8::String::new(scope, &json).ok_or("UnsupportedOperation")?;
    v8::json::parse(scope, json).ok_or("UnsupportedOperation")
}

pub(super) fn command_argument_is_finite(value: &CommandArgumentValue) -> bool {
    match value {
        CommandArgumentValue::Number(value) => value.is_finite(),
        CommandArgumentValue::Array(values) => values.iter().all(command_argument_is_finite),
        CommandArgumentValue::Object(values) => values.values().all(command_argument_is_finite),
        CommandArgumentValue::Null
        | CommandArgumentValue::Boolean(_)
        | CommandArgumentValue::String(_) => true,
    }
}

pub(super) fn command_outcome_from_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> Result<CommandOutcome, RuntimeError> {
    let decoded = (|| -> Result<CommandOutcome, BoundaryError> {
        let object = v8::Local::<v8::Object>::try_from(value)
            .map_err(|_| "command outcome must be an object")?;
        let kind = string_property(scope, object, "kind")?;
        match kind.as_str() {
            "completed" => Ok(CommandOutcome::Completed),
            "unavailable" => Ok(CommandOutcome::Unavailable),
            "invalidTarget" => Ok(CommandOutcome::InvalidTarget),
            "cancelled" => Ok(CommandOutcome::Cancelled),
            "invalidArgument" => Ok(CommandOutcome::InvalidArgument {
                message: string_property(scope, object, "message")?,
            }),
            "handlerFailure" => Ok(CommandOutcome::HandlerFailure {
                message: string_property(scope, object, "message")?,
            }),
            _ => Err(BoundaryError::Type("invalid command outcome kind")),
        }
    })();
    decoded.map_err(|error| {
        RuntimeError::fatal(
            RuntimeErrorKind::Engine,
            format!("invalid command outcome from JavaScript: {error}"),
        )
    })
}

pub fn string_property<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
) -> Result<String, BoundaryError> {
    let value = property(scope, object, name, "invalid text property")?;
    required_string(scope, value, "property must be text")
}

pub(super) fn optional_text_property<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
) -> Result<Option<String>, BoundaryError> {
    let value = property(scope, object, name, "invalid optional text property")?;
    optional_string(scope, value, "property must be text or null")
}

fn optional_number_property<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
) -> Result<f64, BoundaryError> {
    let value = property(scope, object, name, "invalid number property")?;
    if value.is_null_or_undefined() {
        return Ok(0.0);
    }
    match value.number_value(scope) {
        Some(number) if value.is_number() => Ok(number),
        _ => Err(BoundaryError::Type("property must be a number")),
    }
}

pub(super) fn provider_items_from_v8<'s, T>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
    mut convert: impl FnMut(
        &mut v8::PinScope<'s, '_>,
        v8::Local<'s, v8::Value>,
    ) -> Result<T, BoundaryError>,
) -> Result<Vec<T>, String> {
    let object = v8::Local::<v8::Object>::try_from(value)
        .map_err(|_| "semantic provider result must be an object".to_owned())?;
    let error_key =
        v8::String::new(scope, "error").ok_or_else(|| "invalid provider result".to_owned())?;
    if object.has_own_property(scope, error_key.into()) == Some(true)
        && let Some(error) =
            optional_text_property(scope, object, "error").map_err(|error| error.to_string())?
    {
        return Err(error);
    }
    let values = property(scope, object, "items", "provider result is missing items")
        .map_err(|error| error.to_string())?;
    let values = v8::Local::<v8::Array>::try_from(values)
        .map_err(|_| "semantic provider items must be an array".to_owned())?;
    let mut items = Vec::with_capacity(values.length() as usize);
    for index in 0..values.length() {
        let value = values
            .get_index(scope, index)
            .ok_or_else(|| "invalid provider item".to_owned())?;
        items.push(convert(scope, value).map_err(|error| error.to_string())?);
    }
    Ok(items)
}

/// Property `name` as a list, each value converted; empty when it is absent.
fn list_property<'s, T>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
    mut convert: impl FnMut(
        &mut v8::PinScope<'s, '_>,
        v8::Local<'s, v8::Value>,
    ) -> Result<T, BoundaryError>,
) -> Result<Vec<T>, BoundaryError> {
    let value = property(scope, object, name, "invalid list property")?;
    if value.is_null_or_undefined() {
        return Ok(Vec::new());
    }
    let array = v8::Local::<v8::Array>::try_from(value)
        .map_err(|_| BoundaryError::Type("property must be an array"))?;
    let mut values = Vec::with_capacity(array.length() as usize);
    for index in 0..array.length() {
        let value = array.get_index(scope, index).ok_or("invalid list item")?;
        values.push(convert(scope, value)?);
    }
    Ok(values)
}

fn pill_from_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> Result<knot_protocol::PickerBadge, BoundaryError> {
    let pill = v8::Local::<v8::Object>::try_from(value)
        .map_err(|_| BoundaryError::Type("tree item pill must be an object"))?;
    Ok(knot_protocol::PickerBadge {
        text: string_property(scope, pill, "text")?,
        color: string_property(scope, pill, "color")?,
    })
}

fn graph_property<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
) -> Result<Option<knot_protocol::TreeGraph>, BoundaryError> {
    let value = property(scope, object, "graph", "invalid tree item graph")?;
    if value.is_null_or_undefined() {
        return Ok(None);
    }
    let graph = v8::Local::<v8::Object>::try_from(value)
        .map_err(|_| BoundaryError::Type("tree item graph must be an object"))?;
    let dot = property(scope, graph, "dot", "invalid tree graph dot")?;
    let dot = v8::Local::<v8::Object>::try_from(dot)
        .map_err(|_| BoundaryError::Type("tree graph dot must be an object"))?;
    Ok(Some(knot_protocol::TreeGraph {
        dot: knot_protocol::TreeGraphDot {
            lane: lane_property(scope, dot, "lane")?,
            color: string_property(scope, dot, "color")?,
        },
        above: list_property(scope, graph, "above", graph_line_from_v8)?,
        below: list_property(scope, graph, "below", graph_line_from_v8)?,
    }))
}

fn graph_line_from_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> Result<knot_protocol::TreeGraphLine, BoundaryError> {
    let line = v8::Local::<v8::Object>::try_from(value)
        .map_err(|_| BoundaryError::Type("tree graph line must be an object"))?;
    Ok(knot_protocol::TreeGraphLine {
        from: lane_property(scope, line, "from")?,
        to: lane_property(scope, line, "to")?,
        color: string_property(scope, line, "color")?,
    })
}

fn lane_property<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
) -> Result<u16, BoundaryError> {
    let value = property(scope, object, name, "invalid tree graph lane")?;
    value
        .number_value(scope)
        .filter(|lane| lane.fract() == 0. && (0. ..=f64::from(u16::MAX)).contains(lane))
        .map(|lane| lane as u16)
        .ok_or(BoundaryError::Type(
            "a tree graph lane must be an integer from 0 to 65535",
        ))
}

fn tree_resource_property<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
) -> Result<Option<knot_protocol::TreeResource>, BoundaryError> {
    let value = property(scope, object, "resource", "invalid tree item resource")?;
    if value.is_null_or_undefined() {
        return Ok(None);
    }
    let resource = v8::Local::<v8::Object>::try_from(value)
        .map_err(|_| BoundaryError::Type("tree item resource must be an object"))?;
    let kind = match string_property(scope, resource, "kind")?.as_str() {
        "file" => knot_protocol::TreeResourceKind::File,
        "folder" => knot_protocol::TreeResourceKind::Folder,
        _ => return Err(BoundaryError::Type("invalid tree item resource kind")),
    };
    Ok(Some(knot_protocol::TreeResource {
        uri: string_property(scope, resource, "uri")?,
        kind,
    }))
}

/// A row's decoration, whose form the bootstrap has checked.
fn tree_decoration_property<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
) -> Result<Option<knot_protocol::ResolvedDecoration>, BoundaryError> {
    let value = property(scope, object, "decoration", "invalid tree item decoration")?;
    if value.is_null_or_undefined() {
        return Ok(None);
    }
    let decoration = v8::Local::<v8::Object>::try_from(value)
        .map_err(|_| BoundaryError::Type("tree item decoration must be an object"))?;
    let badge = property(scope, decoration, "badge", "invalid decoration badge")?;
    let badge = if badge.is_null_or_undefined() {
        None
    } else {
        let badge = v8::Local::<v8::Object>::try_from(badge)
            .map_err(|_| BoundaryError::Type("decoration badge must be an object"))?;
        Some(match optional_text_property(scope, badge, "icon")? {
            Some(icon) => knot_protocol::Badge::Icon(icon),
            None => knot_protocol::Badge::Text(string_property(scope, badge, "text")?),
        })
    };
    Ok(Some(knot_protocol::ResolvedDecoration {
        color: optional_text_property(scope, decoration, "color")?,
        badge,
        tooltip: optional_text_property(scope, decoration, "tooltip")?,
    }))
}

pub(super) fn tree_item_from_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> Result<TreeItem, BoundaryError> {
    let object =
        v8::Local::<v8::Object>::try_from(value).map_err(|_| "tree item must be an object")?;
    let collapsible_state = match string_property(scope, object, "collapsibleState")?.as_str() {
        "none" => TreeCollapsibleState::None,
        "collapsed" => TreeCollapsibleState::Collapsed,
        "expanded" => TreeCollapsibleState::Expanded,
        _ => return Err(BoundaryError::Type("invalid tree collapsible state")),
    };
    let kind = match optional_text_property(scope, object, "kind")? {
        None => TreeItemKind::Item,
        Some(kind) => match kind.as_str() {
            "item" => TreeItemKind::Item,
            "group" => TreeItemKind::Group,
            _ => return Err(BoundaryError::Type("invalid tree item kind")),
        },
    };
    let group_style = match optional_text_property(scope, object, "groupStyle")? {
        None => TreeGroupStyle::Caps,
        Some(style) => match style.as_str() {
            "caps" => TreeGroupStyle::Caps,
            "bold" => TreeGroupStyle::Bold,
            _ => return Err(BoundaryError::Type("invalid tree item groupStyle")),
        },
    };
    let decoration_color = match optional_text_property(scope, object, "decorationColor")? {
        None => TreeDecorationColor::Label,
        Some(color) => match color.as_str() {
            "label" => TreeDecorationColor::Label,
            "badge" => TreeDecorationColor::Badge,
            _ => return Err(BoundaryError::Type("invalid tree item decorationColor")),
        },
    };
    let icon = icon_name_property(scope, object)?;
    let (label, label_styles) = styled_text(scope, object, "label")?;
    Ok(TreeItem {
        id: string_property(scope, object, "id")?,
        label,
        label_styles,
        description: optional_text_property(scope, object, "description")?,
        tooltip: optional_text_property(scope, object, "tooltip")?,
        detail: optional_text_property(scope, object, "detail")?,
        detail_max_lines: optional_detail_max_lines(scope, object)?,
        collapsible_state,
        icon,
        command: optional_text_property(scope, object, "command")?,
        arguments: optional_argument_property(scope, object, "arguments")?,
        kind,
        group_style,
        selectable: flag_property_or(scope, object, "selectable", true)?,
        header: optional_flag_property(scope, object, "header")?,
        muted: optional_flag_property(scope, object, "muted")?,
        bold: optional_flag_property(scope, object, "bold")?,
        loading: optional_flag_property(scope, object, "loading")?,
        status_text: optional_text_property(scope, object, "statusText")?,
        keys: optional_text_property(scope, object, "keys")?,
        icon_color: optional_text_property(scope, object, "iconColor")?,
        badge: optional_text_property(scope, object, "badge")?,
        pills: list_property(scope, object, "pills", pill_from_v8)?,
        graph: graph_property(scope, object)?,
        cells: list_property(scope, object, "cells", |scope, cell| {
            required_string(scope, cell, "tree item cell must be text")
        })?,
        actions: tree_actions_from_v8(scope, object, "actions")?,
        draggable: optional_flag_property(scope, object, "draggable")?,
        drop_target: optional_flag_property(scope, object, "dropTarget")?,
        resource: tree_resource_property(scope, object)?,
        decoration: tree_decoration_property(scope, object)?,
        decoration_color,
    })
}

/// The weight and slant an object's `fontWeight` and `fontStyle` ask for.
pub(super) fn font_face<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
) -> Result<FontFace, BoundaryError> {
    let weight = property(scope, object, "fontWeight", "invalid fontWeight")?;
    let weight = if weight.is_null_or_undefined() {
        None
    } else {
        let invalid = BoundaryError::Type("fontWeight must be an integer from 100 to 900");
        let weight = weight
            .number_value(scope)
            .filter(|weight| weight.fract() == 0. && (100. ..=900.).contains(weight))
            .ok_or(invalid)?;
        Some(weight as u16)
    };
    let italic = match optional_text_property(scope, object, "fontStyle")?.as_deref() {
        None | Some("normal") => false,
        Some("italic") => true,
        Some(_) => return Err(BoundaryError::Type("fontStyle is \"normal\" or \"italic\"")),
    };
    Ok(FontFace { weight, italic })
}

/// A piece of text's style: its `color` key, font, `underline`, and
/// `strikethrough`.
fn text_style<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
) -> Result<TextStyle, BoundaryError> {
    Ok(TextStyle {
        color: optional_text_property(scope, object, "color")?,
        font: font_face(scope, object)?,
        underline: optional_flag_property(scope, object, "underline")?,
        strikethrough: optional_flag_property(scope, object, "strikethrough")?,
    })
}

/// Property `name` as text: a string, or styled pieces that join into the
/// text, with the byte range and style of each piece that has one.
fn styled_text<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
) -> Result<(String, Vec<StyledRange>), BoundaryError> {
    let value = property(scope, object, name, "invalid text")?;
    if value.is_string() {
        return Ok((value.to_rust_string_lossy(scope), Vec::new()));
    }
    let invalid = "text must be a string or an array of { text } pieces";
    let pieces = v8::Local::<v8::Array>::try_from(value).map_err(|_| invalid)?;
    let (mut text, mut styles) = (String::new(), Vec::new());
    for index in 0..pieces.length() {
        let piece = pieces.get_index(scope, index).ok_or(invalid)?;
        let piece = v8::Local::<v8::Object>::try_from(piece).map_err(|_| invalid)?;
        let start = text.len();
        text.push_str(&string_property(scope, piece, "text")?);
        let style = text_style(scope, piece)?;
        if start < text.len() && style != TextStyle::default() {
            styles.push(StyledRange {
                range: start..text.len(),
                style,
            });
        }
    }
    Ok((text, styles))
}

/// An icon reference: an icon name, or an object with a `file` or `folder`
/// name.
fn icon_name_property<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
) -> Result<Option<knot_protocol::IconRef>, BoundaryError> {
    let value = property(scope, object, "icon", "invalid icon")?;
    if value.is_null_or_undefined() {
        return Ok(None);
    }
    let valid = |name: &str| {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    };
    let invalid = BoundaryError::Type("invalid icon name");
    if let Ok(name) = v8::Local::<v8::String>::try_from(value) {
        let name = name.to_rust_string_lossy(scope);
        return if valid(&name) {
            Ok(Some(knot_protocol::IconRef::Name(name)))
        } else {
            Err(invalid)
        };
    }
    let reference = v8::Local::<v8::Object>::try_from(value)
        .map_err(|_| BoundaryError::Type("invalid icon"))?;
    if let Some(file) = optional_text_property(scope, reference, "file")? {
        return Ok(Some(knot_protocol::IconRef::File { file }));
    }
    match optional_text_property(scope, reference, "folder")? {
        Some(folder) => Ok(Some(knot_protocol::IconRef::Folder { folder })),
        None => Err(BoundaryError::Type("an icon needs a name, file, or folder")),
    }
}

fn optional_detail_max_lines<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
) -> Result<Option<u8>, BoundaryError> {
    let value = property(scope, object, "detailMaxLines", "invalid detail line cap")?;
    if value.is_null_or_undefined() {
        return Ok(None);
    }
    let lines = value
        .number_value(scope)
        .filter(|lines| lines.fract() == 0. && (1. ..=255.).contains(lines))
        .ok_or(BoundaryError::Type(
            "detailMaxLines must be an integer from 1 to 255",
        ))?;
    Ok(Some(lines as u8))
}

fn optional_flag_property<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
) -> Result<bool, BoundaryError> {
    flag_property_or(scope, object, name, false)
}

/// A tree item flag, `default` when absent.
fn flag_property_or<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
    default: bool,
) -> Result<bool, BoundaryError> {
    let value = property(scope, object, name, "invalid tree item flag")?;
    if value.is_null_or_undefined() {
        Ok(default)
    } else if value.is_boolean() {
        Ok(value.is_true())
    } else {
        Err(BoundaryError::Type("tree item flag must be a boolean"))
    }
}

fn optional_argument_property<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
) -> Result<CommandArgumentValue, BoundaryError> {
    let value = property(scope, object, name, "invalid tree item arguments")?;
    if value.is_null_or_undefined() {
        Ok(CommandArgumentValue::Null)
    } else {
        command_argument_from_v8(scope, value)
    }
}

pub(super) fn tree_actions_from_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
) -> Result<Vec<TreeAction>, BoundaryError> {
    let value = property(scope, object, name, "invalid tree actions")?;
    if value.is_null_or_undefined() {
        return Ok(Vec::new());
    }
    let array = v8::Local::<v8::Array>::try_from(value)
        .map_err(|_| BoundaryError::Type("tree actions must be an array"))?;
    let mut actions = Vec::with_capacity(array.length() as usize);
    for index in 0..array.length() {
        let value = array.get_index(scope, index).ok_or("invalid tree action")?;
        actions.push(tree_action_from_v8(scope, value)?);
    }
    Ok(actions)
}

pub(super) fn tree_action_from_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> Result<TreeAction, BoundaryError> {
    let object =
        v8::Local::<v8::Object>::try_from(value).map_err(|_| "tree action must be an object")?;
    let arguments = property(scope, object, "arguments", "invalid tree action arguments")?;
    let arguments = if arguments.is_null_or_undefined() {
        CommandArgumentValue::Null
    } else {
        command_argument_from_v8(scope, arguments)?
    };
    Ok(TreeAction {
        label: string_property(scope, object, "label")?,
        command: string_property(scope, object, "command")?,
        arguments,
        icon: icon_name_property(scope, object)?,
        menu_only: optional_flag_property(scope, object, "menuOnly")?,
        group: optional_text_property(scope, object, "group")?,
        order: optional_number_property(scope, object, "order")?,
        show_on_hover: optional_flag_property(scope, object, "showOnHover")?,
        toggled: optional_flag_property(scope, object, "toggled")?,
    })
}

pub(super) fn tree_response_from_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    request: TreeChildrenRequest,
    value: v8::Local<'s, v8::Value>,
) -> TreeChildrenResponse {
    let result = provider_items_from_v8(scope, value, tree_item_from_v8).and_then(|items| {
        let more = v8::Local::<v8::Object>::try_from(value)
            .map_err(|_| BoundaryError::Type("tree provider result must be an object"))
            .and_then(|page| optional_flag_property(scope, page, "more"))
            .map_err(|error| error.to_string())?;
        Ok(TreeChildrenPage { items, more })
    });
    TreeChildrenResponse {
        registration: request.registration,
        window: request.window,
        view: request.view,
        parent_id: request.parent_id,
        generation: request.generation,
        result: result.map_err(|message| TreeProviderError { message }),
    }
}

/// Reads `{ result: text }` or `{ error: text }`, the provider-call callback's
/// answer.
pub(super) fn provider_call_response_from_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> ProviderCallResponse {
    let object = v8::Local::<v8::Object>::try_from(value)
        .map_err(|_| "provider call result must be an object".to_owned())?;
    if let Some(error) =
        optional_text_property(scope, object, "error").map_err(|error| error.to_string())?
    {
        return Err(error);
    }
    string_property(scope, object, "result").map_err(|error| error.to_string())
}

/// The stack of a failed provider call, when its callback threw.
pub(super) fn provider_call_stack<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: v8::Local<'s, v8::Value>,
) -> Option<String> {
    let object = v8::Local::<v8::Object>::try_from(value).ok()?;
    optional_text_property(scope, object, "stack").ok()?
}

pub const MAX_JS_INTEGER: u64 = 9_007_199_254_740_991;

pub(super) fn exact_number<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    value: u64,
) -> Result<v8::Local<'s, v8::Value>, &'static str> {
    if value > MAX_JS_INTEGER {
        return Err("native integer cannot be represented exactly");
    }
    Ok(v8::Number::new(scope, value as f64).into())
}

pub(super) fn application_document_is_exact(info: &knot_protocol::DocumentInfo) -> bool {
    info.revision <= MAX_JS_INTEGER && info.buffer.value() <= MAX_JS_INTEGER
}
pub(super) fn application_window_is_exact(info: &knot_protocol::WindowInfo) -> bool {
    info.workspace.generation <= MAX_JS_INTEGER
        && info.panes.iter().flat_map(|pane| &pane.tabs).all(|tab| {
            fn exact(node: &knot_protocol::ViewNodeInfo) -> bool {
                node.buffer
                    .is_none_or(|buffer| buffer.value() <= MAX_JS_INTEGER)
                    && node.children.iter().all(exact)
            }
            tab.buffer
                .is_none_or(|buffer| buffer.value() <= MAX_JS_INTEGER)
                && exact(&tab.root)
        })
}
pub(super) fn application_event_to_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    event: &ApplicationEvent,
) -> Result<v8::Local<'s, v8::Value>, &'static str> {
    let exact = event.sequence <= MAX_JS_INTEGER
        && match &event.change {
            ApplicationChange::DocumentOpened { document }
            | ApplicationChange::DocumentChanged { document }
            | ApplicationChange::DocumentMoved { document, .. } => {
                application_document_is_exact(document)
            }
            ApplicationChange::WindowOpened { window }
            | ApplicationChange::PresentationsChanged { window } => {
                application_window_is_exact(window)
            }
            ApplicationChange::WorkspaceChanged { workspace } => {
                workspace.generation <= MAX_JS_INTEGER
            }
            _ => true,
        };
    if !exact {
        return Err("native application integer cannot be represented exactly");
    }
    let json = serde_json::to_string(event).map_err(|_| "UnsupportedOperation")?;
    let json = v8::String::new(scope, &json).ok_or("UnsupportedOperation")?;
    v8::json::parse(scope, json).ok_or("UnsupportedOperation")
}

pub(super) fn host_failure_exception<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    error: &HostFailure,
) -> v8::Local<'s, v8::Value> {
    if let Err(error) = knot_protocol::declarations::encode_json(&error.details) {
        return decode_exception(scope, &error);
    }

    let message = dynamic_v8_string(scope, &error.message)
        .or_else(|| v8::String::new(scope, error.code))
        .unwrap_or_else(|| v8::String::empty(scope));
    let exception = v8::Exception::error(scope, message);
    if let Ok(object) = v8::Local::<v8::Object>::try_from(exception) {
        for (key, value) in [("name", "KnotHostError"), ("code", error.code)] {
            if let (Some(key), Some(value)) =
                (v8::String::new(scope, key), v8::String::new(scope, value))
            {
                let _ = object.set(scope, key.into(), value.into());
            }
        }
        if let Ok(json) = serde_json::to_string(&error.details)
            && let Some(details) = parse_v8_json(scope, &json)
            && let Some(key) = v8::String::new(scope, "details")
        {
            let _ = object.set(scope, key.into(), details);
        }
    }
    exception
}

pub(super) fn declared_response_to_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    response: &knot_protocol::declarations::DeclaredResponse,
) -> Result<v8::Local<'s, v8::Value>, v8::Local<'s, v8::Value>> {
    use knot_protocol::declarations::{EncodedValue, encode_json};
    let json_value = |scope: &mut v8::PinScope<'s, '_>, value: &serde_json::Value| {
        encode_json(value).map_err(|error| decode_exception(scope, &error))?;
        let json = serde_json::to_string(value).map_err(|_| {
            boundary_exception(
                scope,
                BoundaryError::Host(TransportError::UnsupportedOperation),
            )
        })?;
        let json = dynamic_v8_string(scope, &json).ok_or_else(|| {
            boundary_exception(
                scope,
                BoundaryError::Range("host response exceeds JavaScript string limit"),
            )
        })?;
        parse_v8_json_string(scope, json).ok_or_else(|| {
            boundary_exception(
                scope,
                BoundaryError::Host(TransportError::UnsupportedOperation),
            )
        })
    };
    match &response.result {
        Ok(Ok(EncodedValue::Undefined)) => Ok(v8::undefined(scope).into()),
        Ok(Ok(EncodedValue::Snapshot(snapshot))) => snapshot_to_v8(scope, snapshot.clone())
            .map_err(|_| {
                boundary_exception(
                    scope,
                    BoundaryError::Host(TransportError::UnsupportedOperation),
                )
            }),
        Ok(Ok(EncodedValue::Json(value))) => json_value(scope, value),
        Ok(Err(error)) => Err(decode_exception(scope, error)),
        Err(error) => Err(host_failure_exception(scope, error)),
    }
}

pub(super) fn set_number_property<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
    number: u64,
) -> Result<(), &'static str> {
    let number = exact_number(scope, number)?;
    set_property(scope, object, name, number)
}

pub(super) fn snapshot_to_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    snapshot: TextSnapshot,
) -> Result<v8::Local<'s, v8::Value>, &'static str> {
    let value = v8::Object::new(scope);
    let text = snapshot_text_to_v8(scope, snapshot.text)?;
    set_property(scope, value, "text", text.into())?;

    let range = v8::Object::new(scope);
    set_number_property(
        scope,
        range,
        "startByteOffset",
        snapshot.range.start_byte_offset as u64,
    )?;
    set_number_property(
        scope,
        range,
        "endByteOffset",
        snapshot.range.end_byte_offset as u64,
    )?;
    set_property(scope, value, "range", range.into())?;
    set_number_property(scope, value, "revision", snapshot.revision)?;
    Ok(value.into())
}

pub(super) fn buffer_change_to_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    change: BufferChange,
) -> Result<v8::Local<'s, v8::Value>, &'static str> {
    let value = v8::Object::new(scope);
    set_number_property(scope, value, "beforeRevision", change.before_revision)?;
    set_number_property(scope, value, "revision", change.revision)?;
    let edits = v8::Array::new(
        scope,
        i32::try_from(change.edits.len()).map_err(|_| "InvalidEditBatch")?,
    );
    for (index, edit) in change.edits.into_iter().enumerate() {
        let item = v8::Object::new(scope);
        let range = v8::Object::new(scope);
        set_number_property(
            scope,
            range,
            "startByteOffset",
            edit.range.start_byte_offset as u64,
        )?;
        set_number_property(
            scope,
            range,
            "endByteOffset",
            edit.range.end_byte_offset as u64,
        )?;
        set_property(scope, item, "range", range.into())?;
        let text = v8::String::new(scope, &edit.text).ok_or("InvalidEditBatch")?;
        set_property(scope, item, "text", text.into())?;
        if edits.set_index(
            scope,
            u32::try_from(index).map_err(|_| "InvalidEditBatch")?,
            item.into(),
        ) != Some(true)
        {
            return Err("InvalidEditBatch");
        }
    }
    set_property(scope, value, "edits", edits.into())?;
    Ok(value.into())
}

pub(super) fn snapshot_text_to_v8<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    text: SnapshotText,
) -> Result<v8::Local<'s, v8::String>, &'static str> {
    match text.0 {
        text if text.is_empty() => Ok(v8::String::empty(scope)),
        text => {
            let length = text.len();
            let raw = Arc::into_raw(text);
            let buffer = raw.cast::<u16>() as *mut u16;
            let external = {
                v8::tc_scope!(let try_catch, scope);
                // SAFETY: `raw` transfers one Arc strong reference to V8. The
                // callback reconstructs that exact slice using V8's retained
                // length. If V8 rejects externalization, we reclaim it below.
                let value = unsafe {
                    v8::String::new_external_twobyte_raw(
                        try_catch,
                        buffer,
                        length,
                        drop_external_utf16,
                    )
                };
                if value.is_none() && !try_catch.has_terminated() {
                    try_catch.reset();
                }
                value
            };
            match external {
                Some(value) => Ok(value),
                None => {
                    // SAFETY: V8 did not accept ownership, so `raw` is still
                    // the unique transferred Arc reference.
                    drop(unsafe { Arc::<[u16]>::from_raw(raw) });
                    Err("UnsupportedOperation")
                }
            }
        }
    }
}

pub(super) fn set_property<'s>(
    scope: &mut v8::PinScope<'s, '_>,
    object: v8::Local<'s, v8::Object>,
    name: &str,
    value: v8::Local<'s, v8::Value>,
) -> Result<(), &'static str> {
    let key = v8::String::new(scope, name).ok_or("UnsupportedOperation")?;
    match object.set(scope, key.into(), value) {
        Some(true) => Ok(()),
        _ => Err("UnsupportedOperation"),
    }
}
