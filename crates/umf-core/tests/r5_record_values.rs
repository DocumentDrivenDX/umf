use umf_core::{
    context::Context,
    engine::{Engine, ResourceSet},
    serialization::{read_json_value, Format},
    value::{Utf16, Value},
    EngineError, PreparedCoreRecordValues,
};
fn parse(s: &str) -> Value {
    read_json_value(
        &s.encode_utf16().collect::<Vec<_>>(),
        Format::Json,
        &mut Context::ordinary(),
    )
    .unwrap()
}
fn get<'a>(v: &'a Value, n: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.iter().find(|(k, _)| k == &Utf16::from(n)).map(|(_, v)| v),
        _ => None,
    }
}
fn string(v: Option<&Value>) -> Option<&Utf16> {
    match v {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}
fn engine() -> Engine {
    Engine::new(
        ResourceSet::new(
            parse(include_str!("../../../spec/core/schema.json")),
            parse(include_str!(
                "../../../spec/core/semantic-type-reference.schema.json"
            )),
            parse(include_str!(
                "../../../spec/core/extension-package.schema.json"
            )),
            parse(include_str!(
                "../../../spec/metamodel/generated/core-constraints.json"
            )),
            parse(include_str!(
                "../../../spec/metamodel/generated/domain-policy.json"
            )),
        ),
        &mut Context::ordinary(),
    )
    .unwrap()
}
#[test]
fn frozen_typescript_vectors_match_rust_operation_and_error_order() {
    let packet=parse(include_str!("../../../tests/rust-core/fixtures/r5-record-values/frozen-typescript.json"));
    let Value::Array(cases) = get(&packet, "cases").unwrap() else {
        panic!("cases")
    };
    let engine = engine();
    for case in cases {
        let id = string(get(case, "id")).unwrap().to_utf8().unwrap();
        let actual = umf_core::record_values::validate_core_record_values(
            &engine,
            get(case, "source").unwrap(),
            get(case, "identity").unwrap(),
            get(case, "values").unwrap(),
            &mut Context::ordinary(),
        );
        if let Some(expected) = get(case, "thrown") {
            let error = actual.unwrap_err();
            assert_eq!(error.path, *string(get(expected, "path")).unwrap(), "{id}");
            assert_eq!(
                error.code,
                string(get(expected, "code")).unwrap().to_utf8().unwrap(),
                "{id}"
            );
            assert_eq!(
                error.message.to_utf8().unwrap(),
                string(get(expected, "message")).unwrap().to_utf8().unwrap(),
                "{id}"
            );
        } else {
            assert_eq!(actual.unwrap(), *get(case, "result").unwrap(), "{id}");
        }
    }
    let large = get(&packet, "largeCase").unwrap();
    let count = match get(large, "count").unwrap() {
        Value::Number(n) => *n as usize,
        _ => panic!("count"),
    };
    let source = parse(include_str!(
        "../../../fixtures/core/record-values-current.umf.json"
    ));
    let identity = parse(r#"{"module":"fixture","element":"item"}"#);
    let absent = parse(r#"{"field":{"module":"fixture","element":"label"},"state":"absent"}"#);
    let values = Value::Array(vec![absent; count]);
    let error = umf_core::record_values::validate_core_record_values(
        &engine,
        &source,
        &identity,
        &values,
        &mut Context::ordinary(),
    )
    .unwrap_err();
    let expected = get(large, "expectedError").unwrap();
    assert_eq!(
        error.code,
        string(get(expected, "code")).unwrap().to_utf8().unwrap()
    );
    assert_eq!(error.path, string(get(expected, "path")).unwrap().clone());
    assert_eq!(
        error.message,
        string(get(expected, "message")).unwrap().clone()
    );

    let deep = get(&packet, "depthCase").unwrap();
    let depth = match get(deep, "depth").unwrap() {
        Value::Number(n) => *n as usize,
        _ => panic!("depth"),
    };
    let mut nested = Value::Null;
    for _ in 0..depth {
        nested = Value::Object(vec![(Utf16::from("x"), nested)]);
    }
    let mut deep_source = source.clone();
    let Value::Object(ref mut fields) = deep_source else {
        panic!("source object")
    };
    fields.push((Utf16::from("x-deep"), nested));
    let good_values = parse(
        r#"[{"field":{"module":"fixture","element":"label"},"state":"present","value":{"string":"x"}}]"#,
    );
    let error = umf_core::record_values::validate_core_record_values(
        &engine,
        &deep_source,
        &identity,
        &good_values,
        &mut Context::ordinary(),
    )
    .unwrap_err();
    let expected = get(deep, "expectedError").unwrap();
    assert_eq!(
        error.code,
        string(get(expected, "code")).unwrap().to_utf8().unwrap()
    );
    assert_eq!(error.path, string(get(expected, "path")).unwrap().clone());
    assert_eq!(
        error.message,
        string(get(expected, "message")).unwrap().clone()
    );
}

#[test]
fn admitted_snapshot_path_uses_same_semantics_without_recopying_host_values() {
    let engine = engine();
    let source = parse(include_str!(
        "../../../fixtures/core/record-values-current.umf.json"
    ));
    let identity = parse(r#"{"module":"fixture","element":"item"}"#);
    let values = parse(
        r#"[{"field":{"module":"fixture","element":"label"},"state":"present","value":{"string":"x"}}]"#,
    );
    let expected = umf_core::record_values::validate_core_record_values(
        &engine,
        &source,
        &identity,
        &values,
        &mut Context::ordinary(),
    )
    .unwrap();
    let actual = umf_core::record_values::validate_core_record_values_admitted(
        &engine,
        source,
        identity,
        values,
        &mut Context::ordinary(),
    )
    .unwrap();
    assert_eq!(actual, expected);
}

// --- Prepared evaluator (for bulk loaders) --------------------------------

/// The prepared type holds owned `Value`/`Validation` data only; pin its
/// thread-safety at compile time, because bulk loaders share it across threads.
fn assert_send_sync<T: Send + Sync>() {}

fn serialized(value: &Value) -> String {
    umf_core::serialization::stringify_compact(value)
        .unwrap()
        .to_utf8()
        .unwrap()
}

fn without_source(result: &Value) -> Value {
    let Value::Object(fields) = result else {
        panic!("object result")
    };
    Value::Object(
        fields
            .iter()
            .filter(|(name, _)| name != &Utf16::from("source"))
            .cloned()
            .collect(),
    )
}

fn values_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => left.to_bits() == right.to_bits(),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left.iter().zip(right).all(|(left, right)| values_equal(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().zip(right).all(|((key, value), (other_key, other_value))| {
                    key == other_key && values_equal(value, other_value)
                })
        }
        _ => left == right,
    }
}

/// The prepared evaluator must agree with the public API outcome-for-outcome:
/// successes compare key-for-key minus the embedded `source`, refusals compare
/// `code`, `path` and `message` exactly.
fn compare_outcomes(id: &str, public: Result<Value, EngineError>, evaluated: Result<Value, EngineError>) {
    match (public, evaluated) {
        (Ok(public), Ok(evaluated)) => {
            assert!(
                values_equal(&without_source(&public), &evaluated),
                "{id}: {public:?} != {evaluated:?}"
            );
        }
        (Err(public), Err(evaluated)) => {
            assert_eq!(public.code, evaluated.code, "{id}");
            assert_eq!(public.path, evaluated.path, "{id}");
            assert_eq!(public.message, evaluated.message, "{id}");
        }
        _ => panic!("{id}: prepared and public APIs disagree on success"),
    }
}

fn fixture_source() -> Value {
    parse(include_str!("../../../fixtures/core/record-values-current.umf.json"))
}

fn item_identity() -> Value {
    parse(r#"{"module":"fixture","element":"item"}"#)
}

fn good_record() -> Value {
    parse(r#"[{"field":{"module":"fixture","element":"label"},"state":"present","value":{"string":"x"}}]"#)
}

fn field(module: &str, element: &str) -> Value {
    Value::Object(vec![
        (Utf16::from("module"), Value::string_utf8(module)),
        (Utf16::from("element"), Value::string_utf8(element)),
    ])
}

fn entry(field: Value, state: &str, value: Option<Value>) -> Value {
    let mut fields = vec![
        (Utf16::from("field"), field),
        (Utf16::from("state"), Value::string_utf8(state)),
    ];
    if let Some(value) = value {
        fields.push((Utf16::from("value"), value));
    }
    Value::Object(fields)
}

fn carrier(key: &str, value: Value) -> Value {
    Value::Object(vec![(Utf16::from(key), value)])
}

#[test]
fn prepared_evaluator_matches_public_api_on_frozen_fixtures() {
    assert_send_sync::<PreparedCoreRecordValues>();
    let packet = parse(include_str!(
        "../../../tests/rust-core/fixtures/r5-record-values/frozen-typescript.json"
    ));
    let Value::Array(cases) = get(&packet, "cases").unwrap() else {
        panic!("cases")
    };
    let engine = engine();
    for case in cases {
        let id = string(get(case, "id")).unwrap().to_utf8().unwrap();
        let source = get(case, "source").unwrap().clone();
        let identity = get(case, "identity").unwrap();
        let values = get(case, "values").unwrap();
        let public = umf_core::record_values::validate_core_record_values(
            &engine,
            &source,
            identity,
            values,
            &mut Context::ordinary(),
        );
        let prepared = PreparedCoreRecordValues::prepare(
            &engine,
            source.clone(),
            &mut Context::ordinary(),
        )
        .and_then(|prepared| {
            prepared.evaluate(&engine, identity, values, &mut Context::ordinary())
        });
        compare_outcomes(&id, public, prepared);
    }
}

/// Review P2-1: the structural-limit divergence is intentional, pinned here,
/// and deliberately not closed. The frozen `depthCase` source carries a
/// 127-deep `x-deep` member: the public API validates the finished result
/// together with the embedded source and refuses past `max_depth` at
/// `/source/x-deep`, while the prepared evaluator validates only the body and
/// accepts the same record.
#[test]
fn prepared_evaluator_pins_the_frozen_depth_case_divergence() {
    let packet = parse(include_str!(
        "../../../tests/rust-core/fixtures/r5-record-values/frozen-typescript.json"
    ));
    let deep = get(&packet, "depthCase").unwrap();
    let depth = match get(deep, "depth").unwrap() {
        Value::Number(n) => *n as usize,
        _ => panic!("depth"),
    };
    let mut nested = Value::Null;
    for _ in 0..depth {
        nested = Value::Object(vec![(Utf16::from("x"), nested)]);
    }
    let mut deep_source = fixture_source();
    let Value::Object(ref mut fields) = deep_source else {
        panic!("source object")
    };
    fields.push((Utf16::from("x-deep"), nested));
    let engine = engine();
    let identity = item_identity();
    let values = good_record();
    // The public API refuses the finished result at the frozen path.
    let public = umf_core::record_values::validate_core_record_values(
        &engine,
        &deep_source,
        &identity,
        &values,
        &mut Context::ordinary(),
    )
    .unwrap_err();
    let expected = get(deep, "expectedError").unwrap();
    assert_eq!(public.code, string(get(expected, "code")).unwrap().to_utf8().unwrap());
    assert_eq!(public.path, string(get(expected, "path")).unwrap().clone());
    assert_eq!(
        public.message.to_utf8().unwrap(),
        string(get(expected, "message")).unwrap().to_utf8().unwrap()
    );
    // The same source prepares, and the same record evaluates: the body never
    // embeds the deep source, so no structural limit is reached.
    let prepared =
        PreparedCoreRecordValues::prepare(&engine, deep_source, &mut Context::ordinary()).unwrap();
    let evaluated = prepared
        .evaluate(&engine, &identity, &values, &mut Context::ordinary())
        .unwrap();
    assert!(get(&evaluated, "source").is_none(), "body must not embed the source");
    assert_eq!(
        string(get(&evaluated, "operation")).unwrap().to_utf8().unwrap(),
        "validate-core-record-values"
    );
}

/// Review P2-2: identity and values cross the same owned-tree admission as the
/// public API's input copies. Duplicate keys and typed literal errors follow
/// the same rules outside the one documented limit case.
#[test]
fn prepared_evaluator_admits_identity_and_values_exactly_like_the_public_api() {
    let engine = engine();
    let source = fixture_source();
    let identity = item_identity();
    let prepared =
        PreparedCoreRecordValues::prepare(&engine, source.clone(), &mut Context::ordinary()).unwrap();
    let label = field("fixture", "label");
    let duplicate_key = Value::Array(vec![Value::Object(vec![
        (Utf16::from("field"), label.clone()),
        (Utf16::from("state"), Value::string_utf8("present")),
        (Utf16::from("state"), Value::string_utf8("absent")),
        (Utf16::from("value"), carrier("string", Value::string_utf8("x"))),
    ])]);
    compare_outcomes(
        "duplicate-key",
        umf_core::record_values::validate_core_record_values(
            &engine,
            &source,
            &identity,
            &duplicate_key,
            &mut Context::ordinary(),
        ),
        prepared.evaluate(&engine, &identity, &duplicate_key, &mut Context::ordinary()),
    );
    let duplicate_identity = Value::Object(vec![
        (Utf16::from("module"), Value::string_utf8("fixture")),
        (Utf16::from("module"), Value::string_utf8("fixture")),
        (Utf16::from("element"), Value::string_utf8("item")),
    ]);
    compare_outcomes(
        "duplicate-identity-key",
        umf_core::record_values::validate_core_record_values(
            &engine,
            &source,
            &duplicate_identity,
            &good_record(),
            &mut Context::ordinary(),
        ),
        prepared.evaluate(&engine, &duplicate_identity, &good_record(), &mut Context::ordinary()),
    );
    for (id, number) in [
        ("nan", f64::NAN),
        ("negative-zero", -0.0f64),
        ("large-integer", 9_007_199_254_740_992.0f64),
    ] {
        let values = Value::Array(vec![entry(
            label.clone(),
            "present",
            Some(carrier("decimalToken", Value::Number(number))),
        )]);
        compare_outcomes(
            id,
            umf_core::record_values::validate_core_record_values(
                &engine,
                &source,
                &identity,
                &values,
                &mut Context::ordinary(),
            ),
            prepared.evaluate(&engine, &identity, &values, &mut Context::ordinary()),
        );
    }
}

/// Deterministic generated record states over the fixture document: the value
/// carriers a bulk loader uses, nulls, missing, unknown and repeated fields, and
/// strings of 0, 1 and 70,000 characters. Every record must agree with the public
/// API outcome-for-outcome.
fn sweep_entries(i: usize, long: &str) -> Vec<Value> {
    let label = field("fixture", "label");
    let caption = field("fixture", "caption");
    let text = |s: &str| carrier("string", Value::string_utf8(s));
    match i % 12 {
        0 => vec![entry(label.clone(), "present", Some(text("")))],
        1 => vec![entry(label.clone(), "present", Some(text("x")))],
        2 => vec![entry(label.clone(), "present", Some(text(long)))],
        3 => vec![entry(
            label.clone(),
            "present",
            Some(carrier("integerToken", Value::string_utf8("42"))),
        )],
        4 => vec![entry(
            label.clone(),
            "present",
            Some(carrier("decimalToken", Value::string_utf8("1.5"))),
        )],
        5 => vec![entry(label.clone(), "present", Some(carrier("boolean", Value::Bool(true))))],
        6 => vec![entry(caption.clone(), "present", Some(carrier("boolean", Value::Bool(false))))],
        7 => vec![entry(caption.clone(), "present", Some(Value::Null))],
        8 => vec![entry(label.clone(), "absent", None)],
        9 => Vec::new(),
        10 => vec![entry(field("fixture", "ghost"), "present", Some(text("y")))],
        _ => vec![
            entry(label.clone(), "present", Some(text("a"))),
            entry(label, "present", Some(text("b"))),
        ],
    }
}

#[test]
fn prepared_evaluator_sweep_matches_public_api_over_generated_records() {
    let engine = engine();
    let source = fixture_source();
    let identity = item_identity();
    let prepared =
        PreparedCoreRecordValues::prepare(&engine, source.clone(), &mut Context::ordinary()).unwrap();
    let long = "x".repeat(70_000);
    for i in 0..1_000 {
        let id = format!("sweep-{i}");
        let values = Value::Array(sweep_entries(i, &long));
        let public = umf_core::record_values::validate_core_record_values(
            &engine,
            &source,
            &identity,
            &values,
            &mut Context::ordinary(),
        );
        let evaluated = prepared.evaluate(&engine, &identity, &values, &mut Context::ordinary());
        compare_outcomes(&id, public, evaluated);
    }
}

fn count_nodes(value: &Value) -> usize {
    match value {
        Value::Array(items) => 1 + items.iter().map(count_nodes).sum::<usize>(),
        Value::Object(fields) => 1 + fields.iter().map(|(_, v)| count_nodes(v)).sum::<usize>(),
        _ => 1,
    }
}

/// The `max_values` half of the documented divergence, pinned on both sides:
/// under a limit the body fits but body plus source does not, the public API
/// refuses with `LIMIT` while the prepared evaluator accepts the body.
#[test]
fn structural_limit_case_is_pinned_for_both_apis() {
    let engine = engine();
    let source = fixture_source();
    let identity = item_identity();
    let entries: Vec<Value> = (0..400)
        .map(|_| {
            entry(
                field("fixture", "label"),
                "present",
                Some(carrier("string", Value::string_utf8("x"))),
            )
        })
        .collect();
    let values = Value::Array(entries);
    let full = umf_core::record_values::validate_core_record_values(
        &engine,
        &source,
        &identity,
        &values,
        &mut Context::ordinary(),
    )
    .unwrap();
    let total = count_nodes(&full);
    let source_nodes = count_nodes(get(&full, "source").unwrap());
    // The body fits under this limit; the body plus the embedded source does not.
    let limit = total - source_nodes + source_nodes / 2;
    let limits = umf_core::Limits {
        max_values: limit,
        ..umf_core::Limits::ordinary()
    };
    let refused = umf_core::record_values::validate_core_record_values(
        &engine,
        &source,
        &identity,
        &values,
        &mut Context::with_limits(umf_core::ResourceProfile::Cooperative, limits).unwrap(),
    )
    .unwrap_err();
    assert_eq!(refused.code, "LIMIT");
    assert_eq!(refused.message.to_utf8().unwrap(), "JSON structural limit exceeded");
    let prepared =
        PreparedCoreRecordValues::prepare(&engine, source.clone(), &mut Context::ordinary()).unwrap();
    let accepted = prepared
        .evaluate(
            &engine,
            &identity,
            &values,
            &mut Context::with_limits(umf_core::ResourceProfile::Cooperative, limits).unwrap(),
        )
        .unwrap();
    assert_eq!(serialized(&without_source(&full)), serialized(&accepted));
}

#[test]
fn one_prepared_value_spans_eight_threads_with_equal_results() {
    let engine = std::sync::Arc::new(engine());
    let source = fixture_source();
    let prepared = std::sync::Arc::new(
        PreparedCoreRecordValues::prepare(&engine, source.clone(), &mut Context::ordinary()).unwrap(),
    );
    let identity = item_identity();
    let records: Vec<Value> = (0..1_000).map(|i| Value::Array(sweep_entries(i, ""))).collect();
    let rendered = |result: &Result<Value, EngineError>| match result {
        Ok(value) => serialized(value),
        Err(error) => format!(
            "ERR:{}:{}:{}",
            error.code,
            error.path.to_utf8().unwrap(),
            error.message.to_utf8().unwrap()
        ),
    };
    let expected: Vec<String> = records
        .iter()
        .map(|values| rendered(&prepared.evaluate(&engine, &identity, values, &mut Context::ordinary())))
        .collect();
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for (index, values) in records.iter().enumerate() {
                    let actual = rendered(&prepared.evaluate(
                        &engine,
                        &identity,
                        values,
                        &mut Context::ordinary(),
                    ));
                    assert_eq!(actual, expected[index], "thread record {index}");
                }
            });
        }
    });
}
