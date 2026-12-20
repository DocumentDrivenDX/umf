// SPDX-License-Identifier: MIT OR Apache-2.0
use serde_json::Value as Json;
use umf_core::{Context, EngineError, Utf16, Value};
use umf_core_wire::{
    copy_wire_envelope, encode, read_typescript_json_value_wire,
    read_typescript_json_value_wire_with_control, read_value_wire, read_value_wire_with_control,
    write_typescript_json_value_wire, write_typescript_json_value_wire_with_control,
    write_value_wire,
};

fn source_wire(source: &str) -> String {
    encode(
        &Value::String(Utf16::from(source)),
        &mut Context::ordinary(),
    )
    .unwrap()
}

fn response(text: &str) -> Json {
    serde_json::from_str(text).unwrap()
}

fn message(value: &Json) -> String {
    String::from_utf16(
        &value["messageUnits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|unit| unit.as_u64().unwrap() as u16)
            .collect::<Vec<_>>(),
    )
    .unwrap()
}

fn decoded_string(value: &Json) -> String {
    let wire = value["wire"].as_str().unwrap();
    let Value::String(text) = umf_core_wire::decode(wire, &mut Context::ordinary()).unwrap() else {
        panic!("expected tagged string");
    };
    String::from_utf16(text.units()).unwrap()
}

#[test]
fn generic_reader_supports_json_and_yaml_but_keeps_rust_error_taxonomy() {
    let yaml = response(&read_value_wire(
        &source_wire("name: example\nitems:\n  - true\n  - 1.25\n"),
        "yaml",
    ));
    assert_eq!(yaml["status"], "ok");

    let json = response(&read_value_wire(
        &source_wire("{\"name\":\"example\",\"items\":[true,1.25]}"),
        "json",
    ));
    assert_eq!(json["status"], "ok");

    let alias = response(&read_value_wire(&source_wire("x: &a 1\ny: *a\n"), "yaml"));
    assert_eq!(alias["status"], "error");
    assert_eq!(alias["code"], "YAML_ALIAS");
    assert_eq!(message(&alias), "YAML aliases are not allowed");
}

#[test]
fn generic_writer_supports_yaml_and_json_formats() {
    let value = Value::Object(vec![
        (Utf16::from("name"), Value::string_utf8("example")),
        (
            Utf16::from("items"),
            Value::Array(vec![Value::Bool(true), Value::Number(1.25)]),
        ),
    ]);
    let wire = encode(&value, &mut Context::ordinary()).unwrap();
    let yaml = response(&write_value_wire(&wire, "yaml"));
    assert_eq!(yaml["status"], "ok");
    assert_eq!(
        decoded_string(&yaml),
        "\"name\": \"example\"\n\"items\":\n  - true\n  - 1.25\n"
    );
    let json = response(&write_value_wire(&wire, "json"));
    assert_eq!(json["status"], "ok");
    assert!(decoded_string(&json).starts_with("{\n  \"name\""));
}

#[test]
fn reader_honors_host_control_before_returning_a_value() {
    let wire = source_wire("name: example\n");
    let mut calls = 0;
    let result = response(&read_value_wire_with_control(
        &wire,
        "yaml",
        &mut |amount| {
            calls += 1;
            assert!(amount > 0);
            Err(EngineError::new(
                "RESOURCE_LIMIT",
                Utf16::default(),
                "Host work budget exceeded",
            ))
        },
    ));
    assert!(calls > 0);
    assert_eq!(result["status"], "error");
    assert_eq!(result["code"], "RESOURCE_LIMIT");
    assert_eq!(message(&result), "Host work budget exceeded");
}

#[test]
fn typescript_json_value_profile_is_opt_in_yaml_default_and_admits_format_strictly() {
    let result = response(&read_typescript_json_value_wire(
        &source_wire("name: example\nitems:\n  - true\n"),
        "yaml",
        false,
    ));
    assert_eq!(result["status"], "ok");

    let generic = response(&read_value_wire(&source_wire("x: &a 1\ny: *a\n"), "yaml"));
    let profile = response(&read_typescript_json_value_wire(
        &source_wire("x: &a 1\ny: *a\n"),
        "yaml",
        false,
    ));
    assert_eq!(generic["code"], "YAML_ALIAS");
    assert_eq!(profile["code"], "ALIAS");

    let invalid = response(&read_typescript_json_value_wire(&source_wire("{}"), "YAML", false));
    assert_eq!(invalid["status"], "error");
    assert_eq!(invalid["code"], "FORMAT");

    let syntax_precedence = response(&read_typescript_json_value_wire(
        &source_wire("{\"x\": 1, \"x\": 2,}"),
        "json",
        false,
    ));
    assert_eq!(syntax_precedence["code"], "SYNTAX");
}

#[test]
fn typescript_json_value_catalog_scope_raises_only_the_value_budget() {
    // The outer array plus 100,001 nulls is 100,002 values: above the ordinary
    // budget and within the explicit catalog budget.
    let items = vec!["null"; 100_001].join(",");
    let source = format!("[{items}]");
    let ordinary = response(&read_typescript_json_value_wire(&source_wire(&source), "json", false));
    assert_eq!(ordinary["status"], "error");
    assert_eq!(ordinary["code"], "LIMIT");
    let catalog = response(&read_typescript_json_value_wire(&source_wire(&source), "json", true));
    assert_eq!(catalog["status"], "ok");

    // The catalog scope stays finite and keeps the ordinary depth bound.
    let deep = format!("{}0{}", "[".repeat(130), "]".repeat(130));
    let refused = response(&read_typescript_json_value_wire(&source_wire(&deep), "json", true));
    assert_eq!(refused["status"], "error");
    assert_eq!(refused["code"], "LIMIT");

    let invalid = response(&read_typescript_json_value_wire(&source_wire("{"), "json", true));
    assert_eq!(invalid["status"], "error");

    // Copy re-admits the semantic tree under the same scope: the wire fixture
    // is encoded under the catalog budget, ordinary copy refuses it, catalog
    // copy carries it through.
    let large_array = Value::Array(vec![Value::Null; 100_002]);
    let array_wire = encode(&large_array, &mut Context::catalog()).unwrap();
    let copied_ordinary = response(&copy_wire_envelope(&array_wire, false));
    assert_eq!(copied_ordinary["status"], "error");
    assert_eq!(copied_ordinary["code"], "LIMIT");
    let copied_catalog = response(&copy_wire_envelope(&array_wire, true));
    assert_eq!(copied_catalog["status"], "ok");

    // Receipt-side serialization carries the scope as well.
    let written_ordinary = response(&write_typescript_json_value_wire(&array_wire, "json", false));
    assert_eq!(written_ordinary["status"], "error");
    assert_eq!(written_ordinary["code"], "LIMIT");
    let written_catalog = response(&write_typescript_json_value_wire(&array_wire, "json", true));
    assert_eq!(written_catalog["status"], "ok");
}

#[test]
fn typescript_yaml_diagnostics_keep_exact_source_spans_on_wire() {
    let duplicate = response(&read_typescript_json_value_wire(
        &source_wire("x: 1\nx: 2\n"),
        "yaml",
        false,
    ));
    assert_eq!(duplicate["status"], "error");
    assert_eq!(duplicate["code"], "SYNTAX");
    assert_eq!(duplicate["pathUnits"], serde_json::json!([]));
    assert_eq!(
        message(&duplicate),
        "Map keys must be unique at line 2, column 1:\n\nx: 1\nx: 2\n^\n"
    );

    let documents = response(&read_typescript_json_value_wire(
        &source_wire("---\nx: 1\n---\ny: 2\n"),
        "yaml",
        false,
    ));
    assert_eq!(documents["status"], "error");
    assert_eq!(documents["code"], "SYNTAX");
    assert_eq!(documents["pathUnits"], serde_json::json!([]));
    assert_eq!(
        message(&documents),
        "Source contains multiple documents; please use YAML.parseAllDocuments() at line 3, column 1:\n\nx: 1\n---\n^\n"
    );
}

#[test]
fn host_control_can_deny_yaml_diagnostic_work() {
    let source = format!("{}x: 1\nx: 2\n", "# filler\n".repeat(128));
    let wire = source_wire(&source);
    let mut completed_calls = 0usize;
    let completed = response(&read_typescript_json_value_wire_with_control(
        &wire,
        "yaml",
        false,
        &mut |_| {
            completed_calls += 1;
            Ok(())
        },
    ));
    assert_eq!(completed["code"], "SYNTAX");
    assert!(completed_calls > 0);

    let mut denied_calls = 0usize;
    let mut denied_amount = None;
    let denied = response(&read_typescript_json_value_wire_with_control(
        &wire,
        "yaml",
        false,
        &mut |amount| {
            denied_calls += 1;
            if denied_calls == completed_calls {
                denied_amount = Some(amount);
                Err(EngineError::new(
                    "RESOURCE_LIMIT",
                    Utf16::default(),
                    "Host work budget exceeded",
                ))
            } else {
                Ok(())
            }
        },
    ));
    assert_eq!(denied["code"], "RESOURCE_LIMIT");
    assert_eq!(message(&denied), "Host work budget exceeded");
    assert_eq!(denied_calls, completed_calls);
    assert!(denied_amount.unwrap() <= 161);
}

#[test]
fn typescript_json_value_profile_honors_host_control() {
    let mut calls = 0;
    let result = response(&read_typescript_json_value_wire_with_control(
        &source_wire("name: example\n"),
        "yaml",
        false,
        &mut |amount| {
            calls += 1;
            assert!(amount > 0);
            Err(EngineError::new(
                "RESOURCE_LIMIT",
                Utf16::default(),
                "Host work budget exceeded",
            ))
        },
    ));
    assert!(calls > 0);
    assert_eq!(result["code"], "RESOURCE_LIMIT");
    assert_eq!(message(&result), "Host work budget exceeded");
}

#[test]
fn typescript_json_value_writer_is_yaml_default_and_keeps_generic_writer_separate() {
    let value = Value::Object(vec![
        (Utf16::from("name"), Value::string_utf8("example")),
        (
            Utf16::from("items"),
            Value::Array(vec![Value::Bool(true), Value::Number(1.25)]),
        ),
    ]);
    let wire = encode(&value, &mut Context::ordinary()).unwrap();
    let yaml = response(&write_typescript_json_value_wire(&wire, "yaml", false));
    assert_eq!(yaml["status"], "ok");
    assert_eq!(
        decoded_string(&yaml),
        "name: example\nitems:\n  - true\n  - 1.25\n"
    );

    let json = response(&write_typescript_json_value_wire(&wire, "json", false));
    assert_eq!(
        decoded_string(&json),
        "{\n  \"name\": \"example\",\n  \"items\": [\n    true,\n    1.25\n  ]\n}\n"
    );
    let generic = response(&write_value_wire(&wire, "yaml"));
    assert_eq!(
        decoded_string(&generic),
        "\"name\": \"example\"\n\"items\":\n  - true\n  - 1.25\n"
    );

    let invalid = response(&write_typescript_json_value_wire(&wire, "YAML", false));
    assert_eq!(invalid["code"], "FORMAT");
}

#[test]
fn typescript_json_value_writer_preserves_refusals_limits_and_host_control() {
    for (bits, expected) in [("8000000000000000", "-0\n"), ("4340000000000000", "9007199254740992\n")] {
        let wire = format!(r#"{{"kind":"number","bits":"{bits}"}}"#);
        let result = response(&write_typescript_json_value_wire(&wire, "json", false));
        assert_eq!(decoded_string(&result), expected);
    }
    for bits in ["7ff0000000000000", "fff0000000000000", "7ff8000000000042"] {
        let wire = format!(r#"{{"kind":"number","bits":"{bits}"}}"#);
        let result = response(&write_typescript_json_value_wire(&wire, "json", false));
        assert_eq!(result["code"], "NUMBER");
        assert_eq!(message(&result), "Non-finite number requires tagged encoding");
    }

    let large = Value::String(Utf16::from("x".repeat(4_000_001)));
    let wire = encode(&large, &mut Context::ordinary()).unwrap();
    let result = response(&write_typescript_json_value_wire(&wire, "json", false));
    assert_eq!(result["code"], "LIMIT");
    assert_eq!(message(&result), "Serialized text exceeds limit");

    let small = encode(&Value::string_utf8("x"), &mut Context::ordinary()).unwrap();
    let result = response(&write_typescript_json_value_wire_with_control(
        &small,
        "yaml",
        &mut |_| {
            Err(EngineError::new(
                "RESOURCE_LIMIT",
                Utf16::default(),
                "Host work budget exceeded",
            ))
        },
        false,
    ));
    assert_eq!(result["code"], "RESOURCE_LIMIT");
    assert_eq!(message(&result), "Host work budget exceeded");
}
