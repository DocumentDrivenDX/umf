// SPDX-License-Identifier: MIT OR Apache-2.0
//! The one fixture comparison, reached through the shared request dispatch as
//! `fixtures/compare`. Every generic loop and the database harness call it.
use umf_core::{Context, EngineError, Utf16, Value};

use crate::{decode, encode, fail, field};

pub const COMPARE_OPERATION: &str = "fixtures/compare";

fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => text.to_utf8().ok(),
        _ => None,
    }
}

fn object(members: Vec<(&str, Value)>) -> Value {
    Value::Object(
        members
            .into_iter()
            .map(|(name, value)| (Utf16::from(name), value))
            .collect(),
    )
}

fn pointer(base: &str, segment: &str) -> String {
    format!("{base}/{}", segment.replace('~', "~0").replace('/', "~1"))
}

fn lossy(key: &Utf16) -> String {
    String::from_utf16_lossy(key.units())
}

fn difference(path: &str, expected: Option<&Value>, observed: Option<&Value>) -> Value {
    let absent = || Value::string_utf8("<absent>");
    object(vec![
        ("path", Value::string_utf8(path)),
        ("expected", expected.cloned().unwrap_or_else(absent)),
        ("observed", observed.cloned().unwrap_or_else(absent)),
    ])
}
fn diff(path: &str, expected: &Value, observed: &Value, out: &mut Vec<Value>) {
    match (expected, observed) {
        (Value::Object(want), Value::Object(have)) => {
            for (key, value) in want {
                let child = pointer(path, &lossy(key));
                match have.iter().find(|(other, _)| other == key) {
                    Some((_, found)) => diff(&child, value, found, out),
                    None => out.push(difference(&child, Some(value), None)),
                }
            }
            for (key, value) in have {
                if !want.iter().any(|(other, _)| other == key) {
                    out.push(difference(&pointer(path, &lossy(key)), None, Some(value)));
                }
            }
        }
        (Value::Array(want), Value::Array(have)) => {
            for (index, value) in want.iter().enumerate() {
                let child = pointer(path, &index.to_string());
                match have.get(index) {
                    Some(found) => diff(&child, value, found, out),
                    None => out.push(difference(&child, Some(value), None)),
                }
            }
            for (index, value) in have.iter().enumerate().skip(want.len()) {
                out.push(difference(
                    &pointer(path, &index.to_string()),
                    None,
                    Some(value),
                ));
            }
        }
        _ if expected == observed => {}
        _ => out.push(difference(path, Some(expected), Some(observed))),
    }
}

fn equal(expected: &Value, observed: &Value) -> bool {
    let mut out = Vec::new();
    diff("", expected, observed, &mut out);
    out.is_empty()
}
enum Outcome {
    Result(Value),
    Error(String),
}

fn read_outcome(observed: &Value, ctx: &mut Context<'_>) -> Result<Outcome, EngineError> {
    let envelope = text(observed)
        .and_then(|source| serde_json::from_str::<serde_json::Value>(&source).ok())
        .filter(|value| value["profile"] == "umf.core-wire/1")
        .ok_or_else(|| {
            fail(
                "FIXTURE_OBSERVED",
                "An operation case observes the response envelope text",
            )
        })?;
    match envelope["status"].as_str() {
        Some("ok") => {
            let wire = envelope["wire"]
                .as_str()
                .ok_or_else(|| fail("FIXTURE_OBSERVED", "The response envelope carries no wire"))?;
            Ok(Outcome::Result(decode(wire, ctx)?))
        }
        Some("error") => Ok(Outcome::Error(
            envelope["code"].as_str().unwrap_or_default().to_owned(),
        )),
        _ => Err(fail(
            "FIXTURE_OBSERVED",
            "The response envelope has no status",
        )),
    }
}

fn expected_codes(expect: &Value) -> Result<Vec<String>, EngineError> {
    let Some(Value::Array(codes)) = field(expect, "codes") else {
        return Err(fail("FIXTURE_CASE", "expect.codes must be an array"));
    };
    codes
        .iter()
        .map(|code| text(code).ok_or_else(|| fail("FIXTURE_CASE", "A code must be a string")))
        .collect()
}
fn observed_codes(outcome: &Outcome) -> Vec<String> {
    match outcome {
        Outcome::Error(code) => vec![code.clone()],
        Outcome::Result(result) => match field(result, "diagnostics") {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(|item| field(item, "code").and_then(text))
                .collect(),
            _ => Vec::new(),
        },
    }
}

fn strings(values: &[String]) -> Value {
    Value::Array(values.iter().map(Value::string_utf8).collect())
}

fn compare_operation(
    expect: &Value,
    observed: &Value,
    ctx: &mut Context<'_>,
) -> Result<Vec<Value>, EngineError> {
    let outcome = read_outcome(observed, ctx)?;
    let mut out = Vec::new();
    match (field(expect, "result"), field(expect, "codes")) {
        (Some(want), None) => match &outcome {
            Outcome::Result(have) => diff("/result", want, have, &mut out),
            Outcome::Error(code) => out.push(difference(
                "/result",
                Some(want),
                Some(&object(vec![("error", Value::string_utf8(code))])),
            )),
        },
        (None, Some(_)) => {
            let want = expected_codes(expect)?;
            let have = observed_codes(&outcome);
            if want != have {
                out.push(difference(
                    "/codes",
                    Some(&strings(&want)),
                    Some(&strings(&have)),
                ));
            }
        }
        _ => {
            return Err(fail(
                "FIXTURE_CASE",
                "An operation case expects exactly one of result or codes",
            ));
        }
    }
    Ok(out)
}

fn compare_database(expect: &Value, observed: &Value) -> Result<Vec<Value>, EngineError> {
    let mut out = Vec::new();
    match (field(expect, "rows"), field(expect, "failure")) {
        (Some(want), None) => {
            let Some(have) = field(observed, "rows") else {
                let failure = field(observed, "failure");
                out.push(difference("/rows", Some(want), failure));
                return Ok(out);
            };
            let unordered = matches!(field(expect, "unordered"), Some(Value::Bool(true)));
            match (want, have) {
                (Value::Array(want_rows), Value::Array(have_rows)) if unordered => {
                    let mut pool: Vec<&Value> = have_rows.iter().collect();
                    let matched = want_rows.len() == have_rows.len()
                        && want_rows.iter().all(|row| {
                            pool.iter()
                                .position(|other| equal(row, other))
                                .map(|index| pool.swap_remove(index))
                                .is_some()
                        });
                    if !matched {
                        out.push(difference("/rows", Some(want), Some(have)));
                    }
                }
                _ => diff("/rows", want, have, &mut out),
            }
        }
        (None, Some(Value::Object(want))) => {
            let Some(have) = field(observed, "failure") else {
                out.push(difference(
                    "/failure",
                    field(expect, "failure"),
                    field(observed, "rows"),
                ));
                return Ok(out);
            };
            for (key, value) in want {
                let name = lossy(key);
                let found = field(have, &name);
                if found != Some(value) {
                    out.push(difference(&pointer("/failure", &name), Some(value), found));
                }
            }
        }
        _ => {
            return Err(fail(
                "FIXTURE_CASE",
                "A database case expects exactly one of rows or failure",
            ));
        }
    }
    Ok(out)
}

fn compare(request: &Value, ctx: &mut Context<'_>) -> Result<Value, EngineError> {
    let case = field(request, "case").ok_or_else(|| fail("REQUEST", "case is required"))?;
    let observed =
        field(request, "observed").ok_or_else(|| fail("REQUEST", "observed is required"))?;
    let expect = field(case, "expect")
        .filter(|value| matches!(value, Value::Object(_)))
        .ok_or_else(|| fail("FIXTURE_CASE", "A case carries an expect object"))?;
    let differences = match field(case, "kind").and_then(text).as_deref() {
        Some("operation") => compare_operation(expect, observed, ctx)?,
        Some("database") => compare_database(expect, observed)?,
        _ => {
            return Err(fail("FIXTURE_CASE", "A case kind is operation or database"));
        }
    };
    Ok(object(vec![
        ("pass", Value::Bool(differences.is_empty())),
        ("differences", Value::Array(differences)),
    ]))
}

pub(crate) fn execute(request: &Value, ctx: &mut Context<'_>) -> Result<String, EngineError> {
    let result = compare(request, ctx)?;
    encode(&result, ctx)
}
