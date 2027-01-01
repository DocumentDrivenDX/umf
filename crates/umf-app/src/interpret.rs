// SPDX-License-Identifier: MIT OR Apache-2.0
//! `app.interpret` (CONTRACT-092 "Actions", "Outcome"): the `tx/2` outcome of a bound call as an
//! app outcome. The outcome is the one `actions/tx2/interpret` returns, with the core's classified
//! native failure inside it; no native text reaches the result.
use serde_json::{json, Map, Value as Json};

use crate::{diagnostics, invalid, Diag};

fn failure(code: &str, field: Option<&str>) -> Json {
    let mut map = Map::new();
    map.insert("ok".into(), false.into());
    map.insert("code".into(), code.into());
    if let Some(field) = field {
        map.insert("field".into(), field.into());
    }
    Json::Object(map)
}

fn committed(action: &Json, inputs: &Json, omitted: &[&str], outcome: &Json) -> Json {
    let mut created: Option<Json> = None;
    let mut changed = Vec::new();
    for effect in action["tx2"]["effects"].as_array().into_iter().flatten() {
        let id = effect["id"].as_str().unwrap_or_default();
        if id.starts_with("found-") || id.starts_with("pre-") || omitted.contains(&id) {
            continue;
        }
        let record = effect["record"].clone();
        if effect["kind"] == "insert" {
            let statuses = outcome["results"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|entry| entry["effect"] == id)
                .and_then(|entry| entry["statuses"].as_array());
            for status in statuses.into_iter().flatten() {
                if created.is_none() && status["status"] == "inserted" {
                    created = Some(status["key"].clone());
                }
                changed.push(json!({"record": record, "key": status["key"]}));
            }
        } else if let Some(input) = effect["key"]["input"].as_str() {
            changed.push(json!({"record": record, "key": inputs[input]}));
        }
    }
    let mut map = Map::new();
    map.insert("ok".into(), true.into());
    if let Some(created) = created {
        map.insert("created".into(), created);
    }
    map.insert("changed".into(), Json::Array(changed));
    Json::Object(map)
}

fn run(request: &Json) -> Result<Json, Vec<Diag>> {
    let document = request
        .get("document")
        .filter(|document| document.is_object())
        .ok_or_else(|| invalid("/document", "A document is an object"))?;
    let id = request
        .get("action")
        .and_then(Json::as_str)
        .ok_or_else(|| invalid("/action", "An action id is a string"))?;
    let outcome = request
        .get("outcome")
        .filter(|outcome| outcome.is_object())
        .ok_or_else(|| invalid("/outcome", "An outcome is the tx/2 outcome object"))?;
    let lowered = crate::lower(&json!({"document": document}));
    let action = lowered["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|action| action["id"] == id)
        .ok_or_else(|| invalid("/action", "The document has no such lowered action"))?;
    match outcome["status"].as_str() {
        Some("committed") => {
            let inputs = request.get("inputs").cloned().unwrap_or(Json::Null);
            let omitted: Vec<&str> = request["omitted"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Json::as_str)
                .collect();
            Ok(committed(action, &inputs, &omitted, outcome))
        }
        Some("rejected") => {
            let code = outcome["code"].as_str().unwrap_or_default();
            if code == "expect_unmet" {
                let declared = &action["failures"][outcome["effect"].as_str().unwrap_or_default()];
                return Ok(match declared["code"].as_str() {
                    Some(declared_code) => failure(declared_code, declared["field"].as_str()),
                    None => failure(code, None),
                });
            }
            Ok(failure(code, None))
        }
        Some("denied") => Ok(failure("FORBIDDEN", None)),
        Some("failed") => Ok(failure("NATIVE_FAILURE", None)),
        Some("retry") => Err(invalid(
            "/outcome/status",
            "RETRY is not an app outcome; retrying is the host's choice",
        )),
        _ => Err(invalid(
            "/outcome/status",
            "An outcome is committed, rejected, denied, retry or failed",
        )),
    }
}

pub fn interpret(request: &Json) -> Json {
    match run(request) {
        Ok(result) => result,
        Err(diags) => diagnostics(&diags),
    }
}
