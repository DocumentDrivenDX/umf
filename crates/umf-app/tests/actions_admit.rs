// SPDX-License-Identifier: MIT OR Apache-2.0
//! The lowered `tx/2` actions of the action corpus pass the core's `admit_action_tx2`, so lowering
//! and admission agree on one shape.
use serde_json::{json, Value};

#[test]
fn every_lowered_action_is_admitted() {
    let corpus: Value = serde_json::from_str(include_str!(
        "../../../fixtures/app/lower/actions.cases.json"
    ))
    .unwrap();
    let mut admitted = 0;
    for case in corpus["cases"].as_array().unwrap() {
        for action in case["expect"]["result"]["actions"].as_array().into_iter().flatten() {
            let mut tx2 = action["tx2"].clone();
            tx2["profiles"] = tx2["profiles"].clone();
            let result = umf_core::tx2::admit::admit(&json!({
                "action": tx2,
                "capabilities": {
                    "isolation": "serializable",
                    "evaluation": "in-database",
                    "predicate_protection": "matched_rows",
                    "profiles": ["umf.actions.tx/2", "umf.actions.sets/1", "umf.actions.insert/1"],
                },
            }));
            assert!(result.get("admitted").is_some(), "{}: {result}", action["id"]);
            admitted += 1;
        }
    }
    assert!(admitted >= 2);
}
