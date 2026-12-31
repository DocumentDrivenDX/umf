// SPDX-License-Identifier: MIT OR Apache-2.0
//! The one fixture comparison, reached through the shared request dispatch as
//! `fixtures/compare`. Every generic loop and the database harness call it.
use umf_core::{Context, EngineError, Utf16, Value};

use crate::{decode, fail, field};

pub const COMPARE_OPERATION: &str = "fixtures/compare";
pub const BINARY64_OPERATION: &str = "fixtures/binary64";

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
    let source = text(observed).ok_or_else(|| {
        fail(
            "FIXTURE_OBSERVED",
            "An operation case observes the response envelope text",
        )
    })?;
    if let Ok(whole) = crate::json_face::read_value(&source) {
        let named = |name: &str| field(&whole, name).and_then(text);
        if named("profile").as_deref() == Some(crate::json_face::JSON_PROFILE) {
            return match named("status").as_deref() {
                Some("ok") => field(&whole, "result")
                    .cloned()
                    .map(Outcome::Result)
                    .ok_or_else(|| fail("FIXTURE_OBSERVED", "The response envelope carries no result")),
                Some("error") => Ok(Outcome::Error {
                    code: named("code").unwrap_or_default(),
                    path: named("path").unwrap_or_default(),
                }),
                _ => Err(fail("FIXTURE_OBSERVED", "The response envelope has no status")),
            };
        }
    }
    let envelope = serde_json::from_str::<serde_json::Value>(&source)
        .ok()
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
    let at_given = field(expect, "at").is_some();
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
    if let (true, Outcome::Result(result)) = (at_given, &outcome) {
        if !matches!(at_pointer(result, &at), Some(Value::Array(_))) {
            out.push(difference(
                "/at",
                Some(&Value::string_utf8(&at)),
                Some(&Value::string_utf8("<no array there>")),
            ));
            return Ok(out);
        }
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

fn refuse_case(message: &str) -> EngineError {
    fail("FIXTURE_CASE", message)
}

fn only_members(value: &Value, allowed: &[&str], what: &str) -> Result<(), EngineError> {
    let Value::Object(members) = value else {
        return Err(refuse_case(&format!("{what} must be an object")));
    };
    for (key, _) in members {
        if !allowed.contains(&lossy(key).as_str()) {
            return Err(refuse_case(&format!(
                "{what} has an unknown member {}",
                lossy(key)
            )));
        }
    }
    Ok(())
}

fn string_list(value: Option<&Value>, what: &str) -> Result<(), EngineError> {
    match value {
        None => Ok(()),
        Some(Value::Array(items)) if items.iter().all(|item| text(item).is_some()) => Ok(()),
        _ => Err(refuse_case(&format!("{what} must be an array of strings"))),
    }
}

fn typed(value: Option<&Value>, what: &str, ok: fn(&Value) -> bool) -> Result<(), EngineError> {
    match value {
        Some(value) if !ok(value) => Err(refuse_case(&format!("{what} has the wrong type"))),
        _ => Ok(()),
    }
}

fn is_string(value: &Value) -> bool {
    matches!(value, Value::String(_))
}
fn is_bool(value: &Value) -> bool {
    matches!(value, Value::Bool(_))
}
fn is_object(value: &Value) -> bool {
    matches!(value, Value::Object(_))
}
fn is_array(value: &Value) -> bool {
    matches!(value, Value::Array(_))
}

fn check_statement(statement: &Value, nested: bool) -> Result<(), EngineError> {
    only_members(
        statement,
        &[
            "sql",
            "params",
            "role",
            "settings",
            "session",
            "observe",
            "logged",
            "commit",
            "lowered",
            "action",
            "concurrent",
        ],
        "A statement",
    )?;
    if let Some(group) = field(statement, "concurrent") {
        let Value::Array(members) = group else {
            return Err(refuse_case("concurrent must be an array of statements"));
        };
        let Value::Object(own) = statement else {
            unreachable!()
        };
        if nested || own.len() != 1 || members.is_empty() {
            return Err(refuse_case(
                "concurrent is the only member of a group and groups do not nest",
            ));
        }
        return members
            .iter()
            .try_for_each(|member| check_statement(member, true));
    }
    let kinds = ["sql", "lowered", "action"]
        .iter()
        .filter(|name| field(statement, name).is_some())
        .count();
    if kinds != 1 {
        return Err(refuse_case(
            "A statement has exactly one of sql, lowered or action",
        ));
    }
    typed(field(statement, "sql"), "sql", is_string)?;
    typed(field(statement, "params"), "params", is_array)?;
    typed(field(statement, "role"), "role", is_string)?;
    typed(field(statement, "session"), "session", is_string)?;
    typed(field(statement, "observe"), "observe", is_string)?;
    typed(field(statement, "logged"), "logged", is_bool)?;
    typed(field(statement, "commit"), "commit", is_bool)?;
    typed(field(statement, "action"), "action", is_object)?;
    if let Some(settings) = field(statement, "settings") {
        match settings {
            Value::Object(members) if members.iter().all(|(_, value)| is_string(value)) => {}
            _ => return Err(refuse_case("settings must be an object of strings")),
        }
    }
    if let Some(lowered) = field(statement, "lowered") {
        only_members(
            lowered,
            &["module", "readSet", "inputs", "continue"],
            "lowered",
        )?;
    }
    Ok(())
}

fn check_outcome_expect(expect: &Value, what: &str) -> Result<(), EngineError> {
    typed(field(expect, "rows"), "rows", is_array)?;
    typed(field(expect, "unordered"), "unordered", is_bool)?;
    if let Some(failure) = field(expect, "failure") {
        only_members(failure, &["sqlstate", "constraint", "message"], "failure")?;
    }
    Ok(())
}

fn check_case(case: &Value, kind: &str, expect: &Value) -> Result<(), EngineError> {
    only_members(
        case,
        &[
            "kind",
            "id",
            "operation",
            "input",
            "resources",
            "expect",
            "statements",
            "setup",
            "teardown",
            "targets",
            "install",
            "section",
            "change",
            "reference",
        ],
        "A case",
    )?;
    string_list(field(case, "targets"), "targets")?;
    string_list(field(case, "setup"), "setup")?;
    string_list(field(case, "teardown"), "teardown")?;
    typed(field(case, "operation"), "operation", is_string)?;
    typed(field(case, "input"), "input", is_object)?;
    typed(field(case, "install"), "install", is_object)?;
    if let Some(resources) = field(case, "resources") {
        match resources {
            Value::Object(members) if members.iter().all(|(_, value)| is_string(value)) => {}
            _ => return Err(refuse_case("resources must be an object of file paths")),
        }
    }
    if kind == "operation" {
        only_members(expect, &["result", "codes", "diagnostics", "at"], "expect")?;
        return Ok(());
    }
    typed(field(case, "statements"), "statements", is_array)?;
    if let Some(Value::Array(statements)) = field(case, "statements") {
        statements
            .iter()
            .try_for_each(|statement| check_statement(statement, false))?;
    }
    only_members(
        expect,
        &["rows", "failure", "result", "unordered", "steps", "log"],
        "expect",
    )?;
    check_outcome_expect(expect, "expect")?;
    string_list(field(expect, "log"), "log")?;
    if let Some(steps) = field(expect, "steps") {
        let Value::Object(steps) = steps else {
            return Err(refuse_case("expect.steps must be an object"));
        };
        steps.iter().try_for_each(|(_, step)| {
            only_members(
                step,
                &["rows", "failure", "result", "unordered"],
                "A step expectation",
            )?;
            check_outcome_expect(step, "A step expectation")
        })?;
    }
    Ok(())
}

fn check_observation(observed: &Value) -> Result<(), EngineError> {
    let refuse = |message: &str| fail("FIXTURE_OBSERVED", message);
    let outcome = |value: &Value, steps_allowed: bool| -> Result<(), EngineError> {
        let allowed: &[&str] = if steps_allowed {
            &["rows", "failure", "steps", "log"]
        } else {
            &["rows", "failure"]
        };
        only_members(value, allowed, "An observation")
            .map_err(|_| refuse("A database observation has unknown members"))?;
        let rows = matches!(field(value, "rows"), Some(Value::Array(_)));
        let failure = matches!(field(value, "failure"), Some(Value::Object(_)));
        if rows == failure {
            return Err(refuse(
                "A database observation holds exactly one of rows or failure",
            ));
        }
        Ok(())
    };
    outcome(observed, true)?;
    if let Some(steps) = field(observed, "steps") {
        let Value::Object(steps) = steps else {
            return Err(refuse("steps must be an object of outcomes"));
        };
        steps
            .iter()
            .try_for_each(|(_, step)| outcome(step, false))?;
    }
    match field(observed, "log") {
        None => Ok(()),
        Some(Value::Array(items)) if items.iter().all(|item| text(item).is_some()) => Ok(()),
        _ => Err(refuse("log must be an array of strings")),
    }
}

fn compare(request: &Value, ctx: &mut Context<'_>) -> Result<Value, EngineError> {
    let case = field(request, "case").ok_or_else(|| fail("REQUEST", "case is required"))?;
    let observed =
        field(request, "observed").ok_or_else(|| fail("REQUEST", "observed is required"))?;
    let expect = field(case, "expect")
        .filter(|value| matches!(value, Value::Object(_)))
        .ok_or_else(|| fail("FIXTURE_CASE", "A case carries an expect object"))?;
    let kind = field(case, "kind").and_then(text);
    if let Some(kind) = kind
        .as_deref()
        .filter(|k| ["operation", "database"].contains(k))
    {
        check_case(case, kind, expect)?;
    }
    let differences = match kind.as_deref() {
        Some("operation") => compare_operation(expect, observed, ctx)?,
        Some("database") => {
            check_observation(observed)?;
            compare_database(expect, observed)?
        }
        _ => {
            return Err(fail("FIXTURE_CASE", "A case kind is operation or database"));
        }
    };
    Ok(object(vec![
        ("pass", Value::Bool(differences.is_empty())),
        ("differences", Value::Array(differences)),
    ]))
}

pub(crate) fn execute(request: &Value, ctx: &mut Context<'_>) -> Result<Value, EngineError> {
    compare(request, ctx)
}

pub(crate) fn execute_binary64(
    request: &Value,
    ctx: &mut Context<'_>,
) -> Result<Value, EngineError> {
    let member = |name: &str| field(request, name).and_then(text);
    let bits = member("bits")
        .filter(|bits| bits.len() == 16 && bits.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|bits| u64::from_str_radix(&bits, 16).ok())
        .ok_or_else(|| fail("REQUEST", "bits must be 16 hexadecimal digits"))?;
    let number = Value::Number(f64::from_bits(bits));
    let nested = match member("place").as_deref() {
        Some("root") => false,
        Some("nested") => true,
        _ => return Err(fail("REQUEST", "place must be root or nested")),
    };
    let value = if nested {
        object(vec![("a", Value::Array(vec![number]))])
    } else {
        number
    };
    let result = match member("surface").as_deref() {
        Some("copy") => {
            let copied = umf_core::copy_json(&value, ctx)?;
            let mut found = &copied;
            if let Value::Object(members) = &copied {
                if let Some((_, Value::Array(items))) = members.first() {
                    found = items.first().ok_or_else(|| fail("REQUEST", "copy returned an empty array"))?;
                }
            }
            let Value::Number(number) = found else {
                return Err(fail("REQUEST", "copy did not return a number"));
            };
            object(vec![(
                "bits",
                Value::string_utf8(format!("{:016x}", number.to_bits())),
            )])
        }
        Some(surface @ ("json" | "yaml")) => {
            let format = if surface == "json" {
                umf_core::serialization::Format::Json
            } else {
                umf_core::serialization::Format::Yaml
            };
            let written = umf_core::serialization::write_json_value(&value, format, ctx)?;
            object(vec![("text", Value::String(written))])
        }
        _ => return Err(fail("REQUEST", "surface must be copy, json or yaml")),
    };
    Ok(result)
}
