// SPDX-License-Identifier: MIT OR Apache-2.0
//! Histories installed by released compilers keep verifying (CONTRACT-081).
use std::{fs, path::Path};
use umf_codegen::value::member;
use umf_codegen::{CodegenEngine, CodegenResources};
use umf_core::serialization::{read_json_value, Format};
use umf_core::{Context, ResourceSet, Utf16, Value};

fn load(path: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
    let text = fs::read_to_string(path).unwrap();
    read_json_value(
        &text.encode_utf16().collect::<Vec<_>>(),
        Format::Json,
        &mut Context::catalog(),
    )
    .unwrap()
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

/// umf-codegen 0.10.22 wrote each history: 002 widens `events.owner` from
/// `timestamptz(3)` to `timestamptz` while the `notes` policy names its own
/// `owner`. The second also widens an array of the same that has a default.
#[test]
fn an_installed_widening_replays_under_the_decisions_that_wrote_it() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    for path in [
        "tests/lifecycle/rounding-shape-history.json",
        "tests/lifecycle/rounding-shape-default-history.json",
    ] {
        replays(&engine, path);
    }
}

/// No compiler wrote these: an unchanged declaration moved off rounding storage
/// without the current checks (with and without a row policy on the column), and
/// a current column moved back to rounding storage.
#[test]
fn a_plan_no_compiler_emitted_is_refused() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let Value::Array(plans) = load("tests/lifecycle/rounding-shape-unemitted-plans.json") else {
        panic!("plans")
    };
    let results: Vec<_> = plans
        .iter()
        .map(|plan| {
            match engine.verify_table_migration(plan, &mut Context::ordinary()) {
                Ok(_) => "accepted".to_owned(),
                Err(error) => error.code.as_str().to_owned(),
            }
        })
        .collect();
    assert_eq!(results, ["TABLE_MIGRATION_UNSUPPORTED"; 3]);
}

fn replays(engine: &CodegenEngine<'_>, path: &str) {
    let Value::Array(plans) = load(path) else {
        panic!("plans")
    };
    let error = engine
        .verify_table_migration(&plans[0], &mut Context::ordinary())
        .unwrap_err();
    assert_eq!(error.code.as_str(), "TABLE_MIGRATION_REPLAN_REQUIRED");
    assert_eq!(
        engine
            .verify_table_migration(&plans[1], &mut Context::ordinary())
            .unwrap(),
        plans[1]
    );

    // The same request is still refused as a new plan.
    let request = Value::Object(
        ["id", "predecessor", "previous", "next", "options"]
            .into_iter()
            .map(|key| (Utf16::from(key), member(&plans[1], key).unwrap().clone()))
            .collect(),
    );
    let result = engine
        .compile_table_migration(&request, &mut Context::ordinary())
        .unwrap();
    assert_eq!(member(&result, "status"), Some(&Value::string_utf8("blocked")));
    let Some(Value::Array(diagnostics)) = member(&result, "diagnostics") else {
        panic!("diagnostics")
    };
    let Some(Value::String(message)) = member(&diagnostics[0], "message") else {
        panic!("message")
    };
    assert!(message.to_utf8().unwrap().contains("row policy SQL names \"owner\""));
}
