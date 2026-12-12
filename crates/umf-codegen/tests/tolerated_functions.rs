// SPDX-License-Identifier: MIT OR Apache-2.0
//! Operator-named tolerated platform functions in the table deployment configuration (CONTRACT-081, #201).
use std::{fs, path::Path};
use umf_codegen::value::member;
use umf_codegen::{CodegenEngine, CodegenResources};
use umf_core::serialization::{read_json_value, write_json_value, Format};
use umf_core::{Context, ResourceSet, Utf16, Value};

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn load(path: &str) -> Value {
    let text = fs::read_to_string(root().join(path)).unwrap();
    read_json_value(
        &text.encode_utf16().collect::<Vec<_>>(),
        Format::Json,
        &mut Context::catalog(),
    )
    .unwrap()
}
fn obj(fields: Vec<(&str, Value)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(key, value)| (Utf16::from(key), value))
            .collect(),
    )
}
#[allow(dead_code)]
fn arr<'a>(value: &'a mut Value, name: &str) -> &'a mut Vec<Value> {
    let Value::Object(fields) = value else {
        panic!("expected object")
    };
    let value = fields
        .iter_mut()
        .find(|(key, _)| key == &Utf16::from(name))
        .map(|(_, v)| v)
        .unwrap();
    let Value::Array(values) = value else {
        panic!("expected array {name}")
    };
    values
}
#[allow(dead_code)]
fn child_mut<'a>(value: &'a mut Value, name: &str) -> &'a mut Value {
    let Value::Object(fields) = value else {
        panic!("expected object")
    };
    fields
        .iter_mut()
        .find(|(key, _)| key == &Utf16::from(name))
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("missing {name}"))
}
fn set(value: &mut Value, name: &str, replacement: Value) {
    let Value::Object(fields) = value else {
        panic!("expected object")
    };
    if let Some((_, value)) = fields.iter_mut().find(|(key, _)| key == &Utf16::from(name)) {
        *value = replacement;
    } else {
        fields.push((Utf16::from(name), replacement));
    }
}
fn resources() -> CodegenResources {
    let tables = load("spec/extensions/tables/package.json");
    let actions = load("spec/extensions/actions/package.json");
    CodegenResources::new(
        ResourceSet::new(
            load("spec/core/schema.json"),
            load("spec/core/semantic-type-reference.schema.json"),
            load("spec/core/extension-package.schema.json"),
            load("spec/metamodel/generated/core-constraints.json"),
            load("spec/metamodel/generated/domain-policy.json"),
        ),
        tables.clone(),
        member(&tables, "schema").unwrap().clone(),
        actions.clone(),
        member(&actions, "schema").unwrap().clone(),
        load("spec/extensions/binding/package.json"),
        load("spec/extensions/binding-stable/package.json"),
        &mut Context::catalog(),
    )
    .unwrap()
}

fn fixture() -> (String, Value) {
    let request = load("crates/umf-codegen/tests/fixtures/inventory-initial-request.json");
    let next = member(&request, "next").unwrap();
    let Value::String(text) = member(member(next, "source").unwrap(), "utf8").unwrap() else {
        panic!("source text")
    };
    (text.to_utf8().unwrap(), member(next, "configuration").unwrap().clone())
}

fn with_tolerated(mut configuration: Value, names: Option<Vec<Value>>) -> Value {
    let Value::Object(fields) = &mut configuration else { panic!("object") };
    fields.retain(|(key, _)| key != &Utf16::from("toleratedFunctions"));
    if let Some(names) = names {
        fields.push((Utf16::from("toleratedFunctions"), Value::Array(names)));
    }
    configuration
}

fn names(list: &[&str]) -> Option<Vec<Value>> {
    Some(list.iter().map(|n| Value::string_utf8(n)).collect())
}

const LAKEBASE: [&str; 3] = [
    "public.grant_all_on_new_sequences()",
    "public.grant_select_on_new_objects()",
    "public.grant_usage_on_new_schema()",
];

fn compile(
    engine: &CodegenEngine<'_>,
    text: &str,
    configuration: &Value,
) -> Value {
    let request = obj(vec![
        ("text", Value::string_utf8(text)),
        ("configuration", configuration.clone()),
    ]);
    engine
        .compile_table_deployment(&request, &mut Context::ordinary())
        .unwrap()
}

fn compiled(result: &Value) -> bool {
    member(result, "status") == Some(&Value::string_utf8("compiled"))
}

#[test]
fn tolerated_functions_are_exact_digest_bound_and_refused_otherwise() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let (text, base) = fixture();

    let plain = compile(&engine, &text, &with_tolerated(base.clone(), None));
    assert!(compiled(&plain), "{plain:?}");
    let plain_bundle = member(&plain, "bundle").unwrap();
    assert!(member(member(plain_bundle, "configuration").unwrap(), "toleratedFunctions").is_none());

    let full = compile(&engine, &text, &with_tolerated(base.clone(), names(&LAKEBASE)));
    assert!(compiled(&full), "{full:?}");
    let full_bundle = member(&full, "bundle").unwrap();
    let partial = compile(&engine, &text, &with_tolerated(base.clone(), names(&LAKEBASE[..2])));
    let partial_bundle = member(&partial, "bundle").unwrap();
    for field in ["configurationDigest", "bundleDigest"] {
        let digests = [plain_bundle, full_bundle, partial_bundle]
            .map(|bundle| member(bundle, field).unwrap().clone());
        assert!(
            digests[0] != digests[1] && digests[1] != digests[2] && digests[0] != digests[2],
            "{field} must change with the list"
        );
    }
    assert_eq!(
        member(member(full_bundle, "configuration").unwrap(), "toleratedFunctions"),
        Some(&Value::Array(LAKEBASE.iter().map(|n| Value::string_utf8(n)).collect()))
    );
    let verified = engine
        .verify_table_deployment(full_bundle, &mut Context::ordinary())
        .unwrap();
    assert_eq!(member(&verified, "bundleDigest"), member(full_bundle, "bundleDigest"));
    let mut tampered = full_bundle.clone();
    let Value::Object(fields) = &mut tampered else { panic!("object") };
    let (_, configuration) = fields.iter_mut().find(|(k, _)| k == &Utf16::from("configuration")).unwrap();
    let Value::Object(configuration) = configuration else { panic!("object") };
    configuration.retain(|(k, _)| k != &Utf16::from("toleratedFunctions"));
    assert!(
        engine.verify_table_deployment(&tampered, &mut Context::ordinary()).is_err(),
        "dropping the list from a retained bundle must not verify"
    );

    let refused: [(&str, Option<Vec<Value>>); 11] = [
        ("empty", Some(vec![])),
        ("not an array of strings", Some(vec![Value::Bool(true)])),
        ("unsorted", names(&[LAKEBASE[1], LAKEBASE[0]])),
        ("duplicate", names(&[LAKEBASE[0], LAKEBASE[0]])),
        ("name without signature", names(&["public.grant_all_on_new_sequences"])),
        ("schema wildcard", names(&["public.*"])),
        ("pattern", names(&["public.grant_%()"])),
        ("unqualified", names(&["grant_all_on_new_sequences()"])),
        ("system schema", names(&["pg_catalog.now()"])),
        ("install schema", names(&["note_inventory.helper()"])),
        ("information_schema", names(&["information_schema.f()"])),
    ];
    for (label, list) in refused {
        let result = compile(&engine, &text, &with_tolerated(base.clone(), list));
        assert!(!compiled(&result), "{label} must be refused: {result:?}");
    }
}

#[test]
fn name_grammar_and_length_follow_canonical_postgresql_text() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let (text, base) = fixture();
    let accepted = |list: &[String]| {
        let list: Vec<&str> = list.iter().map(String::as_str).collect();
        compiled(&compile(&engine, &text, &with_tolerated(base.clone(), names(&list))))
    };
    // PostgreSQL prints quoted identifiers with embedded dots, parentheses and quotes.
    assert!(accepted(&["\"review(test\".\"Odd.Name\"()".to_string()]));
    assert!(accepted(&["\"a\"\"b\".f(integer)".to_string()]));
    // The limit counts characters, as the JSON Schema `maxLength` does, not UTF-8 bytes.
    let args = |n: usize| format!("public.f(\"{}\")", "é".repeat(n));
    let head = "public.f(\"\")".chars().count();
    assert!(accepted(&[args(512 - head)]), "512 characters (more than 512 bytes) are accepted");
    assert!(!accepted(&[args(513 - head)]), "513 characters are refused");
    // Not the canonical shape.
    for bad in ["public.f", "public..f()", ".f()", "\"\".f()", "Public.f()", "public.F()", "1a.f()", "public.f()x", "(public.f)", "public f()"] {
        assert!(!accepted(&[bad.to_string()]), "{bad} must be refused");
    }
    // The install schema is refused even when written quoted.
    assert!(!accepted(&["\"note_inventory\".f()".to_string()]));
}
