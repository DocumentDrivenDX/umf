// SPDX-License-Identifier: MIT OR Apache-2.0
//! CONTRACT-911 replay decisions over a stored receipt record.
use serde_json::{Map, Value};

use super::{diagnostics, invalid, text, RECEIPT_PROFILE};
use crate::read_sets::Diag;

fn decision(name: &str, outcome: Option<&Value>) -> Value {
    let mut map = Map::new();
    map.insert("decision".into(), name.into());
    if let Some(outcome) = outcome {
        map.insert("outcome".into(), outcome.clone());
    }
    Value::Object(map)
}

/// A stored record is the only thing a host keeps: its profile, the two digests, the
/// `issued_at` and the terminal outcome.
fn check_record(record: &Value) -> Result<(), Diag> {
    let sound = text(record, "profile") == Some(RECEIPT_PROFILE)
        && ["scope_digest", "binding_digest", "issued_at"]
            .iter()
            .all(|name| text(record, name).is_some())
        && record
            .get("outcome")
            .and_then(|outcome| text(outcome, "status"))
            .is_some_and(|status| matches!(status, "committed" | "rejected"));
    if sound {
        Ok(())
    } else {
        Err(Diag::new(
            "INVALID",
            "/receipt",
            "A receipt is a umf.actions.tx2-receipt/1 record with digests, issued_at and a committed or rejected outcome",
        ))
    }
}

/// `actions/tx2/decideReceipt`: `{receipt: record | null, request: "invoke" | "lookup",
/// binding_digest?, issued_at}` to `{decision: "execute" | "replay" | "invocation_conflict" |
/// "not_found", outcome?}`. An invoke compares the binding digest; a lookup carries no inputs,
/// so it compares `issued_at`. A lookup never yields `execute`.
pub fn decide(request: &Value) -> Value {
    let Some(kind) = text(request, "request").filter(|kind| matches!(*kind, "invoke" | "lookup"))
    else {
        return invalid("/request", "request is invoke or lookup");
    };
    let Some(issued_at) = text(request, "issued_at") else {
        return invalid("/issued_at", "issued_at is required");
    };
    let binding = text(request, "binding_digest");
    if kind == "invoke" && binding.is_none() {
        return invalid("/binding_digest", "An invoke carries its binding digest");
    }
    let record = match request.get("receipt") {
        None | Some(Value::Null) => {
            return decision(
                if kind == "invoke" {
                    "execute"
                } else {
                    "not_found"
                },
                None,
            )
        }
        Some(record) => record,
    };
    if let Err(diag) = check_record(record) {
        return diagnostics(&[diag]);
    }
    let same = if kind == "invoke" {
        text(record, "binding_digest") == binding
    } else {
        text(record, "issued_at") == Some(issued_at)
    };
    if same {
        decision("replay", record.get("outcome"))
    } else {
        decision("invocation_conflict", None)
    }
}
