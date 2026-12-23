// SPDX-License-Identifier: MIT OR Apache-2.0
use std::{fs, path::Path};
use umf_codegen::value::{array_items, member, string_member};
use umf_codegen::{CodegenEngine, CodegenResources};
use umf_core::serialization::{read_json_value, stringify_compact, Format};
use umf_core::{Context, ResourceSet, Utf16, Value};

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn parse(text: &str) -> Value {
    read_json_value(
        &text.encode_utf16().collect::<Vec<_>>(),
        Format::Json,
        &mut Context::catalog(),
    )
    .unwrap()
}
fn load(path: &str) -> Value {
    parse(&fs::read_to_string(root().join(path)).unwrap())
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

fn canonical(value: &Value) -> Value {
    match value {
        Value::Object(members) => {
            let mut members: Vec<_> = members
                .iter()
                .map(|(key, item)| (key.clone(), canonical(item)))
                .collect();
            members.sort_by(|a, b| a.0.units().cmp(b.0.units()));
            Value::Object(members)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        other => other.clone(),
    }
}
fn text(value: &Value) -> String {
    stringify_compact(&canonical(value)).unwrap().to_utf8().unwrap()
}
fn diagnostic_codes(value: &Value) -> Vec<String> {
    array_items(value)
        .unwrap_or(&[])
        .iter()
        .map(|entry| string_member(entry, "code").unwrap().to_utf8().unwrap())
        .collect()
}

fn run(file: &str) -> Vec<String> {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let corpus = load(file);
    let mut failures = Vec::new();
    let cases = array_items(member(&corpus, "cases").unwrap()).unwrap();
    assert!(!cases.is_empty(), "{file} has no cases");
    for case in cases {
        let id = string_member(case, "id").unwrap().to_utf8().unwrap();
        let input = member(case, "input").unwrap();
        let expect = member(case, "expect").unwrap();
        let operation = string_member(case, "operation").unwrap().to_utf8().unwrap();
        let mut ctx = Context::ordinary();
        let observed = match operation.as_str() {
            "inspectTableLifecycle" => {
                engine.inspect_table_lifecycle(member(input, "source").unwrap(), &mut ctx)
            }
            "compileTableDeployment" => engine.compile_table_deployment(input, &mut ctx),
            other => panic!("{id}: unknown operation {other}"),
        }
        .unwrap();
        let passed = if let Some(codes) = member(expect, "codes") {
            let wanted: Vec<String> = array_items(codes)
                .unwrap()
                .iter()
                .map(|code| match code {
                    Value::String(code) => code.to_utf8().unwrap(),
                    _ => panic!("{id}: code"),
                })
                .collect();
            let seen =
                diagnostic_codes(member(&observed, "diagnostics").unwrap_or(&Value::Null));
            if seen != wanted {
                eprintln!("{id}: {seen:?}");
            }
            seen == wanted
        } else {
            text(member(expect, "result").unwrap()) == text(&observed)
        };
        if !passed {
            if std::env::var_os("UMF_FIXTURE_SHOW").is_some() {
                fs::write(format!("/tmp/a1/observed-{id}.json"), text(&observed)).unwrap();
            }
            failures.push(format!("{file}#{id}"));
        }
    }
    failures
}

#[test]
fn inspection_cases() {
    let failures = run("fixtures/table-lifecycle/row-rules/inspection-cases.json");
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn compiled_vectors() {
    let failures = run("fixtures/table-lifecycle/row-rules/vectors-0.1.json");
    assert!(failures.is_empty(), "{failures:?}");
}
