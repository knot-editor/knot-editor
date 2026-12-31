use super::*;

#[test]
fn native_numeric_decoder_rejects_coercion_and_precision_loss() {
    let capsule = RuntimeCapsule::new(key(200), IsolateConfig::default()).unwrap();
    let data = capsule.data.lock();
    let data = data.as_ref().unwrap();
    let mut locker = data.isolate.lock();
    let scope = pin!(v8::HandleScope::new(&mut *locker));
    let mut scope = scope.init();
    let context = v8::Local::new(&scope, &data.context);
    let scope = &mut v8::ContextScope::new(&mut scope, context);
    let values = [
        v8::String::new(scope, "1").unwrap().into(),
        v8::Boolean::new(scope, true).into(),
        v8::null(scope).into(),
        v8::undefined(scope).into(),
    ];
    for value in values {
        assert!(matches!(
            value_u64(scope, value, "coordinate"),
            Err(BoundaryError::Type(_))
        ));
    }
    for number in [
        -1.0,
        0.5,
        f64::NAN,
        f64::INFINITY,
        MAX_JS_INTEGER as f64 + 1.0,
    ] {
        let value = v8::Number::new(scope, number);
        assert!(matches!(
            value_u64(scope, value.into(), "coordinate"),
            Err(BoundaryError::Range(_))
        ));
    }
    let maximum = v8::Number::new(scope, MAX_JS_INTEGER as f64);
    assert_eq!(
        value_u64(scope, maximum.into(), "coordinate").unwrap(),
        MAX_JS_INTEGER
    );
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
struct ProbeRow {
    label: String,
    column: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, HostArguments)]
struct ProbeArguments {
    title: String,
    #[argument(default)]
    rows: Vec<ProbeRow>,
    #[argument(default)]
    env: std::collections::BTreeMap<String, Option<String>>,
    #[argument(default)]
    wrap_lines: bool,
}

#[knot_protocol::declarations::host_operation("probeArguments")]
async fn probe_arguments(_: (), _: ProbeArguments) -> Result<(), TransportError> {
    Ok(())
}

/// Runs `script` where `request` is the native request function, and returns
/// the text it leaves in `globalThis.result` once its promises have settled.
/// `decoded` takes the same arguments and returns the decoded ones as text.
fn probe(script: &str) -> String {
    fn decoded<'s, 'i>(
        scope: &mut v8::PinnedRef<'s, v8::HandleScope<'i>>,
        arguments: v8::FunctionCallbackArguments<'s>,
        mut result: v8::ReturnValue,
    ) {
        let (request, _) = parse_host_operation(scope, &arguments).unwrap();
        let text = format!("{:?}", request.arguments::<probe_arguments>().unwrap());
        result.set(v8::String::new(scope, &text).unwrap().into());
    }

    let capsule = RuntimeCapsule::new(key(201), IsolateConfig::default()).unwrap();
    let data = capsule.data.lock();
    let data = data.as_ref().unwrap();
    let mut locker = data.isolate.lock();
    let scope = pin!(v8::HandleScope::new(&mut *locker));
    let mut scope = scope.init();
    let context = v8::Local::new(&scope, &data.context);
    let scope = &mut v8::ContextScope::new(&mut scope, context);
    let global = context.global(scope);
    let request = v8::Function::new(scope, host_request_callback).unwrap();
    let decoded = v8::Function::new(scope, decoded).unwrap();
    let encode_answer = v8::Function::new(scope, encode_answer_callback).unwrap();
    for (name, function) in [
        ("request", request),
        ("decoded", decoded),
        ("encodeAnswer", encode_answer),
    ] {
        let name = v8::String::new(scope, name).unwrap();
        global.set(scope, name.into(), function.into()).unwrap();
    }
    let source = v8::String::new(scope, script).unwrap();
    let script = v8::Script::compile(scope, source, None).unwrap();
    script.run(scope).expect("the probe script runs");
    scope.perform_microtask_checkpoint();
    let name = v8::String::new(scope, "result").unwrap();
    let result = global.get(scope, name.into()).unwrap();
    result.to_rust_string_lossy(scope)
}

/// The error a probe request with these arguments rejects with.
fn probe_error(arguments: &str) -> String {
    probe(&format!(
        "(async () => request(null, 'probeArguments', {arguments}))()
           .catch(error => {{ globalThis.result = `${{error.name}}: ${{error.message}}`; }});"
    ))
}

#[test]
fn named_arguments_decode_into_their_struct() {
    assert_eq!(
        probe(
            "globalThis.result = decoded(null, 'probeArguments', {
               title: 'T', rows: [{ label: 'a', column: 3 }, { label: 'b', column: null }],
               env: { SET: 'x', UNSET: null }, wrapLines: true });"
        ),
        format!(
            "{:?}",
            ProbeArguments {
                title: "T".into(),
                rows: vec![
                    ProbeRow {
                        label: "a".into(),
                        column: Some(3),
                    },
                    ProbeRow {
                        label: "b".into(),
                        column: None,
                    },
                ],
                env: [
                    ("SET".to_owned(), Some("x".to_owned())),
                    ("UNSET".to_owned(), None),
                ]
                .into(),
                wrap_lines: true,
            }
        )
    );
}

#[test]
fn a_field_left_out_or_null_has_its_default() {
    let expected = format!(
        "{:?}",
        ProbeArguments {
            title: "T".into(),
            rows: Vec::new(),
            env: Default::default(),
            wrap_lines: false,
        }
    );
    for fields in [
        "title: 'T'",
        "title: 'T', rows: undefined, env: null, wrapLines: undefined",
    ] {
        assert_eq!(
            probe(&format!(
                "globalThis.result = decoded(null, 'probeArguments', {{ {fields} }});"
            )),
            expected
        );
    }
}

#[test]
fn a_bad_named_argument_rejects_with_its_path() {
    for (arguments, expected) in [
        ("undefined", "TypeError: arguments must be an object"),
        ("[]", "TypeError: arguments must be an object"),
        ("{}", "TypeError: title is required"),
        ("{ title: 1 }", "TypeError: title must be text"),
        ("{ title: null }", "TypeError: title must be text"),
        (
            "{ title: 'T', titel: 'T' }",
            "TypeError: titel is not a known field",
        ),
        (
            "{ title: 'T', rows: {} }",
            "TypeError: rows must be an array",
        ),
        (
            "{ title: 'T', rows: [{ label: 'a' }, 7] }",
            "TypeError: rows[1] must be an object",
        ),
        (
            "{ title: 'T', rows: [{ label: 'a' }, { label: 7 }] }",
            "TypeError: rows[1].label must be text",
        ),
        (
            "{ title: 'T', rows: [{ label: 'a', column: '1' }] }",
            "TypeError: rows[0].column must be a number",
        ),
        (
            "{ title: 'T', rows: [{ label: 'a', column: -1 }] }",
            "RangeError: rows[0].column must be a nonnegative safe integer",
        ),
        (
            "{ title: 'T', rows: [{ label: 'a', column: 2 ** 53 }] }",
            "RangeError: rows[0].column must be a nonnegative safe integer",
        ),
        (
            "{ title: 'T', env: { PATH: undefined } }",
            "TypeError: env.PATH must be text",
        ),
    ] {
        assert_eq!(probe_error(arguments), expected, "{arguments}");
    }
}

#[test]
fn nested_values_ignore_unknown_fields_and_never_convert() {
    assert_eq!(
        probe(
            "let calls = 0;
             const hook = () => { calls++; return 'hooked'; };
             const hooks = { toJSON: hook, toString: hook, valueOf: hook };
             const text = decoded(null, 'probeArguments',
               { title: 'T', rows: [{ label: 'a', extra: 1, ...hooks }] });
             globalThis.result = `${text.includes('\"a\"')} ${calls}`;"
        ),
        "true 0"
    );
    assert_eq!(
        probe_error("{ title: { toString: () => 'T' } }"),
        "TypeError: title must be text"
    );
}

/// What `encodeAnswer` returns for a callback's `value`, or the error it throws.
fn probe_answer(kind: &str, value: &str) -> String {
    probe(&format!(
        "try {{ globalThis.result = encodeAnswer('{kind}', {value}); }}
         catch (error) {{ globalThis.result = `${{error.name}}: ${{error.message}}`; }}"
    ))
}

#[test]
fn an_answer_is_checked_and_returned_as_json_text() {
    let text = probe_answer(
        "pickerAnswer",
        "{ rows: [{ id: 'a', label: 'A', icon: { file: 'a.rs' }, command: 'demo.run',
             labelMatches: [[0, 1]] }], sections: null, footer: 'F', tab: 't', more: true }",
    );
    let answer: knot_protocol::PickerAnswer = serde_json::from_str(&text).unwrap();
    assert_eq!(answer.rows[0].label_matches, Some(vec![[0, 1]]));
    let item = &answer.rows[0].item;
    assert_eq!(
        item.icon,
        Some(knot_protocol::IconRef::File {
            file: "a.rs".into()
        })
    );
    assert_eq!(item.command.as_deref(), Some("demo.run"));
    assert_eq!(
        (answer.footer.as_deref(), answer.tab.as_deref(), answer.more),
        (Some("F"), Some("t"), true)
    );
}

#[test]
fn a_bad_answer_throws_with_its_path() {
    for (kind, value, expected) in [
        ("pickerAnswer", "{}", "TypeError: rows is required"),
        (
            "pickerAnswer",
            "{ rows: [{ id: 'a', label: 'A' }, { id: 'b', label: 7 }] }",
            "TypeError: rows[1].label must be text",
        ),
        (
            "pickerAnswer",
            "{ rows: [{ id: 'a', label: 'A', selected: 1 }] }",
            "TypeError: rows[0].selected must be a boolean",
        ),
        (
            "pickerAnswer",
            "{ rows: [{ id: 'a', label: 'A', icon: {} }] }",
            "TypeError: rows[0].icon must be a name, { file } or { folder }",
        ),
        (
            "pickerAnswer",
            "{ rows: [{ id: 'a', label: 'A', labelMatches: [[0, 1], [2]] }] }",
            "TypeError: rows[0].labelMatches[1] must be a pair",
        ),
        (
            "pickerAnswer",
            "{ rows: [{ id: 'a', label: 'A', opens: true }] }",
            "TypeError: rows[0].opens requires the picker's onOpen",
        ),
        (
            "pickerLevel",
            "{ title: 'T', tabs: [{ id: 'a', label: 'A' }, { id: 'a', label: 'B' }] }",
            "TypeError: tabs[1].id must be unique",
        ),
        (
            "fieldFeedback",
            "{ items: [{ label: 'a', get value() { throw new SyntaxError('mine'); } }] }",
            "SyntaxError: mine",
        ),
    ] {
        assert_eq!(probe_answer(kind, value), expected, "{value}");
    }
}

#[test]
fn a_getter_is_read_once_and_what_it_throws_reaches_the_caller() {
    assert_eq!(
        probe(
            "let reads = 0;
             const row = { get label() { reads++; return 'a'; } };
             decoded(null, 'probeArguments', { title: 'T', rows: [row] });
             globalThis.result = reads;"
        ),
        "1"
    );
    assert_eq!(
        probe_error("{ title: 'T', rows: [{ get label() { throw new SyntaxError('mine'); } }] }"),
        "SyntaxError: mine"
    );
}
