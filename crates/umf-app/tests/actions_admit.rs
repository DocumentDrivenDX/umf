// SPDX-License-Identifier: MIT OR Apache-2.0
//! The lowered and the bound `tx/2` actions of the action corpus pass the core's `admit`, so
//! lowering, binding and admission agree on one shape.
use serde_json::{json, Value};

fn admitted(action: &Value) {
    let result = umf_core::tx2::admit::admit(&json!({
        "action": action,
        "capabilities": {
            "isolation": "serializable",
            "evaluation": "in-database",
            "predicate_protection": "matched_rows",
            "profiles": ["umf.actions.tx/2", "umf.actions.sets/1", "umf.actions.insert/1"],
        },
    }));
    assert!(
        result.get("admitted").is_some(),
        "{}: {result}",
        action["id"]
    );
}

fn corpus(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn every_lowered_action_is_admitted() {
    let corpus = corpus(include_str!(
        "../../../fixtures/app/lower/actions.cases.json"
    ));
    let mut count = 0;
    for case in corpus["cases"].as_array().unwrap() {
        for action in case["expect"]["result"]["actions"]
            .as_array()
            .into_iter()
            .flatten()
        {
            admitted(&action["tx2"]);
            count += 1;
        }
    }
    assert!(count >= 2);
}

#[test]
fn every_bound_action_is_admitted() {
    let corpus = corpus(include_str!(
        "../../../fixtures/app/bind/actions.cases.json"
    ));
    let mut count = 0;
    let mut omitting = 0;
    for case in corpus["cases"].as_array().unwrap() {
        let result = &case["expect"]["result"];
        if result["ok"] == true {
            admitted(&result["action"]);
            count += 1;
            omitting += usize::from(!result["omitted"].as_array().unwrap().is_empty());
        }
    }
    assert!(count >= 2);
    assert!(
        omitting >= 1,
        "a bound action with an omitted set is admitted"
    );
}
