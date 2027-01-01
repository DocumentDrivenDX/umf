// SPDX-License-Identifier: MIT OR Apache-2.0
//! The receipt scope and the binding digest of one invocation (CONTRACT-911).
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::time::parse_utc_rfc3339_ms;
use super::{diagnostics, invalid, text};
use crate::read_sets::Diag;

const SCOPE_TAG: &str = "umf.actions.tx2.scope/1";
const BINDING_TAG: &str = "umf.actions.tx2.binding/1";
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
const SCOPE_MEMBERS: [&str; 5] = ["tenant", "store", "principal", "module", "action"];

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn encode(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        out.extend_from_slice(&(part.len() as u32).to_be_bytes());
        out.extend_from_slice(part);
    }
    out
}

/// Equal numeric values give equal text: `42` and `42.0` are one number.
fn canonical_number(text: &str) -> String {
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (mantissa, exponent) = match body.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i64>().unwrap_or(0)),
        None => (body, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let mut digits = format!("{whole}{fraction}");
    let mut scale = exponent - fraction.len() as i64;
    digits = digits.trim_start_matches('0').to_string();
    while digits.ends_with('0') {
        digits.pop();
        scale += 1;
    }
    if digits.is_empty() {
        return "0".into();
    }
    let sign = if negative { "-" } else { "" };
    if scale == 0 {
        format!("{sign}{digits}")
    } else {
        format!("{sign}{digits}e{scale}")
    }
}

fn canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(key.clone()).to_string());
                out.push(':');
                canonical(&map[key], out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                canonical(item, out);
            }
            out.push(']');
        }
        Value::Number(number) => out.push_str(&canonical_number(&number.to_string())),
        other => out.push_str(&other.to_string()),
    }
}

fn canonical_text(value: &Value) -> String {
    let mut out = String::new();
    canonical(value, &mut out);
    out
}

fn cursor_in_range(cursor: &Value) -> bool {
    match cursor {
        Value::Number(number) => number
            .as_i64()
            .is_some_and(|n| (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&n)),
        Value::Object(map) => map.values().all(cursor_in_range),
        _ => true,
    }
}

fn scope_digest(scope: &Value) -> Result<[u8; 32], Diag> {
    let mut parts: Vec<&[u8]> = vec![SCOPE_TAG.as_bytes()];
    for name in SCOPE_MEMBERS {
        match text(scope, name) {
            Some(value) if !value.is_empty() => parts.push(value.as_bytes()),
            _ => {
                return Err(Diag::new(
                    "INVALID",
                    format!("/scope/{name}"),
                    "A receipt scope names a non-empty tenant, store, principal, module and action",
                ))
            }
        }
    }
    Ok(Sha256::digest(encode(&parts)).into())
}

fn object_member<'a>(
    request: &'a Value,
    name: &str,
    required: bool,
) -> Result<Option<&'a Value>, Diag> {
    match request.get(name) {
        Some(value) if value.is_object() => Ok(Some(value)),
        None if !required => Ok(None),
        _ => Err(Diag::new(
            "INVALID",
            format!("/{name}"),
            "An object is required",
        )),
    }
}

fn bind_checked(request: &Value) -> Result<Value, Diag> {
    let scope = request
        .get("scope")
        .filter(|scope| scope.is_object())
        .ok_or_else(|| Diag::new("INVALID", "/scope", "A receipt scope is required"))?;
    let scope = scope_digest(scope)?;
    let revision = text(request, "revision")
        .filter(|revision| !revision.is_empty())
        .ok_or_else(|| Diag::new("INVALID", "/revision", "The original revision is required"))?;
    let inputs = object_member(request, "inputs", true)?;
    let versions = object_member(request, "expected_versions", false)?;
    let issued_at = match request.get("issued_at") {
        None | Some(Value::Null) => "",
        Some(Value::String(value)) => {
            parse_utc_rfc3339_ms(value, "/issued_at")?;
            value.as_str()
        }
        Some(_) => return Err(Diag::new("INVALID", "/issued_at", "issued_at is a string")),
    };
    let cursor = match request.get("cursor") {
        None | Some(Value::Null) => String::new(),
        Some(cursor @ (Value::String(_) | Value::Number(_) | Value::Object(_))) => {
            if !cursor_in_range(cursor) {
                return Err(Diag::new(
                    "INVALID",
                    "/cursor",
                    "An integer cursor is within plus or minus 2^53 - 1",
                ));
            }
            canonical_text(cursor)
        }
        Some(_) => return Err(Diag::new("INVALID", "/cursor", "A cursor is a key or null")),
    };
    let inputs = canonical_text(inputs.unwrap_or(&Value::Null));
    let versions = canonical_text(versions.unwrap_or(&Value::Object(Map::new())));
    let binding = Sha256::digest(encode(&[
        BINDING_TAG.as_bytes(),
        &scope,
        revision.as_bytes(),
        inputs.as_bytes(),
        versions.as_bytes(),
        issued_at.as_bytes(),
        cursor.as_bytes(),
    ]));
    let mut map = Map::new();
    map.insert("scope_digest".into(), hex(&scope).into());
    map.insert("binding_digest".into(), hex(&binding).into());
    Ok(Value::Object(map))
}

/// `actions/tx2/bind`: `{scope, revision, inputs, expected_versions?, issued_at?, cursor?}` to
/// `{scope_digest, binding_digest}`, each 64 lowercase hex digits. A digest covers members
/// as a set, so member order does not change it.
pub fn bind(request: &Value) -> Value {
    if !request.is_object() {
        return invalid("", "A bind request is an object");
    }
    bind_checked(request).unwrap_or_else(|diag| diagnostics(&[diag]))
}

#[cfg(test)]
mod tests {
    use super::canonical_number;

    #[test]
    fn equal_numbers_have_one_text() {
        for (left, right) in [
            ("42", "42.0"),
            ("420", "4.2e2"),
            ("0", "-0.0"),
            ("0.50", "0.5"),
        ] {
            assert_eq!(
                canonical_number(left),
                canonical_number(right),
                "{left} and {right}"
            );
        }
        assert_ne!(canonical_number("42"), canonical_number("420"));
        assert_ne!(canonical_number("-1"), canonical_number("1"));
    }
}
