// SPDX-License-Identifier: MIT OR Apache-2.0
//! Runs the JSON face's edge-case file, which the Go interface also runs.
use std::path::Path;

use umf_core_wire::json_face::execute_json;

#[test]
fn every_edge_case_gets_its_pinned_envelope() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/json-face/edge-cases.json");
    let document: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let cases = document["cases"].as_array().unwrap();
    assert!(!cases.is_empty());
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let (_, text) = execute_json(case["request"].as_str().unwrap());
        if let Some(envelope) = case["envelope"].as_str() {
            assert_eq!(text, envelope, "{id}");
            continue;
        }
        let got: serde_json::Value = serde_json::from_str(&text).unwrap();
        if case["status"] == "ok" {
            assert_eq!(got["status"], "ok", "{id}: {text}");
            continue;
        }
        assert_eq!(got["status"], "error", "{id}: {text}");
        assert_eq!(got["code"], case["code"], "{id}: {text}");
        if let Some(path) = case["path"].as_str() {
            assert_eq!(got["path"], path, "{id}: {text}");
        }
    }
}
