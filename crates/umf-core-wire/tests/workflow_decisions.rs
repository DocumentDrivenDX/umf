// SPDX-License-Identifier: MIT OR Apache-2.0
//! Conformance of the workflow decision wire layer over the shared vectors in
//! crates/umf-core/tests/fixtures/workflow/decisions.json. The Python and TypeScript
//! suites run the same file against their bindings and must see identical results.
//!
//! Set UMF_BLESS_WORKFLOW_VECTORS=1 to rewrite the expected results of the success
//! cases from the current Rust behavior (review the diff before committing).

use std::{fs, path::PathBuf};

use serde_json::{json, Value};
use umf_core_wire::workflow_binding as wire;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../umf-core/tests/fixtures/workflow")
}

fn call(function: &str, source: &[u8], profile: &str, request: &str) -> Value {
    let text = match function {
        "compileWorkflow" => wire::compile(source, profile),
        "admitWorkflow" => wire::admit(source, profile, request),
        "initialWorkflowRunState" => wire::initial_run_state(source, profile, request),
        "snapshotWorkflowRunState" => wire::snapshot_with_run_state(source, profile, request),
        "matchWorkflowGuard" => wire::matching_guard(source, profile, request),
        "selectWorkflowBranch" => wire::branch_destination(source, profile, request),
        "prepareWorkflowSet" => wire::prepare_set(source, profile, request),
        "prepareWorkflowEffect" => wire::prepare_effect(source, profile, request),
        "compareWorkflowEffect" => wire::compare_effect(source, profile, request),
        "observeWorkflowEffect" => wire::observe_effect(source, profile, request),
        "resolveWorkflowWait" => wire::resolve_wait(source, profile, request),
        "prepareWorkflowSuppression" => wire::suppression_write(source, profile, request),
        "assessWorkflowEvidence" => wire::assess_evidence(source, profile, request),
        other => panic!("unknown function {other}"),
    };
    serde_json::from_str(&text).expect("the wire layer returns JSON")
}

fn findings(result: &Value) -> Vec<(String, String)> {
    result["findings"]
        .as_array()
        .expect("failure carries findings")
        .iter()
        .map(|finding| {
            (
                finding["code"].as_str().unwrap().to_owned(),
                finding["path"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn shared_decision_vectors_hold_in_rust() {
    let path = fixtures().join("decisions.json");
    let mut vectors: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let bless = std::env::var_os("UMF_BLESS_WORKFLOW_VECTORS").is_some();
    let profile = vectors["profile"].as_str().unwrap().to_owned();
    let sources = vectors["sources"].clone();
    for case in vectors["cases"].as_array_mut().unwrap() {
        let name = case["name"].as_str().unwrap().to_owned();
        let file = sources[case["source"].as_str().unwrap()].as_str().unwrap();
        let source = fs::read(fixtures().join(file)).unwrap();
        let request = case.get("request").map_or(String::new(), Value::to_string);
        let result = call(
            case["function"].as_str().unwrap(),
            &source,
            &profile,
            &request,
        );
        if let Some(expected) = case.get("expectError") {
            let expected: Vec<(String, String)> = expected
                .as_array()
                .unwrap()
                .iter()
                .map(|row| {
                    (
                        row["code"].as_str().unwrap().to_owned(),
                        row["path"].as_str().unwrap().to_owned(),
                    )
                })
                .collect();
            assert_eq!(result["ok"], json!(false), "{name}: {result}");
            assert_eq!(findings(&result), expected, "{name}");
        } else if bless {
            assert_eq!(result["ok"], json!(true), "{name}: {result}");
            case["expect"] = result;
        } else {
            assert_eq!(result["ok"], json!(true), "{name}: {result}");
            assert_eq!(&result, &case["expect"], "{name}");
        }
    }
    if bless {
        fs::write(
            &path,
            serde_json::to_string_pretty(&vectors).unwrap() + "\n",
        )
        .unwrap();
    }
}
