// SPDX-License-Identifier: MIT OR Apache-2.0
//! Conformance of the workflow decision wire layer over the shared vectors in
//! crates/umf-core/tests/fixtures/workflow/decisions.json. The Python and TypeScript
//! suites run the same file against their bindings and must see identical results.
//!
//! Cases may carry a hand-derived `expect`. Set UMF_BLESS_WORKFLOW_VECTORS=1 to fill the
//! success cases that have none from the current Rust behavior (review the diff before
//! committing); a case that already has an expectation is still asserted, never rewritten.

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
        "registerWorkflowWait" => wire::register_wait(source, profile, request),
        "assessWorkflowEvidence" => wire::assess_evidence(source, profile, request),
        "prepareWorkflowIntervention" => wire::prepare_intervention(source, profile, request),
        "compareWorkflowIntervention" => wire::compare_intervention(source, profile, request),
        "checkWorkflowEffectOutcome" => wire::effect_outcome(source, profile, request),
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
    let sources = vectors["sources"].clone();
    let mut failures = Vec::new();
    for case in vectors["cases"].as_array_mut().unwrap() {
        let name = case["name"].as_str().unwrap().to_owned();
        let entry = &sources[case["source"].as_str().unwrap()];
        let source = fs::read(fixtures().join(entry["file"].as_str().unwrap())).unwrap();
        let profile = entry["profile"].as_str().unwrap();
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
            if result["ok"] != json!(false) || findings(&result) != expected {
                failures.push(format!("{name}: expected {expected:?}, got {result}"));
            }
            if let Some(messages) = case.get("expectMessage") {
                let parts: Option<Vec<&str>> = messages
                    .as_array()
                    .and_then(|rows| rows.iter().map(Value::as_str).collect());
                match parts {
                    Some(parts) if parts.len() == expected.len() => {
                        let got = result["findings"].as_array().cloned().unwrap_or_default();
                        for (part, finding) in parts.iter().zip(&got) {
                            if !finding["message"].as_str().unwrap_or_default().contains(part) {
                                failures.push(format!(
                                    "{name}: expected a message containing {part:?}, got {result}"
                                ));
                            }
                        }
                    }
                    _ => failures.push(format!(
                        "{name}: expectMessage must be one string per expectError finding ({})",
                        expected.len()
                    )),
                }
            }
        } else if case.get("expectMessage").is_some() {
            failures.push(format!("{name}: expectMessage needs expectError"));
        } else if bless && case.get("expect").is_none() {
            assert_eq!(result["ok"], json!(true), "{name}: {result}");
            case["expect"] = result;
        } else if result != case["expect"] {
            failures.push(format!("{name}: expected {}, got {result}", case["expect"]));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    if bless {
        fs::write(
            &path,
            serde_json::to_string_pretty(&vectors).unwrap() + "\n",
        )
        .unwrap();
    }
}

#[test]
fn oversized_and_empty_requests_are_findings_not_crashes() {
    let source = fs::read(fixtures().join("reply.json")).unwrap();
    let profile = "umf.workflow.correlated/1";
    let huge = format!("{{\"event\": \"{}\"}}", "x".repeat(wire_limit() + 1));
    let result = call("prepareWorkflowSuppression", &source, profile, &huge);
    assert_eq!(findings(&result), vec![("LIMIT".into(), String::new())]);
    // An empty request is `{}`: the run-state function reads none, others name the member.
    let empty = call("initialWorkflowRunState", &source, profile, "");
    assert_eq!(empty["value"]["runState"], json!({}));
    let missing = call("prepareWorkflowSuppression", &source, profile, "");
    assert_eq!(
        findings(&missing),
        vec![("REQUEST".into(), "/event".into())]
    );
}

fn wire_limit() -> usize {
    wire::MAX_REQUEST_BYTES
}
