// SPDX-License-Identifier: MIT OR Apache-2.0
//! The native failure classifier of ADR-010 decision 4, read subset: `DENIED`,
//! `RETRY` and `NATIVE_FAILURE`. Declared constraints and the write names
//! `CONFLICT` and `PRECONDITION_FAILED` belong to the writes phase; until then
//! their SQLSTATEs classify as `NATIVE_FAILURE`.
use serde_json::{Map, Value};

pub struct Classified {
    pub reason: &'static str,
    pub message: &'static str,
    pub retryable: bool,
}

pub fn valid_sqlstate(sqlstate: &str) -> bool {
    sqlstate.len() == 5
        && sqlstate
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase())
}

pub fn classify(sqlstate: &str) -> Classified {
    match sqlstate {
        "42501" => Classified {
            reason: "DENIED",
            message: "A row rule refused the principal",
            retryable: false,
        },
        "40001" | "40P01" => Classified {
            reason: "RETRY",
            message: "Not committed; safe for the host to retry",
            retryable: true,
        },
        _ => Classified {
            reason: "NATIVE_FAILURE",
            message: "An unclassified native failure",
            retryable: false,
        },
    }
}

pub fn to_json(sqlstate: &str, path: Option<&str>) -> Value {
    let classified = classify(sqlstate);
    let mut map = Map::new();
    map.insert("reason".into(), classified.reason.into());
    map.insert("code".into(), classified.reason.into());
    map.insert("message".into(), classified.message.into());
    map.insert("retryable".into(), classified.retryable.into());
    map.insert("sqlstate".into(), sqlstate.into());
    if let (Some(path), "DENIED") = (path, classified.reason) {
        map.insert("path".into(), path.into());
    }
    Value::Object(map)
}
