// SPDX-License-Identifier: MIT OR Apache-2.0
//! The native failure classifier of ADR-010 decision 4: `CONFLICT`, `DENIED`,
//! `PRECONDITION_FAILED`, `RETRY` and `NATIVE_FAILURE`. A refusal table maps a
//! violated constraint name to the code and message the declaration carries.
use serde_json::{Map, Value};

pub struct Classified {
    pub reason: &'static str,
    pub message: &'static str,
    pub retryable: bool,
}

/// A declared refusal: the code and message a constraint reports.
pub struct Refusal<'a> {
    pub code: &'a str,
    pub message: &'a str,
}

pub fn valid_sqlstate(sqlstate: &str) -> bool {
    sqlstate.len() == 5
        && sqlstate
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase())
}

pub fn classify(sqlstate: &str, refused: bool) -> Classified {
    match sqlstate {
        "23505" | "23503" => Classified {
            reason: "CONFLICT",
            message: "The write conflicts with existing rows",
            retryable: false,
        },
        "42501" => Classified {
            reason: "DENIED",
            message: "A row rule refused the principal",
            retryable: false,
        },
        "23514" if refused => Classified {
            reason: "PRECONDITION_FAILED",
            message: "A declared precondition failed",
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

/// Reads `{constraint: {code, message}}`; `None` when any entry is malformed.
pub fn parse_refusals(table: &Value) -> Option<Vec<(&str, Refusal<'_>)>> {
    table
        .as_object()?
        .iter()
        .map(|(name, entry)| {
            let code = entry.get("code")?.as_str()?;
            let message = entry.get("message")?.as_str()?;
            (!code.is_empty()).then_some((name.as_str(), Refusal { code, message }))
        })
        .collect()
}

pub fn to_json(
    sqlstate: &str,
    path: Option<&str>,
    refusal: Option<&Refusal<'_>>,
) -> Value {
    let classified = classify(sqlstate, refusal.is_some());
    let overridable = matches!(classified.reason, "CONFLICT" | "PRECONDITION_FAILED");
    let refusal = refusal.filter(|_| overridable);
    let mut map = Map::new();
    map.insert("reason".into(), classified.reason.into());
    map.insert(
        "code".into(),
        refusal.map_or(classified.reason, |found| found.code).into(),
    );
    map.insert(
        "message".into(),
        refusal
            .map_or(classified.message, |found| found.message)
            .into(),
    );
    map.insert("retryable".into(), classified.retryable.into());
    map.insert("sqlstate".into(), sqlstate.into());
    if let (Some(path), "DENIED") = (path, classified.reason) {
        map.insert("path".into(), path.into());
    }
    Value::Object(map)
}
