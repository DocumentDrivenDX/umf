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
    Error { code: String, path: String },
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
        Some("error") => {
            let units: Vec<u16> = envelope["pathUnits"]
                .as_array()
                .map(|units| {
                    units
                        .iter()
                        .filter_map(|unit| unit.as_u64().map(|unit| unit as u16))
                        .collect()
                })
                .unwrap_or_default();
            Ok(Outcome::Error {
                code: envelope["code"].as_str().unwrap_or_default().to_owned(),
                path: String::from_utf16_lossy(&units),
            })
        }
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

fn at_pointer<'a>(value: &'a Value, pointer: &str) -> Option<&'a Value> {
    pointer
        .split('/')
        .skip(1)
        .try_fold(value, |value, segment| {
            let segment = segment.replace("~1", "/").replace("~0", "~");
            match value {
                Value::Array(items) => items.get(segment.parse::<usize>().ok()?),
                _ => field(value, &segment),
            }
        })
}

fn observed_diagnostics(outcome: &Outcome, at: &str) -> Vec<Value> {
    match outcome {
        Outcome::Error { code, path } => vec![object(vec![
            ("code", Value::string_utf8(code)),
            ("path", Value::string_utf8(path)),
        ])],
        Outcome::Result(result) => match at_pointer(result, at) {
            Some(Value::Array(items)) => items.clone(),
            _ => Vec::new(),
        },
    }
}

fn observed_codes(outcome: &Outcome, at: &str) -> Vec<String> {
    observed_diagnostics(outcome, at)
        .iter()
        .filter_map(|item| field(item, "code").and_then(text))
        .collect()
}

fn strings(values: &[String]) -> Value {
    Value::Array(values.iter().map(Value::string_utf8).collect())
}

fn compare_diagnostics(
    want: &[Value],
    outcome: &Outcome,
    at: &str,
    out: &mut Vec<Value>,
) -> Result<(), EngineError> {
    let have = observed_diagnostics(outcome, at);
    if want.len() != have.len() {
        out.push(difference(
            "/diagnostics",
            Some(&Value::Array(want.to_vec())),
            Some(&Value::Array(have)),
        ));
        return Ok(());
    }
    for (index, (want, have)) in want.iter().zip(&have).enumerate() {
        let Value::Object(members) = want else {
            return Err(fail("FIXTURE_CASE", "A diagnostic must be an object"));
        };
        for (key, value) in members {
            let name = lossy(key);
            let found = field(have, &name);
            if found != Some(value) {
                let path = pointer(&pointer("/diagnostics", &index.to_string()), &name);
                out.push(difference(&path, Some(value), found));
            }
        }
    }
    Ok(())
}

fn compare_operation(
    expect: &Value,
    observed: &Value,
    ctx: &mut Context<'_>,
) -> Result<Vec<Value>, EngineError> {
    let outcome = read_outcome(observed, ctx)?;
    let mut out = Vec::new();
    let at = match field(expect, "at") {
        None => "/diagnostics".to_owned(),
        Some(value) => text(value)
            .filter(|at| at.is_empty() || at.starts_with('/'))
            .ok_or_else(|| fail("FIXTURE_CASE", "expect.at must be a JSON pointer string"))?,
    };
    let modes = ["result", "codes", "diagnostics"]
        .iter()
        .filter(|name| field(expect, name).is_some())
        .count();
    if modes != 1 {
        return Err(fail(
            "FIXTURE_CASE",
            "An operation case expects exactly one of result, codes or diagnostics",
        ));
    }
    if let Some(want) = field(expect, "result") {
        match &outcome {
            Outcome::Result(have) => diff("/result", want, have, &mut out),
            Outcome::Error { code, .. } => out.push(difference(
                "/result",
                Some(want),
                Some(&object(vec![("error", Value::string_utf8(code))])),
            )),
        }
    } else if let Some(want) = field(expect, "diagnostics") {
        let Value::Array(want) = want else {
            return Err(fail("FIXTURE_CASE", "expect.diagnostics must be an array"));
        };
        compare_diagnostics(want, &outcome, &at, &mut out)?;
    } else {
        let want = expected_codes(expect)?;
        let have = observed_codes(&outcome, &at);
        if want != have {
            out.push(difference(
                "/codes",
                Some(&strings(&want)),
                Some(&strings(&have)),
            ));
        }
    }
    Ok(out)
}

fn compare_rows(
    prefix: &str,
    expect: &Value,
    observed: &Value,
    out: &mut Vec<Value>,
) -> Result<(), EngineError> {
    let path = format!("{prefix}/rows");
    let want = field(expect, "rows").ok_or_else(|| fail("FIXTURE_CASE", "rows is required"))?;
    let Some(have) = field(observed, "rows") else {
        out.push(difference(&path, Some(want), field(observed, "failure")));
        return Ok(());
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
                out.push(difference(&path, Some(want), Some(have)));
            }
        }
        _ => diff(&path, want, have, out),
    }
    Ok(())
}

fn compare_failure(prefix: &str, expect: &Value, observed: &Value, out: &mut Vec<Value>) {
    let path = format!("{prefix}/failure");
    let (Some(Value::Object(want)), Some(have)) =
        (field(expect, "failure"), field(observed, "failure"))
    else {
        out.push(difference(
            &path,
            field(expect, "failure"),
            field(observed, "rows"),
        ));
        return;
    };
    for (key, value) in want {
        let name = lossy(key);
        let found = field(have, &name);
        if found != Some(value) {
            out.push(difference(&pointer(&path, &name), Some(value), found));
        }
    }
}

fn compare_single_result(prefix: &str, expect: &Value, observed: &Value, out: &mut Vec<Value>) {
    let path = format!("{prefix}/result");
    let want = field(expect, "result");
    let cell = match field(observed, "rows") {
        Some(Value::Array(rows)) => match rows.as_slice() {
            [Value::Object(row)] if row.len() == 1 => Some(&row[0].1),
            _ => None,
        },
        _ => None,
    };
    match (want, cell) {
        (Some(want), Some(have)) => diff(&path, want, have, out),
        _ => out.push(difference(
            &path,
            want,
            field(observed, "rows").or_else(|| field(observed, "failure")),
        )),
    }
}

fn compare_outcome(
    prefix: &str,
    expect: &Value,
    observed: &Value,
    out: &mut Vec<Value>,
) -> Result<(), EngineError> {
    let modes = ["rows", "failure", "result"]
        .iter()
        .filter(|name| field(expect, name).is_some())
        .count();
    if modes != 1 {
        return Err(fail(
            "FIXTURE_CASE",
            "An outcome expects exactly one of rows, failure or result",
        ));
    }
    if field(expect, "rows").is_some() {
        compare_rows(prefix, expect, observed, out)?;
    } else if field(expect, "failure").is_some() {
        compare_failure(prefix, expect, observed, out);
    } else {
        compare_single_result(prefix, expect, observed, out);
    }
    Ok(())
}

fn compare_database(expect: &Value, observed: &Value) -> Result<Vec<Value>, EngineError> {
    let mut out = Vec::new();
    let final_outcome = ["rows", "failure", "result"]
        .iter()
        .any(|name| field(expect, name).is_some());
    let steps = field(expect, "steps");
    let log = field(expect, "log");
    if !final_outcome && steps.is_none() && log.is_none() {
        return Err(fail(
            "FIXTURE_CASE",
            "A database case expects rows, failure, result, steps or log",
        ));
    }
    if final_outcome {
        compare_outcome("", expect, observed, &mut out)?;
    }
    if let Some(steps) = steps {
        let Value::Object(steps) = steps else {
            return Err(fail("FIXTURE_CASE", "expect.steps must be an object"));
        };
        let seen = field(observed, "steps");
        for (key, want) in steps {
            let name = lossy(key);
            let prefix = pointer("/steps", &name);
            match seen.and_then(|seen| field(seen, &name)) {
                Some(have) => compare_outcome(&prefix, want, have, &mut out)?,
                None => out.push(difference(&prefix, Some(want), None)),
            }
        }
    }
    if let Some(want) = log {
        let empty = Value::Array(Vec::new());
        diff(
            "/log",
            want,
            field(observed, "log").unwrap_or(&empty),
            &mut out,
        );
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
