// SPDX-License-Identifier: MIT OR Apache-2.0
//! Thin wire form of ADR-010 decision 4's native failure classifier: SQLSTATE,
//! constraint name and refusal table in, one named failure out. Refusals are
//! `diagnostics` entries with a code and a path, not transport errors.
use serde_json::Value as Json;
use umf_core::{read_sets::Diag, Context, EngineError, Value};

use crate::read_sets_binding::{diagnostics, from_json, result, to_json};
use crate::{encode, fail};

pub const OPERATIONS: &[&str] = &["failures/classify"];

fn invalid(path: &str, message: &str) -> Json {
    diagnostics(&[Diag::new("INVALID", path, message)])
}

fn classify(request: &Json) -> Json {
    let sqlstate = request
        .get("sqlstate")
        .and_then(Json::as_str)
        .unwrap_or_default();
    if !umf_core::native_failure::valid_sqlstate(sqlstate) {
        return invalid(
            "/sqlstate",
            "A SQLSTATE is five digits or uppercase letters",
        );
    }
    let constraint = match request.get("constraint") {
        None | Some(Json::Null) => None,
        Some(Json::String(name)) => Some(name.as_str()),
        Some(_) => return invalid("/constraint", "A constraint name is a string"),
    };
    let refusals = match request.get("refusals") {
        None | Some(Json::Null) => Vec::new(),
        Some(table) => match umf_core::native_failure::parse_refusals(table) {
            Some(parsed) => parsed,
            None => {
                return invalid(
                    "/refusals",
                    "Each refusal is a constraint name with a lowercase code and a message of 1 to 512 characters",
                )
            }
        },
    };
    let refusal = constraint.and_then(|name| refusals.iter().find(|r| r.constraint == name));
    let path = request
        .get("table")
        .and_then(Json::as_str)
        .and_then(|table| request.get("tableMap")?.get(table)?.as_str());
    result(
        "failure",
        umf_core::native_failure::to_json(sqlstate, path, refusal),
    )
}

pub(crate) fn execute(
    operation: &str,
    request: &Value,
    ctx: &mut Context<'_>,
) -> Result<String, EngineError> {
    if operation != "failures/classify" {
        return Err(fail("REQUEST", "Unknown failure operation"));
    }
    let output = classify(&to_json(request)?);
    let value = from_json(&output, ctx)?;
    encode(&value, ctx)
}
