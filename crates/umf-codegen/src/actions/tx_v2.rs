// SPDX-License-Identifier: MIT OR Apache-2.0
//! Portable validation and admission rules for `umf.actions.tx/2` (CONTRACT-911),
//! `umf.actions.sets/1` (CONTRACT-912), and `umf.actions.emit/1` (CONTRACT-913).

use std::collections::BTreeSet;

use sha2::{Digest, Sha256};
use umf_core::{EngineError, Utf16, Value};

use crate::value::{array_items, member, object_members, string_member};

/// Isolation level declared by an executor or required by an action.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum IsolationLevel {
    ReadCommitted = 1,
    Serializable = 2,
}

/// Guard evaluation mode declared by an executor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvaluationMode {
    ExternalSnapshot,
    InDatabase,
}

/// Concurrency predicate-protection boundary declared by an executor.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum PredicateProtection {
    None = 0,
    MatchedRows = 1,
    Predicate = 2,
}

/// Caller key policy for an action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallerKeyPolicy {
    Required,
    Optional,
}

/// Executor capability declaration for `umf.actions.tx/2` admission.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutorCapabilities {
    pub isolation: IsolationLevel,
    pub evaluation: EvaluationMode,
    pub predicate_protection: PredicateProtection,
    pub profiles: BTreeSet<String>,
    pub capabilities: BTreeSet<String>,
    pub retention_ms: i64,
    pub future_skew_ms: i64,
    pub supports_step: bool,
}

/// Action-side capability requirements checked at admission.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActionRequirements {
    pub profiles: BTreeSet<String>,
    pub min_isolation: Option<IsolationLevel>,
    pub required_evaluation: Option<EvaluationMode>,
    pub min_predicate_protection: Option<PredicateProtection>,
    pub caller_key: CallerKeyPolicy,
    pub required_capabilities: BTreeSet<String>,
    pub uses_step: bool,
    pub uses_emit: bool,
    pub uses_late_sets: bool,
}

fn err(code: &str, path: &str, message: &str) -> EngineError {
    EngineError::new(code, Utf16::from(path), message)
}

fn is_valid_id(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > 128 {
        return false;
    }
    bytes[0].is_ascii_alphanumeric()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Convert civil date (UTC) to days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Parse a strict UTC RFC 3339 timestamp ending in `Z` into epoch milliseconds.
///
/// Rejects relative strings, bare dates, non-`Z` offsets, and invalid calendar dates.
pub fn parse_utc_rfc3339_ms(text: &str, path: &str) -> Result<i64, EngineError> {
    let bytes = text.as_bytes();
    if bytes.len() < 20 || bytes[bytes.len() - 1] != b'Z' {
        return Err(err(
            "TX2_TIMESTAMP_INVALID",
            path,
            "issued_at must be a strict UTC RFC 3339 timestamp ending in Z",
        ));
    }
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return Err(err(
            "TX2_TIMESTAMP_INVALID",
            path,
            "issued_at must use YYYY-MM-DDTHH:MM:SS[.fff]Z format",
        ));
    }
    let parse_u32 = |slice: &str| -> Result<u32, EngineError> {
        if !slice.bytes().all(|b| b.is_ascii_digit()) {
            return Err(err(
                "TX2_TIMESTAMP_INVALID",
                path,
                "invalid digit in UTC timestamp",
            ));
        }
        slice
            .parse::<u32>()
            .map_err(|_| err("TX2_TIMESTAMP_INVALID", path, "invalid integer in UTC timestamp"))
    };

    let year = i64::from(parse_u32(&text[0..4])?);
    let month = parse_u32(&text[5..7])?;
    let day = parse_u32(&text[8..10])?;
    let hour = parse_u32(&text[11..13])?;
    let minute = parse_u32(&text[14..16])?;
    let second = parse_u32(&text[17..19])?;

    if !(1..=12).contains(&month)
        || day < 1
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return Err(err(
            "TX2_TIMESTAMP_INVALID",
            path,
            "calendar date or clock value out of range",
        ));
    }

    let frac = &text[19..bytes.len() - 1];
    let millis: i64 = if frac.is_empty() {
        0
    } else {
        if !frac.starts_with('.') || frac.len() < 2 || frac.len() > 10 {
            return Err(err(
                "TX2_TIMESTAMP_INVALID",
                path,
                "invalid fractional seconds in UTC timestamp",
            ));
        }
        let digits = &frac[1..];
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(err(
                "TX2_TIMESTAMP_INVALID",
                path,
                "invalid fractional digits in UTC timestamp",
            ));
        }
        let mut padded = digits.to_string();
        while padded.len() < 3 {
            padded.push('0');
        }
        padded[0..3]
            .parse::<i64>()
            .map_err(|_| err("TX2_TIMESTAMP_INVALID", path, "invalid fractional milliseconds"))?
    };

    let days = days_from_civil(year, month, day);
    let secs = days * 86_400 + i64::from(hour) * 3_600 + i64::from(minute) * 60 + i64::from(second);
    Ok(secs * 1_000 + millis)
}

/// Evaluate `CONTRACT-911` future-skew and persisted monotonic horizon bounds.
///
/// Returns `Ok(())` when `issued_at_ms` is within bounds, or an error with code
/// `"invalid"` (future skew) or `"receipt_expired"` (before effective horizon).
pub fn check_horizon(
    issued_at_ms: i64,
    store_now_ms: i64,
    persisted_horizon_ms: Option<i64>,
    retention_ms: i64,
    future_skew_ms: i64,
) -> Result<(), EngineError> {
    if retention_ms < 1 || future_skew_ms < 0 {
        return Err(err(
            "invalid",
            "/retention",
            "retention_ms must be positive and future_skew_ms non-negative",
        ));
    }
    if issued_at_ms > store_now_ms.saturating_add(future_skew_ms) {
        return Err(err(
            "invalid",
            "/issued_at",
            "issued_at exceeds store future-skew bound",
        ));
    }
    let window_floor = store_now_ms.saturating_sub(retention_ms);
    let effective_horizon = persisted_horizon_ms.map_or(window_floor, |h| h.max(window_floor));
    if issued_at_ms < effective_horizon {
        return Err(err(
            "receipt_expired",
            "/issued_at",
            "issued_at is earlier than effective receipt retention horizon",
        ));
    }
    Ok(())
}

/// Validate capability admission for an action against an executor (`CONTRACT-911` / `912` / `913`).
pub fn check_executor_admission(
    executor: &ExecutorCapabilities,
    action: &ActionRequirements,
) -> Result<(), EngineError> {
    if action.profiles.contains("umf.actions.sets/1")
        && !action.profiles.contains("umf.actions.tx/2")
    {
        return Err(err(
            "TX2_ADMISSION_REFUSED",
            "/profiles",
            "umf.actions.sets/1 requires umf.actions.tx/2",
        ));
    }
    if (action.uses_emit || action.profiles.contains("umf.actions.emit/1"))
        && action.caller_key != CallerKeyPolicy::Required
    {
        return Err(err(
            "TX2_ADMISSION_REFUSED",
            "/caller_key",
            "emit effects require a caller key",
        ));
    }
    if (action.uses_emit || action.profiles.contains("umf.actions.emit/1"))
        && !executor.capabilities.contains("transactional_emit")
    {
        return Err(err(
            "TX2_ADMISSION_REFUSED",
            "/capabilities",
            "executor does not qualify transactional_emit",
        ));
    }
    for profile in &action.profiles {
        if !executor.profiles.contains(profile) {
            return Err(err(
                "TX2_ADMISSION_REFUSED",
                "/profiles",
                &format!("executor does not support required profile {profile}"),
            ));
        }
    }
    for cap in &action.required_capabilities {
        if !executor.capabilities.contains(cap) {
            return Err(err(
                "TX2_ADMISSION_REFUSED",
                "/required_capabilities",
                &format!("executor does not support required capability {cap}"),
            ));
        }
    }
    if action.uses_step && !executor.supports_step {
        return Err(err(
            "TX2_ADMISSION_REFUSED",
            "/supports_step",
            "executor does not advertise on_limit: step",
        ));
    }
    if let Some(min_iso) = action.min_isolation {
        if executor.isolation < min_iso {
            return Err(err(
                "TX2_ADMISSION_REFUSED",
                "/isolation",
                "executor isolation is weaker than action requires",
            ));
        }
    }
    if let Some(req_eval) = action.required_evaluation {
        if executor.evaluation != req_eval {
            return Err(err(
                "TX2_ADMISSION_REFUSED",
                "/evaluation",
                "executor guard evaluation mode differs from action requirement",
            ));
        }
    }
    if action.uses_late_sets && executor.evaluation == EvaluationMode::ExternalSnapshot {
        return Err(err(
            "TX2_ADMISSION_REFUSED",
            "/evaluation",
            "external-snapshot executor cannot evaluate late effect-time sets/1 guards",
        ));
    }
    if let Some(min_prot) = action.min_predicate_protection {
        if executor.predicate_protection < min_prot {
            return Err(err(
                "TX2_ADMISSION_REFUSED",
                "/predicate_protection",
                "executor predicate protection is weaker than action requires",
            ));
        }
    }
    Ok(())
}

/// Derive a deterministic, domain-separated `message_id` from caller key and ordinal.
pub fn derive_emit_message_id(caller_key: &str, ordinal: usize) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"batten.action.message/1\0");
    hasher.update(caller_key.as_bytes());
    hasher.update(b"\0");
    hasher.update(ordinal.to_string().as_bytes());
    let digest = hasher.finalize();
    format!("m-{}", hex_prefix(&digest, 16))
}

/// Derive a deterministic, domain-separated `causation_id` from caller key.
pub fn derive_emit_causation_id(caller_key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"batten.action.cause/1\0");
    hasher.update(caller_key.as_bytes());
    let digest = hasher.finalize();
    format!("a-{}", hex_prefix(&digest, 16))
}

fn hex_prefix(bytes: &[u8], byte_count: usize) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(byte_count * 2);
    for &b in bytes.iter().take(byte_count) {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn value_int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n)
            if n.is_finite()
                && n.fract() == 0.0
                && *n >= -9_007_199_254_740_991.0
                && *n <= 9_007_199_254_740_991.0 =>
        {
            Some(*n as i64)
        }
        _ => None,
    }
}

fn validate_predicate_structure(pred: &Value, path: &str, depth: usize) -> Result<(), EngineError> {
    if depth > 32 {
        return Err(err("SETS_PREDICATE_DEPTH", path, "predicate depth limit exceeded"));
    }
    let Some(members) = object_members(pred) else {
        return Err(err("SETS_PREDICATE_SYNTAX", path, "predicate must be an object"));
    };
    if members.len() != 1 {
        return Err(err(
            "SETS_PREDICATE_SYNTAX",
            path,
            "predicate object must have exactly one operator",
        ));
    }
    let (op_u16, arg) = &members[0];
    let op = op_u16
        .to_utf8()
        .map_err(|_| err("SETS_PREDICATE_SYNTAX", path, "invalid operator string"))?;
    match op.as_str() {
        "eq" | "contains" | "lt" | "lte" | "gt" | "gte" | "ne" => {
            let Some(pair) = array_items(arg) else {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "operator requires 2-element array"));
            };
            if pair.len() != 2 {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "operator requires [field, value]"));
            }
            let Some(field) = pair[0].as_str_utf8() else {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "first operand must be a field name"));
            };
            if !is_valid_id(&field) {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "invalid field identifier"));
            }
            Ok(())
        }
        "in" => {
            let Some(pair) = array_items(arg) else {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "in requires [field, values[]]"));
            };
            if pair.len() != 2 {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "in requires 2 elements"));
            }
            let Some(field) = pair[0].as_str_utf8() else {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "first operand must be a field name"));
            };
            if !is_valid_id(&field) {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "invalid field identifier"));
            }
            let Some(list) = array_items(&pair[1]) else {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "in values must be a non-empty array"));
            };
            if list.is_empty() {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "in values must be non-empty"));
            }
            Ok(())
        }
        "and" => {
            let Some(terms) = array_items(arg) else {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "and requires an array of predicates"));
            };
            if terms.is_empty() {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "and must be non-empty"));
            }
            for (idx, term) in terms.iter().enumerate() {
                validate_predicate_structure(term, &format!("{path}/and/{idx}"), depth + 1)?;
            }
            Ok(())
        }
        "or" => {
            let Some(terms) = array_items(arg) else {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "or requires an array of predicates"));
            };
            if terms.len() < 2 {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "or requires at least 2 branches"));
            }
            for (idx, term) in terms.iter().enumerate() {
                validate_predicate_structure(term, &format!("{path}/or/{idx}"), depth + 1)?;
            }
            Ok(())
        }
        _ => Err(err(
            "SETS_PREDICATE_SYNTAX",
            path,
            &format!("unsupported predicate operator {op}"),
        )),
    }
}

fn has_top_level_indexed_access(pred: &Value, indexed: &BTreeSet<String>) -> bool {
    let Some(members) = object_members(pred) else {
        return false;
    };
    if members.len() != 1 {
        return false;
    }
    let Ok(op) = members[0].0.to_utf8() else {
        return false;
    };
    match op.as_str() {
        "eq" | "in" | "contains" => array_items(&members[0].1)
            .and_then(|pair| pair.first())
            .and_then(|f| f.as_str_utf8())
            .is_some_and(|field| indexed.contains(&field)),
        "and" => array_items(&members[0].1)
            .is_some_and(|terms| terms.iter().any(|t| has_top_level_indexed_access(t, indexed))),
        // A term inside `or`, `ne`, or a standalone range (`lt`/`lte`/`gt`/`gte`) is insufficient.
        _ => false,
    }
}

/// Validate a `sets/1` `where` predicate against `CONTRACT-912`'s index rule.
pub fn validate_sets_where(
    predicate: &Value,
    indexed_fields: &BTreeSet<String>,
    path: &str,
) -> Result<(), EngineError> {
    validate_predicate_structure(predicate, path, 0)?;
    if !has_top_level_indexed_access(predicate, indexed_fields) {
        return Err(err(
            "SETS_INDEX_REQUIRED",
            path,
            "where must contain a top-level conjunctive eq, in, or contains term on a key or indexed field",
        ));
    }
    Ok(())
}

/// Validate a `sets/1` effect (`set`, `delete`, or `assert`) against `CONTRACT-912`.
pub fn validate_sets_effect(
    effect: &Value,
    indexed_fields: &BTreeSet<String>,
    path: &str,
) -> Result<(), EngineError> {
    let kind = string_member(effect, "kind")
        .and_then(|s| s.to_utf8().ok())
        .ok_or_else(|| err("SETS_EFFECT_INVALID", path, "effect missing kind"))?;
    if !matches!(kind.as_str(), "set" | "delete" | "assert") {
        return Err(err("SETS_EFFECT_INVALID", path, "unsupported sets/1 effect kind"));
    }

    let has_key = member(effect, "key").is_some();
    let has_where = member(effect, "where").is_some();
    if has_key == has_where {
        return Err(err(
            "SETS_EFFECT_INVALID",
            path,
            "effect must specify exactly one of key or where",
        ));
    }

    let limit = match member(effect, "limit") {
        Some(v) => {
            if has_key {
                return Err(err("SETS_EFFECT_INVALID", path, "key-addressed effect must not carry limit"));
            }
            let n = value_int(v).ok_or_else(|| err("SETS_EFFECT_INVALID", path, "limit must be an integer"))?;
            if !(1..=1000).contains(&n) {
                return Err(err("SETS_EFFECT_INVALID", path, "limit must be between 1 and 1000"));
            }
            Some(n)
        }
        None => {
            if has_where {
                return Err(err("SETS_EFFECT_INVALID", path, "where-addressed effect requires limit"));
            }
            None
        }
    };

    let on_limit = match string_member(effect, "on_limit").and_then(|s| s.to_utf8().ok()) {
        Some(mode) => {
            if has_key || kind == "assert" {
                return Err(err(
                    "SETS_EFFECT_INVALID",
                    path,
                    "on_limit is only valid on where-addressed set/delete effects",
                ));
            }
            if mode != "reject" && mode != "step" {
                return Err(err("SETS_EFFECT_INVALID", path, "on_limit must be reject or step"));
            }
            mode
        }
        None => "reject".to_string(),
    };

    if let Some(where_pred) = member(effect, "where") {
        validate_sets_where(where_pred, indexed_fields, &format!("{path}/where"))?;
    }

    if kind == "assert" && member(effect, "expect").is_none() {
        return Err(err("SETS_EFFECT_INVALID", path, "assert requires expect"));
    }

    if let Some(expect) = member(effect, "expect") {
        let min = member(expect, "min").map(value_int);
        let max = member(expect, "max").map(value_int);
        if min.is_none() && max.is_none() {
            return Err(err("SETS_EFFECT_INVALID", path, "expect must set min, max, or both"));
        }
        let min_val = match min {
            Some(Some(n)) if n >= 0 => Some(n),
            Some(_) => return Err(err("SETS_EFFECT_INVALID", path, "expect.min must be a non-negative integer")),
            None => None,
        };
        let max_val = match max {
            Some(Some(n)) if n >= 0 => Some(n),
            Some(_) => return Err(err("SETS_EFFECT_INVALID", path, "expect.max must be a non-negative integer")),
            None => None,
        };
        if let (Some(lo), Some(hi)) = (min_val, max_val) {
            if lo > hi {
                return Err(err("SETS_EFFECT_INVALID", path, "expect.min must not exceed expect.max"));
            }
        }
        if on_limit == "step" {
            let cap = limit.unwrap_or(0);
            if min_val.is_some_and(|n| n > cap) || max_val.is_some_and(|n| n > cap) {
                return Err(err(
                    "SETS_EFFECT_INVALID",
                    path,
                    "on_limit: step requires expect bounds to be at most limit",
                ));
            }
        }
    }

    Ok(())
}

/// Validate a nested `emit` effect against `CONTRACT-913`.
pub fn validate_emit_effect(
    effect: &Value,
    declared_channels: &BTreeSet<String>,
    path: &str,
) -> Result<(), EngineError> {
    if string_member(effect, "kind").and_then(|s| s.to_utf8().ok()).as_deref() != Some("emit") {
        return Err(err("EMIT_EFFECT_INVALID", path, "expected kind emit"));
    }
    if member(effect, "message_id").is_some() || member(effect, "causation_id").is_some() {
        return Err(err(
            "EMIT_EFFECT_INVALID",
            path,
            "emit declaration must not specify message_id or causation_id",
        ));
    }
    let channel = string_member(effect, "channel")
        .and_then(|s| s.to_utf8().ok())
        .ok_or_else(|| err("EMIT_EFFECT_INVALID", path, "emit missing channel"))?;
    if !is_valid_id(&channel) || !declared_channels.contains(&channel) {
        return Err(err(
            "EMIT_CHANNEL_UNDECLARED",
            &format!("{path}/channel"),
            "emit references an undeclared channel",
        ));
    }
    let Some(payload) = member(effect, "payload").and_then(object_members) else {
        return Err(err("EMIT_EFFECT_INVALID", &format!("{path}/payload"), "emit payload must be a non-empty object"));
    };
    if payload.is_empty() {
        return Err(err("EMIT_EFFECT_INVALID", &format!("{path}/payload"), "emit payload must be non-empty"));
    }
    if let Some(headers) = member(effect, "headers") {
        let Some(entries) = object_members(headers) else {
            return Err(err("EMIT_EFFECT_INVALID", &format!("{path}/headers"), "headers must be an object"));
        };
        if entries.len() > 32 {
            return Err(err("EMIT_EFFECT_INVALID", &format!("{path}/headers"), "headers exceed 32-entry bound"));
        }
        for (k, v) in entries {
            let key = k.to_utf8().map_err(|_| err("EMIT_EFFECT_INVALID", path, "invalid header key"))?;
            if !is_valid_id(&key) || !matches!(v, Value::String(_)) {
                return Err(err(
                    "EMIT_EFFECT_INVALID",
                    &format!("{path}/headers"),
                    "header keys must be valid IDs and values must be strings",
                ));
            }
        }
    }
    Ok(())
}

trait ValueStrExt {
    fn as_str_utf8(&self) -> Option<String>;
}

impl ValueStrExt for Value {
    fn as_str_utf8(&self) -> Option<String> {
        match self {
            Value::String(s) => s.to_utf8().ok(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use umf_core::{serialization::Format, Context};

    fn parse_json(text: &str) -> Value {
        umf_core::serialization::read_json_value(
            Utf16::from(text).units(),
            Format::Json,
            &mut Context::catalog(),
        )
        .expect("valid test json")
    }

    fn fixtures_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/actions-tx")
    }

    #[test]
    fn timestamp_and_horizon_rules() {
        let t0 = parse_utc_rfc3339_ms("2026-01-15T12:00:00Z", "/issued_at").unwrap();
        let t1 = parse_utc_rfc3339_ms("2026-01-15T12:00:00.500Z", "/issued_at").unwrap();
        assert_eq!(t1 - t0, 500);

        // Leap year accepted; non-leap Feb 29 rejected; non-Z offset rejected; relative rejected.
        assert!(parse_utc_rfc3339_ms("2024-02-29T00:00:00Z", "/t").is_ok());
        assert!(parse_utc_rfc3339_ms("2026-02-29T00:00:00Z", "/t").is_err());
        assert!(parse_utc_rfc3339_ms("2026-01-15T12:00:00+00:00", "/t").is_err());
        assert!(parse_utc_rfc3339_ms("now", "/t").is_err());
        assert!(parse_utc_rfc3339_ms("2026-01-15", "/t").is_err());

        // Future skew refused as invalid.
        let skew_err = check_horizon(t0 + 400_000, t0, None, 86_400_000, 300_000).unwrap_err();
        assert_eq!(skew_err.code, "invalid");

        // Monotonic horizon survives clock rewind.
        let pruned_horizon = t0 + 86_400_000;
        let rewound_now = t0 + 60_000;
        let exp_err =
            check_horizon(t0, rewound_now, Some(pruned_horizon), 86_400_000, 300_000).unwrap_err();
        assert_eq!(exp_err.code, "receipt_expired");
    }

    #[test]
    fn sets_index_rule_and_expect_validation() {
        let indexed: BTreeSet<String> = ["id", "week"].into_iter().map(String::from).collect();

        // Valid: top-level eq, top-level in, conjunctive and with indexed eq + range.
        assert!(validate_sets_where(&parse_json(r#"{"eq":["week","w1"]}"#), &indexed, "/w").is_ok());
        assert!(validate_sets_where(&parse_json(r#"{"in":["week",["w1","w2"]]}"#), &indexed, "/w").is_ok());
        assert!(validate_sets_where(
            &parse_json(r#"{"and":[{"eq":["week","w1"]},{"gt":["hours",0]}]}"#),
            &indexed,
            "/w"
        )
        .is_ok());

        // Invalid: unindexed eq, range-only on indexed field, bare or, ne.
        assert!(validate_sets_where(&parse_json(r#"{"eq":["locked",false]}"#), &indexed, "/w").is_err());
        assert!(validate_sets_where(&parse_json(r#"{"gt":["week","w1"]}"#), &indexed, "/w").is_err());
        assert!(validate_sets_where(
            &parse_json(r#"{"or":[{"eq":["week","w1"]},{"eq":["locked",false]}]}"#),
            &indexed,
            "/w"
        )
        .is_err());
        assert!(validate_sets_where(&parse_json(r#"{"ne":["week","w1"]}"#), &indexed, "/w").is_err());

        // expect.min > expect.max rejected.
        let bad_expect = parse_json(
            r#"{"id":"e1","kind":"assert","record":"entries","where":{"eq":["week","w1"]},"limit":8,"expect":{"min":5,"max":2}}"#,
        );
        assert!(validate_sets_effect(&bad_expect, &indexed, "/e").is_err());

        // on_limit: step restricts expect bounds to <= limit.
        let bad_step_expect = parse_json(
            r#"{"id":"e2","kind":"set","record":"entries","where":{"eq":["week","w1"]},"limit":2,"on_limit":"step","expect":{"min":0,"max":3},"values":{"locked":true}}"#,
        );
        assert!(validate_sets_effect(&bad_step_expect, &indexed, "/e").is_err());
    }

    #[test]
    fn emit_and_capability_admission_rules() {
        let channels: BTreeSet<String> = ["timesheet-events"].into_iter().map(String::from).collect();
        let ok_emit = parse_json(
            r#"{"id":"pub","kind":"emit","channel":"timesheet-events","payload":{"type":"week.submitted"}}"#,
        );
        assert!(validate_emit_effect(&ok_emit, &channels, "/e").is_ok());

        let bad_channel = parse_json(
            r#"{"id":"pub","kind":"emit","channel":"unknown","payload":{"type":"week.submitted"}}"#,
        );
        assert!(validate_emit_effect(&bad_channel, &channels, "/e").is_err());

        let forbidden_id = parse_json(
            r#"{"id":"pub","kind":"emit","channel":"timesheet-events","message_id":"m-1","payload":{"type":"x"}}"#,
        );
        assert!(validate_emit_effect(&forbidden_id, &channels, "/e").is_err());

        // Message ID derivation is deterministic and domain-separated (no concat collisions).
        assert_eq!(derive_emit_message_id("K1", 0), derive_emit_message_id("K1", 0));
        assert_ne!(derive_emit_message_id("k1", 0), derive_emit_message_id("k", 10));
        assert!(derive_emit_message_id("K1", 0).starts_with("m-"));
        assert!(derive_emit_causation_id("K1").starts_with("a-"));

        // Admission checks.
        let exec = ExecutorCapabilities {
            isolation: IsolationLevel::ReadCommitted,
            evaluation: EvaluationMode::InDatabase,
            predicate_protection: PredicateProtection::MatchedRows,
            profiles: ["umf.actions.tx/2", "umf.actions.sets/1", "umf.actions.emit/1"]
                .into_iter()
                .map(String::from)
                .collect(),
            capabilities: ["transactional_emit"].into_iter().map(String::from).collect(),
            retention_ms: 86_400_000,
            future_skew_ms: 300_000,
            supports_step: true,
        };
        let mut req = ActionRequirements {
            profiles: ["umf.actions.tx/2", "umf.actions.sets/1"]
                .into_iter()
                .map(String::from)
                .collect(),
            min_isolation: Some(IsolationLevel::ReadCommitted),
            required_evaluation: Some(EvaluationMode::InDatabase),
            min_predicate_protection: Some(PredicateProtection::MatchedRows),
            caller_key: CallerKeyPolicy::Required,
            required_capabilities: BTreeSet::new(),
            uses_step: true,
            uses_emit: true,
            uses_late_sets: true,
        };
        assert!(check_executor_admission(&exec, &req).is_ok());

        // Predicate protection stronger than executor -> refused.
        req.min_predicate_protection = Some(PredicateProtection::Predicate);
        assert!(check_executor_admission(&exec, &req).is_err());
        req.min_predicate_protection = Some(PredicateProtection::MatchedRows);

        // Emit with optional caller key -> refused.
        req.caller_key = CallerKeyPolicy::Optional;
        assert!(check_executor_admission(&exec, &req).is_err());
    }

    // --- In-memory reference simulator for fixtures/actions-tx/*.json ---

    #[derive(Clone, Debug, PartialEq)]
    struct SimRow {
        id: String,
        fields: BTreeMap<String, Value>,
    }

    #[derive(Clone, Debug)]
    struct SimOutbox {
        channel: String,
        message_id: String,
    }

    #[derive(Clone, Debug)]
    struct SimStepResult {
        matched: usize,
        more: bool,
        last: Option<String>,
    }

    #[derive(Clone, Debug)]
    struct SimResponse {
        status: String,
        code: Option<String>,
        effect: Option<String>,
        index: Option<usize>,
        replayed: Option<bool>,
        message_id: Option<String>,
        step: Option<SimStepResult>,
    }

    #[derive(Clone, Debug)]
    struct SimReceipt {
        issued_at_ms: i64,
        binding: String,
        response: SimResponse,
    }

    fn resolve_expr(expr: &Value, inputs: &Value) -> Value {
        if let Some(name) = string_member(expr, "input").and_then(|s| s.to_utf8().ok()) {
            member(inputs, &name).cloned().unwrap_or(Value::Null)
        } else {
            expr.clone()
        }
    }

    fn eval_pred(pred: &Value, row: &SimRow, inputs: &Value) -> bool {
        let members = object_members(pred).unwrap();
        let op = members[0].0.to_utf8().unwrap();
        let arg = &members[0].1;
        match op.as_str() {
            "eq" => {
                let pair = array_items(arg).unwrap();
                let field = pair[0].as_str_utf8().unwrap();
                let rhs = resolve_expr(&pair[1], inputs);
                row.fields.get(&field) == Some(&rhs)
            }
            "ne" => {
                let pair = array_items(arg).unwrap();
                let field = pair[0].as_str_utf8().unwrap();
                let rhs = resolve_expr(&pair[1], inputs);
                row.fields.get(&field) != Some(&rhs)
            }
            "in" => {
                let pair = array_items(arg).unwrap();
                let field = pair[0].as_str_utf8().unwrap();
                let vals = array_items(&pair[1]).unwrap();
                vals.iter().any(|v| row.fields.get(&field) == Some(&resolve_expr(v, inputs)))
            }
            "and" => array_items(arg).unwrap().iter().all(|t| eval_pred(t, row, inputs)),
            "or" => array_items(arg).unwrap().iter().any(|t| eval_pred(t, row, inputs)),
            _ => false,
        }
    }

    fn canonical_binding(issued_at: &str, inputs: &Value, cursor: Option<&str>) -> String {
        let mut s = format!("{issued_at}|{}|", cursor.unwrap_or(""));
        if let Some(entries) = object_members(inputs) {
            let mut pairs: Vec<(String, String)> = entries
                .iter()
                .map(|(k, v)| (k.to_utf8().unwrap(), format!("{v:?}")))
                .collect();
            pairs.sort();
            for (k, v) in pairs {
                s.push_str(&format!("{k}={v};"));
            }
        }
        s
    }

    fn run_fixture_file(path: &std::path::Path) {
        let raw = std::fs::read_to_string(path).expect("read fixture");
        let doc = parse_json(&raw);

        let action = member(&doc, "action").expect("action");
        let indexed_map = member(action, "indexed_fields").expect("indexed_fields");
        let channels_set: BTreeSet<String> = member(action, "channels")
            .and_then(object_members)
            .map(|m| m.iter().map(|(k, _)| k.to_utf8().unwrap()).collect())
            .unwrap_or_default();

        // Validate every effect in the fixture against CONTRACT-912 / CONTRACT-913.
        let effects = array_items(member(action, "effects").unwrap()).unwrap();
        for (idx, effect) in effects.iter().enumerate() {
            let kind = string_member(effect, "kind").unwrap().to_utf8().unwrap();
            let epath = format!("/action/effects/{idx}");
            if kind == "emit" {
                validate_emit_effect(effect, &channels_set, &epath)
                    .unwrap_or_else(|e| panic!("fixture {} emit validation failed: {e:?}", path.display()));
            } else {
                let rec = string_member(effect, "record").unwrap().to_utf8().unwrap();
                let idx_fields: BTreeSet<String> = member(indexed_map, &rec)
                    .and_then(array_items)
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str_utf8().unwrap())
                    .collect();
                validate_sets_effect(effect, &idx_fields, &epath)
                    .unwrap_or_else(|e| panic!("fixture {} sets validation failed: {e:?}", path.display()));
            }
        }

        // Load initial state.
        let init = member(&doc, "initial_state").unwrap();
        let mut tables: BTreeMap<String, Vec<SimRow>> = BTreeMap::new();
        for (k, v) in object_members(init).unwrap() {
            let name = k.to_utf8().unwrap();
            if name == "outbox" {
                continue;
            }
            let mut rows = Vec::new();
            for item in array_items(v).unwrap() {
                let id = string_member(item, "id").unwrap().to_utf8().unwrap();
                let mut fields = BTreeMap::new();
                for (fk, fv) in object_members(item).unwrap() {
                    fields.insert(fk.to_utf8().unwrap(), fv.clone());
                }
                rows.push(SimRow { id, fields });
            }
            rows.sort_by(|a, b| a.id.cmp(&b.id));
            tables.insert(name, rows);
        }
        let mut outbox: Vec<SimOutbox> = Vec::new();
        let mut receipts: BTreeMap<String, SimReceipt> = BTreeMap::new();
        let mut captured_ids: BTreeMap<String, String> = BTreeMap::new();

        let mut now_ms = parse_utc_rfc3339_ms(
            &string_member(&doc, "clock").unwrap().to_utf8().unwrap(),
            "/clock",
        )
        .unwrap();
        let retention_ms = member(&doc, "retention_ms")
            .and_then(value_int)
            .unwrap_or(30 * 86_400_000);
        let future_skew_ms = member(&doc, "future_skew_ms")
            .and_then(value_int)
            .unwrap_or(300_000);
        let mut persisted_horizon: Option<i64> = None;

        for (step_idx, step) in array_items(member(&doc, "steps").unwrap()).unwrap().iter().enumerate() {
            if let Some(new_now) = string_member(step, "set_now").and_then(|s| s.to_utf8().ok()) {
                now_ms = parse_utc_rfc3339_ms(&new_now, "/set_now").unwrap();
            }
            if member(step, "prune") == Some(&Value::Bool(true)) {
                let new_h = now_ms - retention_ms;
                persisted_horizon = Some(persisted_horizon.map_or(new_h, |h| h.max(new_h)));
                let floor = persisted_horizon.unwrap();
                receipts.retain(|_, r| r.issued_at_ms >= floor);
            }
            if let Some(entry) = member(step, "insert_entry") {
                let id = string_member(entry, "id").unwrap().to_utf8().unwrap();
                let mut fields = BTreeMap::new();
                for (fk, fv) in object_members(entry).unwrap() {
                    fields.insert(fk.to_utf8().unwrap(), fv.clone());
                }
                let rows = tables.entry("entries".to_string()).or_default();
                rows.push(SimRow { id, fields });
                rows.sort_by(|a, b| a.id.cmp(&b.id));
            }
            if let Some(invoke) = member(step, "invoke") {
                let key = string_member(invoke, "key").unwrap().to_utf8().unwrap();
                let issued_str = string_member(invoke, "issued_at").unwrap().to_utf8().unwrap();
                let inputs = member(invoke, "inputs").unwrap();
                let cursor = string_member(invoke, "cursor").and_then(|s| s.to_utf8().ok());
                let binding = canonical_binding(&issued_str, inputs, cursor.as_deref());

                let resp = match parse_utc_rfc3339_ms(&issued_str, "/issued_at")
                    .and_then(|ims| {
                        check_horizon(ims, now_ms, persisted_horizon, retention_ms, future_skew_ms)
                            .map(|_| ims)
                    }) {
                    Err(e) => SimResponse {
                        status: "error".into(),
                        code: Some(e.code.to_string()),
                        effect: None,
                        index: None,
                        replayed: None,
                        message_id: None,
                        step: None,
                    },
                    Ok(issued_at_ms) => {
                        if let Some(prior) = receipts.get(&key) {
                            if prior.binding != binding {
                                SimResponse {
                                    status: "error".into(),
                                    code: Some("invocation_conflict".into()),
                                    effect: None,
                                    index: None,
                                    replayed: None,
                                    message_id: None,
                                    step: None,
                                }
                            } else {
                                let mut r = prior.response.clone();
                                r.replayed = Some(true);
                                r
                            }
                        } else {
                            // Savepoint copy of tables & outbox.
                            let mut tx_tables = tables.clone();
                            let mut tx_outbox = outbox.clone();
                            let mut rejection: Option<(String, String, usize)> = None;
                            let mut emit_ord = 0usize;
                            let mut first_msg_id: Option<String> = None;
                            let mut last_step: Option<SimStepResult> = None;

                            for (eidx, effect) in effects.iter().enumerate() {
                                let eid = string_member(effect, "id").unwrap().to_utf8().unwrap();
                                let kind = string_member(effect, "kind").unwrap().to_utf8().unwrap();
                                if kind == "emit" {
                                    let channel = string_member(effect, "channel").unwrap().to_utf8().unwrap();
                                    let mid = derive_emit_message_id(&key, emit_ord);
                                    emit_ord += 1;
                                    if first_msg_id.is_none() {
                                        first_msg_id = Some(mid.clone());
                                    }
                                    tx_outbox.push(SimOutbox { channel, message_id: mid });
                                    continue;
                                }

                                let rec = string_member(effect, "record").unwrap().to_utf8().unwrap();
                                let rows = tx_tables.entry(rec.clone()).or_default();
                                rows.sort_by(|a, b| a.id.cmp(&b.id));

                                let limit = member(effect, "limit").and_then(value_int).map(|n| n as usize);
                                let on_limit = string_member(effect, "on_limit")
                                    .and_then(|s| s.to_utf8().ok())
                                    .unwrap_or_else(|| "reject".into());

                                let mut matched_indices: Vec<usize> = if let Some(kexpr) = member(effect, "key") {
                                    let target = resolve_expr(kexpr, inputs).as_str_utf8().unwrap();
                                    rows.iter()
                                        .enumerate()
                                        .filter(|(_, r)| r.id == target)
                                        .map(|(i, _)| i)
                                        .collect()
                                } else {
                                    let pred = member(effect, "where").unwrap();
                                    let cap = limit.unwrap() + 1;
                                    rows.iter()
                                        .enumerate()
                                        .filter(|(_, r)| {
                                            cursor.as_deref().is_none_or(|c| r.id.as_str() > c)
                                                && eval_pred(pred, r, inputs)
                                        })
                                        .take(cap)
                                        .map(|(i, _)| i)
                                        .collect()
                                };

                                let overflow = limit.is_some_and(|l| matched_indices.len() > l);
                                if overflow && on_limit == "reject" {
                                    rejection = Some(("limit_exceeded".into(), eid, eidx));
                                    break;
                                }

                                let count_for_expect = matched_indices.len();
                                if let Some(expect) = member(effect, "expect") {
                                    let min = member(expect, "min").and_then(value_int).unwrap_or(0) as usize;
                                    let max = member(expect, "max").and_then(value_int).map(|n| n as usize);
                                    if count_for_expect < min || max.is_some_and(|m| count_for_expect > m) {
                                        rejection = Some(("expect_unmet".into(), eid, eidx));
                                        break;
                                    }
                                }

                                if on_limit == "step" {
                                    let l = limit.unwrap();
                                    if matched_indices.len() > l {
                                        matched_indices.truncate(l);
                                    }
                                    let last = matched_indices.last().map(|&i| rows[i].id.clone());
                                    last_step = Some(SimStepResult {
                                        matched: matched_indices.len(),
                                        more: overflow,
                                        last,
                                    });
                                }

                                if kind == "set" {
                                    let vals = object_members(member(effect, "values").unwrap()).unwrap();
                                    for i in matched_indices {
                                        for (fk, fv) in vals {
                                            rows[i].fields.insert(fk.to_utf8().unwrap(), resolve_expr(fv, inputs));
                                        }
                                    }
                                } else if kind == "delete" {
                                    let del: BTreeSet<usize> = matched_indices.into_iter().collect();
                                    let mut idx = 0usize;
                                    rows.retain(|_| {
                                        let keep = !del.contains(&idx);
                                        idx += 1;
                                        keep
                                    });
                                }
                            }

                            let outcome = if let Some((code, eid, eidx)) = rejection {
                                // Savepoint rollback: discard tx_tables & tx_outbox, commit rejection receipt.
                                SimResponse {
                                    status: "rejected".into(),
                                    code: Some(code),
                                    effect: Some(eid),
                                    index: Some(eidx),
                                    replayed: Some(false),
                                    message_id: None,
                                    step: None,
                                }
                            } else {
                                tables = tx_tables;
                                outbox = tx_outbox;
                                SimResponse {
                                    status: "committed".into(),
                                    code: None,
                                    effect: None,
                                    index: None,
                                    replayed: Some(false),
                                    message_id: first_msg_id,
                                    step: last_step,
                                }
                            };
                            receipts.insert(
                                key,
                                SimReceipt {
                                    issued_at_ms,
                                    binding,
                                    response: outcome.clone(),
                                },
                            );
                            outcome
                        }
                    }
                };

                if let Some(cap) = string_member(step, "capture_message_id").and_then(|s| s.to_utf8().ok()) {
                    captured_ids.insert(cap, resp.message_id.clone().expect("expected message_id to capture"));
                }

                if let Some(exp) = member(step, "expect_response") {
                    assert_eq!(
                        resp.status,
                        string_member(exp, "status").unwrap().to_utf8().unwrap(),
                        "{} step {step_idx} status mismatch",
                        path.display()
                    );
                    if let Some(code) = string_member(exp, "code").and_then(|s| s.to_utf8().ok()) {
                        assert_eq!(resp.code.as_deref(), Some(code.as_str()));
                    }
                    if let Some(eff) = string_member(exp, "effect").and_then(|s| s.to_utf8().ok()) {
                        assert_eq!(resp.effect.as_deref(), Some(eff.as_str()));
                    }
                    if let Some(idx) = member(exp, "index").and_then(value_int) {
                        assert_eq!(resp.index, Some(idx as usize));
                    }
                    if let Some(Value::Bool(rep)) = member(exp, "replayed") {
                        assert_eq!(resp.replayed, Some(*rep));
                    }
                    if let Some(mid_ref) = string_member(exp, "message_id").and_then(|s| s.to_utf8().ok()) {
                        let expected_mid = captured_ids.get(&mid_ref).expect("captured message id");
                        assert_eq!(resp.message_id.as_deref(), Some(expected_mid.as_str()));
                    }
                    if let Some(exp_step) = member(exp, "step") {
                        let actual = resp.step.as_ref().expect("expected step result");
                        assert_eq!(actual.matched, value_int(member(exp_step, "matched").unwrap()).unwrap() as usize);
                        assert_eq!(Value::Bool(actual.more), *member(exp_step, "more").unwrap());
                        assert_eq!(
                            actual.last.as_deref(),
                            string_member(exp_step, "last").and_then(|s| s.to_utf8().ok()).as_deref()
                        );
                    }
                }

                if let Some(exp_state) = member(step, "expect_state") {
                    if let Some(ws) = string_member(exp_state, "week_status").and_then(|s| s.to_utf8().ok()) {
                        let week1 = tables["weeks"].iter().find(|r| r.id == "week-1").unwrap();
                        assert_eq!(week1.fields["status"].as_str_utf8().as_deref(), Some(ws.as_str()));
                    }
                    if let Some(locked) = member(exp_state, "locked_entries").and_then(array_items) {
                        let expected: Vec<String> = locked.iter().map(|v| v.as_str_utf8().unwrap()).collect();
                        let actual: Vec<String> = tables["entries"]
                            .iter()
                            .filter(|r| r.fields.get("locked") == Some(&Value::Bool(true)))
                            .map(|r| r.id.clone())
                            .collect();
                        assert_eq!(actual, expected);
                    }
                    if let Some(oc) = member(exp_state, "outbox_count").and_then(value_int) {
                        assert_eq!(outbox.len(), oc as usize);
                    }
                    if let Some(mid_ref) = string_member(exp_state, "outbox_message_id").and_then(|s| s.to_utf8().ok()) {
                        let expected_mid = captured_ids.get(&mid_ref).expect("captured message id");
                        assert!(outbox.iter().any(|m| m.message_id == *expected_mid && !m.channel.is_empty()));
                    }
                }
            }
        }
    }

    #[test]
    fn actions_tx_conformance_fixtures_pass() {
        let dir = fixtures_dir();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .expect("fixtures/actions-tx dir")
            .filter_map(|e| {
                let p = e.ok()?.path();
                (p.extension().and_then(|x| x.to_str()) == Some("json")).then_some(p)
            })
            .collect();
        files.sort();
        assert!(files.len() >= 4, "expected at least 4 actions-tx fixtures");
        for file in files {
            run_fixture_file(&file);
        }
    }
}
