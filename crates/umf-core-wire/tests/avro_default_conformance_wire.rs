// SPDX-License-Identifier: MIT OR Apache-2.0
use umf_core::{avro_document::import_schema, Context, Utf16, Value};
use umf_core_wire::{avro_binding, decode, encode, native_family_binding};

fn object(fields: Vec<(&str, Value)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(key, value)| (Utf16::from(key), value))
            .collect(),
    )
}

fn document(schema: &str) -> Value {
    import_schema(
        &Utf16::from("default-conformance"),
        &schema.encode_utf16().collect::<Vec<_>>(),
        &[],
        &mut Context::ordinary(),
    )
    .unwrap()
}

fn call(op: &str, mut fields: Vec<(&str, Value)>) -> Value {
    fields.push(("profile", Value::string_utf8(avro_binding::PROFILE)));
    fields.push(("op", Value::string_utf8(op)));
    let wire = encode(&object(fields), &mut Context::ordinary()).unwrap();
    let envelope: serde_json::Value =
        serde_json::from_str(&native_family_binding::execute_wire("avro", &wire)).unwrap();
    assert_eq!(envelope["status"], "ok", "{envelope}");
    decode(envelope["wire"].as_str().unwrap(), &mut Context::ordinary()).unwrap()
}

fn inspect(schema: &str) -> Value {
    call("avro.inspect", vec![("document", document(schema))])
}

fn member<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(fields) = value else {
        panic!("object expected")
    };
    &fields
        .iter()
        .find(|(key, _)| key == &Utf16::from(name))
        .unwrap()
        .1
}

fn text(value: &Value) -> String {
    let Value::String(text) = value else {
        panic!("string expected")
    };
    text.to_utf8().unwrap()
}

fn diagnostics(validation: &Value) -> Vec<(String, String)> {
    let Value::Array(items) = member(validation, "diagnostics") else {
        panic!("diagnostics array expected")
    };
    items
        .iter()
        .map(|item| (text(member(item, "code")), text(member(item, "path"))))
        .collect()
}

/// US-007 / CONTRACT-007: a union-typed field whose default matches the first
/// union branch compiles under the avsc 5.7.9 profile, so the SDK report stays
/// complete and conservative edits are allowed through (the blanket union gate
/// used to mark every union default as a validator limit).
#[test]
fn first_union_branch_default_stays_complete_and_editable() {
    let source = document(
        r#"{"type":"record","name":"R","fields":[{"name":"id","type":["null","int"],"default":null}]}"#,
    );
    let validation = inspect(
        r#"{"type":"record","name":"R","fields":[{"name":"id","type":["null","int"],"default":null}]}"#,
    );
    assert_eq!(member(&validation, "valid"), &Value::Bool(true));
    assert_eq!(member(&validation, "complete"), &Value::Bool(true));
    assert!(
        !diagnostics(&validation)
            .iter()
            .any(|(code, _)| code == "AVRO_VALIDATOR_LIMIT"),
        "{validation:?}"
    );
    // The conservative edit gate accepts the document; replacing the type with
    // another union whose first branch still matches the default stays valid.
    let edited = call(
        "avro.editNode",
        vec![
            ("document", source),
            ("path", Value::string_utf8("/fields/0/type")),
            ("replacementJson", Value::string_utf8("[\"null\",\"long\"]")),
        ],
    );
    let Value::Object(members) = &edited else {
        panic!("edited document expected")
    };
    assert!(!members.is_empty());
}

/// A default that does not match its declared primitive type cannot compile
/// under the avsc 5.7.9 profile; it must keep the SDK report incomplete and be
/// reported as AVRO_VALIDATOR_LIMIT (CONTRACT-007 reserves that code for
/// validator compilation failures).
#[test]
fn mistyped_primitive_default_is_reported_as_validator_limit() {
    let validation = inspect(
        r#"{"type":"record","name":"R","fields":[{"name":"id","type":"int","default":"nope"}]}"#,
    );
    assert_eq!(member(&validation, "valid"), &Value::Bool(true));
    assert_eq!(member(&validation, "complete"), &Value::Bool(false));
    let found = diagnostics(&validation);
    let limits: Vec<&(String, String)> = found
        .iter()
        .filter(|(code, _)| code == "AVRO_VALIDATOR_LIMIT")
        .collect();
    assert!(!limits.is_empty(), "{validation:?}");
    assert!(
        limits
            .iter()
            .any(|(_, path)| path.ends_with("/fields/0/default")),
        "{limits:?}"
    );
}

/// An enum default outside the declared symbol list cannot compile either; an
/// in-bounds symbol default keeps the report complete.
#[test]
fn enum_default_outside_symbols_is_incomplete_and_in_bounds_stays_complete() {
    let outside = inspect(
        r#"{"type":"record","name":"R","fields":[{"name":"s","type":{"type":"enum","name":"E","symbols":["A","B"]},"default":"C"}]}"#,
    );
    assert_eq!(member(&outside, "valid"), &Value::Bool(true));
    assert_eq!(member(&outside, "complete"), &Value::Bool(false));
    assert!(
        diagnostics(&outside)
            .iter()
            .any(|(code, path)| code == "AVRO_VALIDATOR_LIMIT"
                && path.ends_with("/fields/0/default")),
        "{outside:?}"
    );

    let inside = inspect(
        r#"{"type":"record","name":"R","fields":[{"name":"s","type":{"type":"enum","name":"E","symbols":["A","B"]},"default":"A"}]}"#,
    );
    assert_eq!(member(&inside, "valid"), &Value::Bool(true));
    assert_eq!(member(&inside, "complete"), &Value::Bool(true));
    assert!(
        !diagnostics(&inside)
            .iter()
            .any(|(code, _)| code == "AVRO_VALIDATOR_LIMIT"),
        "{inside:?}"
    );
}

/// US-007-AC3: an in-range int default is interpreted by the bounded profile;
/// the retained-default notice stays within the completeness allowlist instead
/// of blocking every honest scalar default.
#[test]
fn in_range_int_default_keeps_the_report_complete() {
    let validation =
        inspect(r#"{"type":"record","name":"R","fields":[{"name":"n","type":"int","default":7}]}"#);
    assert_eq!(member(&validation, "valid"), &Value::Bool(true));
    assert_eq!(member(&validation, "complete"), &Value::Bool(true));
    assert!(
        !diagnostics(&validation)
            .iter()
            .any(|(code, _)| code == "AVRO_VALIDATOR_LIMIT"),
        "{validation:?}"
    );
}

/// CONTRACT-007: an array default is interpreted element by element; an element
/// that disagrees with `items` keeps the SDK report incomplete, while a fully
/// conforming default stays complete.
#[test]
fn array_default_elements_are_interpreted() {
    let bad = inspect(
        r#"{"type":"record","name":"R","fields":[{"name":"tags","type":{"type":"array","items":"string"},"default":[1]}]}"#,
    );
    assert_eq!(member(&bad, "valid"), &Value::Bool(true));
    assert_eq!(member(&bad, "complete"), &Value::Bool(false));
    assert!(
        diagnostics(&bad)
            .iter()
            .any(|(code, path)| code == "AVRO_VALIDATOR_LIMIT"
                && path.ends_with("/fields/0/default")),
        "{bad:?}"
    );

    let good = inspect(
        r#"{"type":"record","name":"R","fields":[{"name":"tags","type":{"type":"array","items":"string"},"default":["a"]}]}"#,
    );
    assert_eq!(member(&good, "valid"), &Value::Bool(true));
    assert_eq!(member(&good, "complete"), &Value::Bool(true));
    assert!(
        !diagnostics(&good)
            .iter()
            .any(|(code, _)| code == "AVRO_VALIDATOR_LIMIT"),
        "{good:?}"
    );
}

/// A record default is interpreted recursively: every retained member must
/// conform to its declared field, and a member without a declared field stays
/// an explicit finding instead of a silent drop.
#[test]
fn record_default_members_are_interpreted_recursively() {
    let fields = r#"{"type":"record","name":"P","fields":[{"name":"x","type":"int"},{"name":"label","type":"string"}]}"#;
    let bad = format!(
        r#"{{"type":"record","name":"R","fields":[{{"name":"point","type":{fields},"default":{{"x":1,"label":7}}}}]}}"#
    );
    let validation = inspect(&bad);
    assert_eq!(member(&validation, "valid"), &Value::Bool(true));
    assert_eq!(member(&validation, "complete"), &Value::Bool(false));
    assert!(
        diagnostics(&validation)
            .iter()
            .any(|(code, path)| code == "AVRO_VALIDATOR_LIMIT"
                && path.ends_with("/fields/0/default")),
        "{validation:?}"
    );

    let unknown_member = r#"{"type":"record","name":"R","fields":[{"name":"point","type":{"type":"record","name":"P","fields":[{"name":"x","type":"int"}]},"default":{"extra":1}}]}"#;
    let validation = inspect(unknown_member);
    assert_eq!(member(&validation, "valid"), &Value::Bool(true));
    assert_eq!(member(&validation, "complete"), &Value::Bool(false));
    assert!(
        diagnostics(&validation)
            .iter()
            .any(|(code, _)| code == "AVRO_VALIDATOR_LIMIT"),
        "{validation:?}"
    );
}

/// CONTRACT-007 minor fix: an int or long default must be an integer value in
/// range — a fractional number such as 1.5 cannot compile — while float and
/// double defaults accept any JSON number.
#[test]
fn fractional_int_default_is_incomplete_and_float_defaults_stay_complete() {
    let bad = inspect(
        r#"{"type":"record","name":"R","fields":[{"name":"n","type":"int","default":1.5}]}"#,
    );
    assert_eq!(member(&bad, "valid"), &Value::Bool(true));
    assert_eq!(member(&bad, "complete"), &Value::Bool(false));
    assert!(
        diagnostics(&bad)
            .iter()
            .any(|(code, path)| code == "AVRO_VALIDATOR_LIMIT"
                && path.ends_with("/fields/0/default")),
        "{bad:?}"
    );

    let good = inspect(
        r#"{"type":"record","name":"R","fields":[{"name":"f","type":"float","default":1.5},{"name":"d","type":"double","default":-0.25}]}"#,
    );
    assert_eq!(member(&good, "valid"), &Value::Bool(true));
    assert_eq!(member(&good, "complete"), &Value::Bool(true));
    assert!(
        !diagnostics(&good)
            .iter()
            .any(|(code, _)| code == "AVRO_VALIDATOR_LIMIT"),
        "{good:?}"
    );
}

/// CONTRACT-007 round 4: avsc 5.7.9 rejects a record default that omits a
/// declared field with no default of its own, so the SDK report stays
/// incomplete with an AVRO_VALIDATOR_LIMIT finding; a nested union default
/// matching the first branch compiles and keeps the report complete.
#[test]
fn record_default_omission_is_incomplete_and_nested_union_first_branch_stays_complete() {
    let omitting = inspect(
        r#"{"type":"record","name":"R","fields":[{"name":"point","type":{"type":"record","name":"P","fields":[{"name":"x","type":"int"}]},"default":{}}]}"#,
    );
    assert_eq!(member(&omitting, "valid"), &Value::Bool(true));
    assert_eq!(member(&omitting, "complete"), &Value::Bool(false));
    assert!(
        diagnostics(&omitting)
            .iter()
            .any(|(code, path)| code == "AVRO_VALIDATOR_LIMIT"
                && path.ends_with("/fields/0/default")),
        "{omitting:?}"
    );

    // A field carrying its own default may be omitted from the record default.
    let defaulted = inspect(
        r#"{"type":"record","name":"R","fields":[{"name":"point","type":{"type":"record","name":"P","fields":[{"name":"x","type":"int","default":0}]},"default":{}}]}"#,
    );
    assert_eq!(member(&defaulted, "complete"), &Value::Bool(true));

    let nested_null = inspect(
        r#"{"type":"record","name":"R","fields":[{"name":"point","type":{"type":"record","name":"P","fields":[{"name":"id","type":["null","int"],"default":null}]},"default":{"id":null}}]}"#,
    );
    assert_eq!(member(&nested_null, "valid"), &Value::Bool(true));
    assert_eq!(member(&nested_null, "complete"), &Value::Bool(true));
    assert!(
        !diagnostics(&nested_null)
            .iter()
            .any(|(code, _)| code == "AVRO_VALIDATOR_LIMIT"),
        "{nested_null:?}"
    );
}
