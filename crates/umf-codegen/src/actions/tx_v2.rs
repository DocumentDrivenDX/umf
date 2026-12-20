// SPDX-License-Identifier: MIT OR Apache-2.0
//! Portable validation and admission rules for `umf.actions.tx/2` (CONTRACT-911),
//! `umf.actions.sets/1` (CONTRACT-912), `umf.actions.emit/1` (CONTRACT-913),
//! `umf.actions.insert/1`, `umf.actions.read/1`, `umf.actions.patch/1`,
//! and `umf.actions.merge/1`.

use std::collections::BTreeSet;

use sha2::{Digest, Sha256};
use umf_core::{EngineError, Utf16, Value};

use crate::value::{array_items, member, object_members, string_member};

/// Transactional action execution protocol v2.
pub const PROFILE_TX_V2: &str = "umf.actions.tx/2";
/// Set-selecting action effects (`set`, `delete`, `assert`).
pub const PROFILE_SETS_V1: &str = "umf.actions.sets/1";
/// Transactional outbox publication effect (`emit`).
pub const PROFILE_EMIT_V1: &str = "umf.actions.emit/1";
/// Batch insert effect (`insert`).
pub const PROFILE_INSERT_V1: &str = "umf.actions.insert/1";
/// Bounded query and declared read effects (`select`, `read`).
pub const PROFILE_READ_V1: &str = "umf.actions.read/1";
/// In-place JSON document field patch effect (`patch`).
pub const PROFILE_PATCH_V1: &str = "umf.actions.patch/1";
/// Monotonic field merge rules (`add_only`, `non_decreasing`, `override_merge`).
pub const PROFILE_MERGE_V1: &str = "umf.actions.merge/1";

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

/// Validate capability admission for an action against an executor (`CONTRACT-911` / `912` / `913`
/// and extended portable action profiles).
pub fn check_executor_admission(
    executor: &ExecutorCapabilities,
    action: &ActionRequirements,
) -> Result<(), EngineError> {
    for ext_profile in [
        PROFILE_SETS_V1,
        PROFILE_EMIT_V1,
        PROFILE_INSERT_V1,
        PROFILE_READ_V1,
        PROFILE_PATCH_V1,
        PROFILE_MERGE_V1,
    ] {
        if action.profiles.contains(ext_profile) && !action.profiles.contains(PROFILE_TX_V2) {
            return Err(err(
                "TX2_ADMISSION_REFUSED",
                "/profiles",
                &format!("{ext_profile} requires {PROFILE_TX_V2}"),
            ));
        }
    }
    if action.profiles.contains(PROFILE_READ_V1) && !action.profiles.contains(PROFILE_SETS_V1) {
        return Err(err(
            "TX2_ADMISSION_REFUSED",
            "/profiles",
            "umf.actions.read/1 requires umf.actions.sets/1",
        ));
    }
    if (action.uses_emit || action.profiles.contains(PROFILE_EMIT_V1))
        && action.caller_key != CallerKeyPolicy::Required
    {
        return Err(err(
            "TX2_ADMISSION_REFUSED",
            "/caller_key",
            "emit effects require a caller key",
        ));
    }
    if (action.uses_emit || action.profiles.contains(PROFILE_EMIT_V1))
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

pub(super) const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

fn value_int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) if n.fract() == 0.0 && n.abs() <= MAX_SAFE_INTEGER as f64 => {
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
        "not" => validate_predicate_structure(arg, &format!("{path}/not"), depth + 1),
        "is_null" | "not_null" => {
            let Some(field) = arg.as_str_utf8() else {
                return Err(err(
                    "SETS_PREDICATE_SYNTAX",
                    path,
                    "null predicate requires a field name string",
                ));
            };
            if !is_valid_id(&field) {
                return Err(err("SETS_PREDICATE_SYNTAX", path, "invalid field identifier"));
            }
            Ok(())
        }
        "exists" => {
            let Some(entries) = object_members(arg) else {
                return Err(err(
                    "SETS_PREDICATE_SYNTAX",
                    &format!("{path}/exists"),
                    "exists requires a lookup object with in and match",
                ));
            };
            let mut has_in = false;
            let mut has_match = false;
            for (k, v) in entries {
                let key = k
                    .to_utf8()
                    .map_err(|_| err("SETS_PREDICATE_SYNTAX", path, "invalid exists key"))?;
                match key.as_str() {
                    "in" => {
                        let Some(record) = v.as_str_utf8() else {
                            return Err(err(
                                "SETS_PREDICATE_SYNTAX",
                                &format!("{path}/exists/in"),
                                "exists.in must be a record identifier string",
                            ));
                        };
                        if !is_valid_id(&record) {
                            return Err(err(
                                "SETS_PREDICATE_SYNTAX",
                                &format!("{path}/exists/in"),
                                "invalid record identifier in exists.in",
                            ));
                        }
                        has_in = true;
                    }
                    "match" => {
                        let Some(match_entries) = object_members(v) else {
                            return Err(err(
                                "SETS_PREDICATE_SYNTAX",
                                &format!("{path}/exists/match"),
                                "exists.match must be a non-empty object",
                            ));
                        };
                        if match_entries.is_empty() {
                            return Err(err(
                                "SETS_PREDICATE_SYNTAX",
                                &format!("{path}/exists/match"),
                                "exists.match must be non-empty",
                            ));
                        }
                        for (mk, _) in match_entries {
                            let mkey = mk.to_utf8().map_err(|_| {
                                err(
                                    "SETS_PREDICATE_SYNTAX",
                                    &format!("{path}/exists/match"),
                                    "invalid field name in exists.match",
                                )
                            })?;
                            if !is_valid_id(&mkey) {
                                return Err(err(
                                    "SETS_PREDICATE_SYNTAX",
                                    &format!("{path}/exists/match"),
                                    "invalid field identifier in exists.match",
                                ));
                            }
                        }
                        has_match = true;
                    }
                    "where" => {
                        validate_predicate_structure(
                            v,
                            &format!("{path}/exists/where"),
                            depth + 1,
                        )?;
                    }
                    other => {
                        return Err(err(
                            "SETS_PREDICATE_SYNTAX",
                            &format!("{path}/exists"),
                            &format!("unsupported key {other} in exists lookup"),
                        ));
                    }
                }
            }
            if !has_in {
                return Err(err(
                    "SETS_PREDICATE_SYNTAX",
                    &format!("{path}/exists"),
                    "exists requires in record identifier",
                ));
            }
            if !has_match {
                return Err(err(
                    "SETS_PREDICATE_SYNTAX",
                    &format!("{path}/exists"),
                    "exists requires a non-empty match map",
                ));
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

fn collect_predicate_fields(pred: &Value, fields: &mut BTreeSet<String>) -> bool {
    let Some(members) = object_members(pred) else {
        return false;
    };
    if members.len() != 1 {
        return false;
    }
    let Ok(op) = members[0].0.to_utf8() else {
        return false;
    };
    let arg = &members[0].1;
    match op.as_str() {
        "eq" | "ne" | "lt" | "lte" | "gt" | "gte" | "contains" | "in" => {
            let Some(field) = array_items(arg).and_then(|p| p.first()).and_then(|v| v.as_str_utf8())
            else {
                return false;
            };
            fields.insert(field);
            true
        }
        "is_null" | "not_null" => {
            let Some(field) = arg.as_str_utf8() else {
                return false;
            };
            fields.insert(field);
            true
        }
        "not" => collect_predicate_fields(arg, fields),
        "and" | "or" => array_items(arg)
            .is_some_and(|terms| terms.iter().all(|t| collect_predicate_fields(t, fields))),
        // Cross-record exists cannot be satisfied by a single-table covering index alone.
        "exists" => false,
        _ => false,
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

fn validate_expect_block(
    expect: &Value,
    on_limit: &str,
    limit: Option<i64>,
    code: &str,
    path: &str,
) -> Result<(), EngineError> {
    let Some(entries) = object_members(expect) else {
        return Err(err(code, &format!("{path}/expect"), "expect must be an object"));
    };
    for (k, _) in entries {
        let key = k
            .to_utf8()
            .map_err(|_| err(code, &format!("{path}/expect"), "invalid expect key"))?;
        if !matches!(key.as_str(), "min" | "max" | "on_unmet") {
            return Err(err(
                code,
                &format!("{path}/expect"),
                &format!("unsupported expect property {key}"),
            ));
        }
    }
    if let Some(on_unmet) = member(expect, "on_unmet") {
        let Some(mode) = on_unmet.as_str_utf8() else {
            return Err(err(
                code,
                &format!("{path}/expect/on_unmet"),
                "expect.on_unmet must be reject or report",
            ));
        };
        if mode != "reject" && mode != "report" {
            return Err(err(
                code,
                &format!("{path}/expect/on_unmet"),
                "expect.on_unmet must be reject or report",
            ));
        }
    }
    let min = member(expect, "min").map(value_int);
    let max = member(expect, "max").map(value_int);
    if min.is_none() && max.is_none() {
        return Err(err(code, path, "expect must set min, max, or both"));
    }
    let min_val = match min {
        Some(Some(n)) if n >= 0 => Some(n),
        Some(_) => return Err(err(code, path, "expect.min must be a non-negative integer")),
        None => None,
    };
    let max_val = match max {
        Some(Some(n)) if n >= 0 => Some(n),
        Some(_) => return Err(err(code, path, "expect.max must be a non-negative integer")),
        None => None,
    };
    if let (Some(lo), Some(hi)) = (min_val, max_val) {
        if lo > hi {
            return Err(err(code, path, "expect.min must not exceed expect.max"));
        }
    }
    if on_limit == "step" {
        let cap = limit.unwrap_or(0);
        if min_val.is_some_and(|n| n > cap) || max_val.is_some_and(|n| n > cap) {
            return Err(err(
                code,
                path,
                "on_limit: step requires expect bounds to be at most limit",
            ));
        }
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

    if let Some(ov) = member(effect, "override_merge") {
        if kind != "set" {
            return Err(err(
                "SETS_EFFECT_INVALID",
                &format!("{path}/override_merge"),
                "override_merge is only valid on set effects",
            ));
        }
        if !matches!(ov, Value::Bool(_)) {
            return Err(err(
                "SETS_EFFECT_INVALID",
                &format!("{path}/override_merge"),
                "override_merge must be a boolean",
            ));
        }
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
        validate_expect_block(expect, &on_limit, limit, "SETS_EFFECT_INVALID", path)?;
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

/// Validate a batch `insert` effect against `umf.actions.insert/1`.
pub fn validate_insert_effect(
    effect: &Value,
    allow_merge: bool,
    path: &str,
) -> Result<(), EngineError> {
    if string_member(effect, "kind").and_then(|s| s.to_utf8().ok()).as_deref() != Some("insert") {
        return Err(err("INSERT_EFFECT_INVALID", path, "expected kind insert"));
    }
    let record = string_member(effect, "record")
        .and_then(|s| s.to_utf8().ok())
        .ok_or_else(|| err("INSERT_EFFECT_INVALID", &format!("{path}/record"), "insert missing record"))?;
    if !is_valid_id(&record) {
        return Err(err(
            "INSERT_EFFECT_INVALID",
            &format!("{path}/record"),
            "insert record must be a valid identifier",
        ));
    }
    let Some(rows) = member(effect, "rows").and_then(array_items) else {
        return Err(err(
            "INSERT_EFFECT_INVALID",
            &format!("{path}/rows"),
            "insert rows must be a non-empty array",
        ));
    };
    if rows.is_empty() || rows.len() > 1000 {
        return Err(err(
            "INSERT_EFFECT_INVALID",
            &format!("{path}/rows"),
            "insert rows must contain between 1 and 1000 objects",
        ));
    }
    for (idx, row) in rows.iter().enumerate() {
        let Some(entries) = object_members(row) else {
            return Err(err(
                "INSERT_EFFECT_INVALID",
                &format!("{path}/rows/{idx}"),
                "each insert row must be a non-empty object",
            ));
        };
        if entries.is_empty() {
            return Err(err(
                "INSERT_EFFECT_INVALID",
                &format!("{path}/rows/{idx}"),
                "insert row must not be empty",
            ));
        }
        for (k, _) in entries {
            let key = k.to_utf8().map_err(|_| {
                err(
                    "INSERT_EFFECT_INVALID",
                    &format!("{path}/rows/{idx}"),
                    "invalid field name in insert row",
                )
            })?;
            if !is_valid_id(&key) {
                return Err(err(
                    "INSERT_EFFECT_INVALID",
                    &format!("{path}/rows/{idx}"),
                    "insert row field names must be valid identifiers",
                ));
            }
        }
    }
    if let Some(on_conflict) = member(effect, "on_conflict") {
        let Some(mode) = on_conflict.as_str_utf8() else {
            return Err(err(
                "INSERT_EFFECT_INVALID",
                &format!("{path}/on_conflict"),
                "on_conflict must be reject, skip, update, or merge",
            ));
        };
        match mode.as_str() {
            "reject" | "skip" | "update" => {}
            "merge" => {
                if !allow_merge {
                    return Err(err(
                        "INSERT_MERGE_NOT_ALLOWED",
                        &format!("{path}/on_conflict"),
                        "on_conflict: merge requires umf.actions.merge/1",
                    ));
                }
            }
            _ => {
                return Err(err(
                    "INSERT_EFFECT_INVALID",
                    &format!("{path}/on_conflict"),
                    "on_conflict must be reject, skip, update, or merge",
                ));
            }
        }
    }
    Ok(())
}

/// Validate a bounded `select` effect against `umf.actions.read/1`.
pub fn validate_select_effect(
    effect: &Value,
    indexed_fields: &BTreeSet<String>,
    path: &str,
) -> Result<(), EngineError> {
    if string_member(effect, "kind").and_then(|s| s.to_utf8().ok()).as_deref() != Some("select") {
        return Err(err("READ_EFFECT_INVALID", path, "expected kind select"));
    }
    let record = string_member(effect, "record")
        .and_then(|s| s.to_utf8().ok())
        .ok_or_else(|| err("READ_EFFECT_INVALID", &format!("{path}/record"), "select missing record"))?;
    if !is_valid_id(&record) {
        return Err(err(
            "READ_EFFECT_INVALID",
            &format!("{path}/record"),
            "select record must be a valid identifier",
        ));
    }
    let limit = member(effect, "limit")
        .and_then(value_int)
        .ok_or_else(|| err("READ_EFFECT_INVALID", &format!("{path}/limit"), "select requires an integer limit"))?;
    if !(1..=1000).contains(&limit) {
        return Err(err(
            "READ_EFFECT_INVALID",
            &format!("{path}/limit"),
            "select limit must be between 1 and 1000",
        ));
    }

    let mut selected_fields: Vec<String> = Vec::new();
    if let Some(fields_val) = member(effect, "fields") {
        let Some(items) = array_items(fields_val) else {
            return Err(err(
                "READ_EFFECT_INVALID",
                &format!("{path}/fields"),
                "select fields must be an array of field identifiers",
            ));
        };
        for item in items {
            let Some(name) = item.as_str_utf8() else {
                return Err(err(
                    "READ_EFFECT_INVALID",
                    &format!("{path}/fields"),
                    "select field entry must be a string",
                ));
            };
            if !is_valid_id(&name) {
                return Err(err(
                    "READ_EFFECT_INVALID",
                    &format!("{path}/fields"),
                    "select field name must be a valid identifier",
                ));
            }
            selected_fields.push(name);
        }
    }

    let mut aggregate_aliases: Vec<String> = Vec::new();
    let mut aggregate_referenced_fields: BTreeSet<String> = BTreeSet::new();
    if let Some(agg_val) = member(effect, "aggregate") {
        let Some(entries) = object_members(agg_val) else {
            return Err(err(
                "READ_EFFECT_INVALID",
                &format!("{path}/aggregate"),
                "select aggregate must be an object",
            ));
        };
        for (k, v) in entries {
            let alias = k.to_utf8().map_err(|_| {
                err("READ_EFFECT_INVALID", &format!("{path}/aggregate"), "invalid aggregate alias")
            })?;
            if !is_valid_id(&alias) {
                return Err(err(
                    "READ_EFFECT_INVALID",
                    &format!("{path}/aggregate"),
                    "aggregate alias must be a valid identifier",
                ));
            }
            if v.as_str_utf8().as_deref() == Some("count") {
                aggregate_aliases.push(alias);
                continue;
            }
            let Some(spec_entries) = object_members(v) else {
                return Err(err(
                    "READ_EFFECT_INVALID",
                    &format!("{path}/aggregate/{alias}"),
                    "aggregate spec must be \"count\" or a single-operator object",
                ));
            };
            if spec_entries.len() != 1 {
                return Err(err(
                    "READ_EFFECT_INVALID",
                    &format!("{path}/aggregate/{alias}"),
                    "aggregate spec object must have exactly one operator",
                ));
            }
            let op = spec_entries[0].0.to_utf8().map_err(|_| {
                err(
                    "READ_EFFECT_INVALID",
                    &format!("{path}/aggregate/{alias}"),
                    "invalid aggregate operator",
                )
            })?;
            let arg = &spec_entries[0].1;
            match op.as_str() {
                "sum" | "avg" | "min" | "max" => {
                    let Some(field) = arg.as_str_utf8() else {
                        return Err(err(
                            "READ_EFFECT_INVALID",
                            &format!("{path}/aggregate/{alias}"),
                            "aggregate operator requires a field identifier string",
                        ));
                    };
                    if !is_valid_id(&field) {
                        return Err(err(
                            "READ_EFFECT_INVALID",
                            &format!("{path}/aggregate/{alias}"),
                            "invalid field identifier in aggregate",
                        ));
                    }
                    aggregate_referenced_fields.insert(field);
                }
                "percentile" => {
                    let Some(pair) = array_items(arg) else {
                        return Err(err(
                            "READ_EFFECT_INVALID",
                            &format!("{path}/aggregate/{alias}"),
                            "percentile requires [field, quantile]",
                        ));
                    };
                    if pair.len() != 2 {
                        return Err(err(
                            "READ_EFFECT_INVALID",
                            &format!("{path}/aggregate/{alias}"),
                            "percentile requires [field, quantile]",
                        ));
                    }
                    let Some(field) = pair[0].as_str_utf8() else {
                        return Err(err(
                            "READ_EFFECT_INVALID",
                            &format!("{path}/aggregate/{alias}"),
                            "percentile field must be a string",
                        ));
                    };
                    if !is_valid_id(&field) {
                        return Err(err(
                            "READ_EFFECT_INVALID",
                            &format!("{path}/aggregate/{alias}"),
                            "invalid field identifier in percentile",
                        ));
                    }
                    let valid_q = matches!(
                        pair[1],
                        Value::Number(q) if q.is_finite() && (0.0..=1.0).contains(&q)
                    );
                    if !valid_q {
                        return Err(err(
                            "READ_EFFECT_INVALID",
                            &format!("{path}/aggregate/{alias}"),
                            "percentile quantile must be a number in 0.0..=1.0",
                        ));
                    }
                    aggregate_referenced_fields.insert(field);
                }
                other => {
                    return Err(err(
                        "READ_EFFECT_INVALID",
                        &format!("{path}/aggregate/{alias}"),
                        &format!("unsupported aggregate operator {other}"),
                    ));
                }
            }
            aggregate_aliases.push(alias);
        }
    }

    let mut group_by_fields: Vec<String> = Vec::new();
    if let Some(group_val) = member(effect, "group_by") {
        let Some(items) = array_items(group_val) else {
            return Err(err(
                "READ_EFFECT_INVALID",
                &format!("{path}/group_by"),
                "group_by must be an array of field identifiers",
            ));
        };
        for item in items {
            let Some(name) = item.as_str_utf8() else {
                return Err(err(
                    "READ_EFFECT_INVALID",
                    &format!("{path}/group_by"),
                    "group_by entry must be a string",
                ));
            };
            if !is_valid_id(&name) {
                return Err(err(
                    "READ_EFFECT_INVALID",
                    &format!("{path}/group_by"),
                    "group_by field name must be a valid identifier",
                ));
            }
            group_by_fields.push(name);
        }
    }

    let has_fields = !selected_fields.is_empty();
    let has_aggregate = !aggregate_aliases.is_empty();
    if has_fields == has_aggregate {
        return Err(err(
            "READ_EFFECT_INVALID",
            path,
            "select must specify non-empty fields or non-empty aggregate, not both",
        ));
    }
    if has_fields && !group_by_fields.is_empty() {
        return Err(err(
            "READ_EFFECT_INVALID",
            &format!("{path}/group_by"),
            "group_by is only valid with aggregate",
        ));
    }

    let output_names: BTreeSet<String> = if has_fields {
        selected_fields.iter().cloned().collect()
    } else {
        group_by_fields
            .iter()
            .cloned()
            .chain(aggregate_aliases.iter().cloned())
            .collect()
    };

    if let Some(order_val) = member(effect, "order_by") {
        let Some(items) = array_items(order_val) else {
            return Err(err(
                "READ_EFFECT_INVALID",
                &format!("{path}/order_by"),
                "order_by must be an array of {field, desc?} objects",
            ));
        };
        for (idx, item) in items.iter().enumerate() {
            let Some(field) = string_member(item, "field").and_then(|s| s.to_utf8().ok()) else {
                return Err(err(
                    "READ_EFFECT_INVALID",
                    &format!("{path}/order_by/{idx}"),
                    "order_by entry missing field",
                ));
            };
            if !output_names.contains(&field) {
                return Err(err(
                    "READ_EFFECT_INVALID",
                    &format!("{path}/order_by/{idx}"),
                    "order_by field must appear in select output",
                ));
            }
            if let Some(desc) = member(item, "desc") {
                if !matches!(desc, Value::Bool(_)) {
                    return Err(err(
                        "READ_EFFECT_INVALID",
                        &format!("{path}/order_by/{idx}/desc"),
                        "order_by.desc must be a boolean",
                    ));
                }
            }
        }
    }

    if let Some(where_pred) = member(effect, "where") {
        validate_predicate_structure(where_pred, &format!("{path}/where"), 0)?;
        if !has_top_level_indexed_access(where_pred, indexed_fields) {
            if has_fields {
                return Err(err(
                    "SETS_INDEX_REQUIRED",
                    &format!("{path}/where"),
                    "select where must contain a top-level conjunctive eq, in, or contains term on a key or indexed field",
                ));
            }
            let mut read_cols: BTreeSet<String> = group_by_fields
                .iter()
                .cloned()
                .chain(aggregate_referenced_fields.iter().cloned())
                .collect();
            let covered = collect_predicate_fields(where_pred, &mut read_cols)
                && read_cols.iter().all(|c| indexed_fields.contains(c));
            if !covered {
                return Err(err(
                    "SETS_INDEX_REQUIRED",
                    &format!("{path}/where"),
                    "aggregate select without indexed access term must be covered by indexed fields",
                ));
            }
        }
    } else if has_fields {
        return Err(err(
            "SETS_INDEX_REQUIRED",
            path,
            "row-returning select requires a where predicate with indexed access",
        ));
    } else {
        let covered = group_by_fields
            .iter()
            .chain(aggregate_referenced_fields.iter())
            .all(|c| indexed_fields.contains(c));
        if !covered {
            return Err(err(
                "SETS_INDEX_REQUIRED",
                path,
                "aggregate select without where must only reference indexed fields",
            ));
        }
    }

    Ok(())
}

/// Validate a declared `read` invocation effect against `umf.actions.read/1`.
pub fn validate_read_effect(effect: &Value, path: &str) -> Result<(), EngineError> {
    if string_member(effect, "kind").and_then(|s| s.to_utf8().ok()).as_deref() != Some("read") {
        return Err(err("READ_EFFECT_INVALID", path, "expected kind read"));
    }
    let name = string_member(effect, "name")
        .and_then(|s| s.to_utf8().ok())
        .ok_or_else(|| err("READ_EFFECT_INVALID", &format!("{path}/name"), "read missing name"))?;
    if !is_valid_id(&name) {
        return Err(err(
            "READ_EFFECT_INVALID",
            &format!("{path}/name"),
            "read name must be a valid identifier",
        ));
    }
    let version = member(effect, "version")
        .and_then(value_int)
        .ok_or_else(|| err("READ_EFFECT_INVALID", &format!("{path}/version"), "read missing integer version"))?;
    if version < 1 {
        return Err(err(
            "READ_EFFECT_INVALID",
            &format!("{path}/version"),
            "read version must be >= 1",
        ));
    }
    if let Some(params) = member(effect, "params") {
        let Some(entries) = object_members(params) else {
            return Err(err(
                "READ_EFFECT_INVALID",
                &format!("{path}/params"),
                "read params must be an object",
            ));
        };
        for (k, _) in entries {
            let key = k.to_utf8().map_err(|_| {
                err("READ_EFFECT_INVALID", &format!("{path}/params"), "invalid param key")
            })?;
            if !is_valid_id(&key) {
                return Err(err(
                    "READ_EFFECT_INVALID",
                    &format!("{path}/params"),
                    "read param keys must be valid identifiers",
                ));
            }
        }
    }
    Ok(())
}

fn is_valid_json_pointer(ptr: &str) -> bool {
    let Some(rest) = ptr.strip_prefix('/') else {
        return false;
    };
    if rest.is_empty() {
        return false;
    }
    for segment in rest.split('/') {
        if segment.is_empty() {
            return false;
        }
        let mut chars = segment.chars();
        while let Some(c) = chars.next() {
            if c == '~' {
                match chars.next() {
                    Some('0' | '1') => {}
                    _ => return false,
                }
            }
        }
    }
    true
}

/// Validate a JSON field `patch` effect against `umf.actions.patch/1`.
pub fn validate_patch_effect(
    effect: &Value,
    indexed_fields: &BTreeSet<String>,
    path: &str,
) -> Result<(), EngineError> {
    if string_member(effect, "kind").and_then(|s| s.to_utf8().ok()).as_deref() != Some("patch") {
        return Err(err("PATCH_EFFECT_INVALID", path, "expected kind patch"));
    }
    let record = string_member(effect, "record")
        .and_then(|s| s.to_utf8().ok())
        .ok_or_else(|| err("PATCH_EFFECT_INVALID", &format!("{path}/record"), "patch missing record"))?;
    if !is_valid_id(&record) {
        return Err(err(
            "PATCH_EFFECT_INVALID",
            &format!("{path}/record"),
            "patch record must be a valid identifier",
        ));
    }
    let field = string_member(effect, "field")
        .and_then(|s| s.to_utf8().ok())
        .ok_or_else(|| err("PATCH_EFFECT_INVALID", &format!("{path}/field"), "patch missing field"))?;
    if !is_valid_id(&field) {
        return Err(err(
            "PATCH_EFFECT_INVALID",
            &format!("{path}/field"),
            "patch field must be a valid identifier",
        ));
    }

    let has_key = member(effect, "key").is_some();
    let has_where = member(effect, "where").is_some();
    if has_key == has_where {
        return Err(err(
            "PATCH_EFFECT_INVALID",
            path,
            "patch effect must specify exactly one of key or where",
        ));
    }

    let limit = match member(effect, "limit") {
        Some(v) => {
            if has_key {
                return Err(err(
                    "PATCH_EFFECT_INVALID",
                    path,
                    "key-addressed patch effect must not carry limit",
                ));
            }
            let n = value_int(v)
                .ok_or_else(|| err("PATCH_EFFECT_INVALID", path, "limit must be an integer"))?;
            if !(1..=1000).contains(&n) {
                return Err(err(
                    "PATCH_EFFECT_INVALID",
                    path,
                    "limit must be between 1 and 1000",
                ));
            }
            Some(n)
        }
        None => {
            if has_where {
                return Err(err(
                    "PATCH_EFFECT_INVALID",
                    path,
                    "where-addressed patch effect requires limit",
                ));
            }
            None
        }
    };

    let on_limit = match string_member(effect, "on_limit").and_then(|s| s.to_utf8().ok()) {
        Some(mode) => {
            if has_key {
                return Err(err(
                    "PATCH_EFFECT_INVALID",
                    path,
                    "on_limit is only valid on where-addressed patch effects",
                ));
            }
            if mode != "reject" && mode != "step" {
                return Err(err(
                    "PATCH_EFFECT_INVALID",
                    path,
                    "on_limit must be reject or step",
                ));
            }
            mode
        }
        None => "reject".to_string(),
    };

    if let Some(where_pred) = member(effect, "where") {
        validate_sets_where(where_pred, indexed_fields, &format!("{path}/where"))?;
    }

    if let Some(expect) = member(effect, "expect") {
        validate_expect_block(expect, &on_limit, limit, "PATCH_EFFECT_INVALID", path)?;
    }

    let Some(ops) = member(effect, "ops").and_then(array_items) else {
        return Err(err(
            "PATCH_EFFECT_INVALID",
            &format!("{path}/ops"),
            "patch requires a non-empty ops array",
        ));
    };
    if ops.is_empty() {
        return Err(err(
            "PATCH_EFFECT_INVALID",
            &format!("{path}/ops"),
            "patch ops must be non-empty",
        ));
    }

    for (idx, op) in ops.iter().enumerate() {
        let op_path = format!("{path}/ops/{idx}");
        let Some(entries) = object_members(op) else {
            return Err(err("PATCH_EFFECT_INVALID", &op_path, "patch op must be an object"));
        };
        let keys: BTreeSet<String> = entries
            .iter()
            .map(|(k, _)| {
                k.to_utf8()
                    .map_err(|_| err("PATCH_EFFECT_INVALID", &op_path, "invalid patch op key"))
            })
            .collect::<Result<_, _>>()?;
        if keys.contains("set") {
            if keys.len() != 2 || !keys.contains("value") {
                return Err(err(
                    "PATCH_EFFECT_INVALID",
                    &op_path,
                    "set patch op requires exactly set and value",
                ));
            }
            let ptr = string_member(op, "set")
                .and_then(|s| s.to_utf8().ok())
                .unwrap_or_default();
            if !is_valid_json_pointer(&ptr) {
                return Err(err(
                    "PATCH_EFFECT_INVALID",
                    &op_path,
                    "set patch pointer must be a valid non-empty JSON pointer starting with /",
                ));
            }
        } else if keys.contains("remove") {
            if keys.len() != 1 {
                return Err(err(
                    "PATCH_EFFECT_INVALID",
                    &op_path,
                    "remove patch op requires only remove",
                ));
            }
            let ptr = string_member(op, "remove")
                .and_then(|s| s.to_utf8().ok())
                .unwrap_or_default();
            if !is_valid_json_pointer(&ptr) {
                return Err(err(
                    "PATCH_EFFECT_INVALID",
                    &op_path,
                    "remove patch pointer must be a valid non-empty JSON pointer starting with /",
                ));
            }
        } else if keys.contains("append") {
            let allowed = keys.iter().all(|k| matches!(k.as_str(), "append" | "value" | "keep_last"));
            if !allowed || !keys.contains("value") {
                return Err(err(
                    "PATCH_EFFECT_INVALID",
                    &op_path,
                    "append patch op requires append, value, and optional keep_last",
                ));
            }
            let ptr = string_member(op, "append")
                .and_then(|s| s.to_utf8().ok())
                .unwrap_or_default();
            if !is_valid_json_pointer(&ptr) {
                return Err(err(
                    "PATCH_EFFECT_INVALID",
                    &op_path,
                    "append patch pointer must be a valid non-empty JSON pointer starting with /",
                ));
            }
            if let Some(kl) = member(op, "keep_last") {
                match value_int(kl) {
                    Some(n) if n >= 1 => {}
                    _ => {
                        return Err(err(
                            "PATCH_EFFECT_INVALID",
                            &format!("{op_path}/keep_last"),
                            "keep_last must be a positive integer",
                        ));
                    }
                }
            }
        } else if keys.contains("replace") {
            if keys.len() != 1 {
                return Err(err(
                    "PATCH_EFFECT_INVALID",
                    &op_path,
                    "replace patch op requires only replace",
                ));
            }
        } else {
            return Err(err(
                "PATCH_EFFECT_INVALID",
                &op_path,
                "patch op must be one of set, remove, append, or replace",
            ));
        }
    }

    Ok(())
}

/// Validate a field merge rule declaration against `umf.actions.merge/1`.
///
/// - `add_only` is valid only on `text_set` / `set` fields.
/// - `non_decreasing` is valid only on `int`, `integer`, `float`, or `timestamp` fields.
pub fn validate_merge_rule(field_type: &str, rule: &str, path: &str) -> Result<(), EngineError> {
    match rule {
        "add_only" => {
            if matches!(field_type, "text_set" | "set") {
                Ok(())
            } else {
                Err(err(
                    "MERGE_RULE_INCOMPATIBLE",
                    path,
                    &format!("add_only merge rule is only valid on text_set/set fields, not {field_type}"),
                ))
            }
        }
        "non_decreasing" => {
            if matches!(field_type, "int" | "integer" | "float" | "number" | "timestamp") {
                Ok(())
            } else {
                Err(err(
                    "MERGE_RULE_INCOMPATIBLE",
                    path,
                    &format!(
                        "non_decreasing merge rule is only valid on int/integer/float/number/timestamp fields, not {field_type}"
                    ),
                ))
            }
        }
        other => Err(err(
            "MERGE_RULE_INVALID",
            path,
            &format!("unsupported merge rule {other}"),
        )),
    }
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
        /// Typed row identity: string, integer, or composite-key object.
        /// Integer `42` and string `"42"` are distinct rows and cursors.
        id: Value,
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
        last: Value,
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
        results: Vec<serde_json::Value>,
    }

    #[derive(Clone, Debug)]
    struct SimReceipt {
        issued_at_ms: i64,
        binding: String,
        response: SimResponse,
    }

    fn umf_to_json(v: &Value) -> serde_json::Value {
        match v {
            Value::Null => serde_json::Value::Null,
            Value::Bool(b) => serde_json::Value::Bool(*b),
            Value::Number(n) => {
                if n.fract() == 0.0 && *n >= i64::MIN as f64 && *n <= i64::MAX as f64 {
                    serde_json::Value::Number((*n as i64).into())
                } else {
                    serde_json::Number::from_f64(*n)
                        .map(serde_json::Value::Number)
                        .unwrap_or(serde_json::Value::Null)
                }
            }
            Value::String(s) => serde_json::Value::String(s.to_utf8().unwrap()),
            Value::Array(items) => serde_json::Value::Array(items.iter().map(umf_to_json).collect()),
            Value::Object(entries) => {
                let mut m = serde_json::Map::new();
                for (k, val) in entries {
                    m.insert(k.to_utf8().unwrap(), umf_to_json(val));
                }
                serde_json::Value::Object(m)
            }
        }
    }

    fn json_to_umf(v: &serde_json::Value) -> Value {
        let s = serde_json::to_string(v).unwrap();
        parse_json(&s)
    }

    /// Type discriminant used for the deterministic total order over typed row
    /// identities: null < bool < number < string < array/object.
    fn id_rank(v: &Value) -> u8 {
        match v {
            Value::Null => 0,
            Value::Bool(_) => 1,
            Value::Number(_) => 2,
            Value::String(_) => 3,
            Value::Array(_) | Value::Object(_) => 4,
        }
    }

    /// Renders a value as canonical JSON with object members sorted by key, so
    /// composite-key bindings and comparisons do not depend on member order.
    fn sort_json_members(v: &serde_json::Value) -> serde_json::Value {
        match v {
            serde_json::Value::Object(map) => {
                let mut sorted: Vec<(String, serde_json::Value)> = map
                    .iter()
                    .map(|(k, val)| (k.clone(), sort_json_members(val)))
                    .collect();
                sorted.sort_by(|a, b| a.0.cmp(&b.0));
                serde_json::Value::Object(sorted.into_iter().collect())
            }
            serde_json::Value::Array(items) => {
                serde_json::Value::Array(items.iter().map(sort_json_members).collect())
            }
            other => other.clone(),
        }
    }

    /// Total order over typed row identities (CONTRACT-911 step continuation):
    /// numbers compare numerically, strings lexicographically, composite keys by
    /// canonical JSON; values of different kinds never compare equal, and integer
    /// `42` never equals or orders like string `"42"`.
    fn cmp_ids(a: &Value, b: &Value) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        let (ra, rb) = (id_rank(a), id_rank(b));
        if ra != rb {
            return ra.cmp(&rb);
        }
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
            (Value::String(x), Value::String(y)) => {
                let (xs, ys) = (x.to_utf8().unwrap(), y.to_utf8().unwrap());
                xs.cmp(&ys)
            }
            _ => sort_json_members(&umf_to_json(a))
                .to_string()
                .cmp(&sort_json_members(&umf_to_json(b)).to_string()),
        }
    }

    /// Canonical, type-preserving rendering of a cursor value for idempotency
    /// bindings: integer `42` renders `42`, string `"42"` renders `"42"`.
    fn canonical_cursor(c: &Value) -> String {
        sort_json_members(&umf_to_json(c)).to_string()
    }

    fn resolve_expr_with_row(expr: &Value, inputs: &Value, row: Option<&SimRow>) -> Value {
        if let Some(entries) = object_members(expr) {
            if entries.len() == 1 {
                if let Some(name) = string_member(expr, "input").and_then(|s| s.to_utf8().ok()) {
                    return member(inputs, &name).cloned().unwrap_or(Value::Null);
                }
                if let Some(name) = string_member(expr, "param").and_then(|s| s.to_utf8().ok()) {
                    return member(inputs, &name).cloned().unwrap_or(Value::Null);
                }
                if let Some(name) = string_member(expr, "field").and_then(|s| s.to_utf8().ok()) {
                    return row
                        .and_then(|r| r.fields.get(&name).cloned())
                        .unwrap_or(Value::Null);
                }
            }
            let mapped = entries
                .iter()
                .map(|(k, v)| (k.clone(), resolve_expr_with_row(v, inputs, row)))
                .collect();
            return Value::Object(mapped);
        }
        if let Some(items) = array_items(expr) {
            return Value::Array(
                items
                    .iter()
                    .map(|v| resolve_expr_with_row(v, inputs, row))
                    .collect(),
            );
        }
        expr.clone()
    }

    fn resolve_expr(expr: &Value, inputs: &Value) -> Value {
        resolve_expr_with_row(expr, inputs, None)
    }

    fn eval_pred(
        pred: &Value,
        row: &SimRow,
        inputs: &Value,
        tables: &BTreeMap<String, Vec<SimRow>>,
    ) -> bool {
        let members = object_members(pred).unwrap();
        let op = members[0].0.to_utf8().unwrap();
        let arg = &members[0].1;
        match op.as_str() {
            "eq" => {
                let pair = array_items(arg).unwrap();
                let field = pair[0].as_str_utf8().unwrap();
                let rhs = resolve_expr_with_row(&pair[1], inputs, Some(row));
                row.fields.get(&field) == Some(&rhs)
            }
            "ne" => {
                let pair = array_items(arg).unwrap();
                let field = pair[0].as_str_utf8().unwrap();
                let rhs = resolve_expr_with_row(&pair[1], inputs, Some(row));
                row.fields.get(&field) != Some(&rhs)
            }
            "in" => {
                let pair = array_items(arg).unwrap();
                let field = pair[0].as_str_utf8().unwrap();
                let vals = array_items(&pair[1]).unwrap();
                vals.iter().any(|v| {
                    row.fields.get(&field) == Some(&resolve_expr_with_row(v, inputs, Some(row)))
                })
            }
            "is_null" => {
                let field = arg.as_str_utf8().unwrap();
                matches!(row.fields.get(&field), None | Some(Value::Null))
            }
            "not_null" => {
                let field = arg.as_str_utf8().unwrap();
                !matches!(row.fields.get(&field), None | Some(Value::Null))
            }
            "not" => !eval_pred(arg, row, inputs, tables),
            "and" => array_items(arg)
                .unwrap()
                .iter()
                .all(|t| eval_pred(t, row, inputs, tables)),
            "or" => array_items(arg)
                .unwrap()
                .iter()
                .any(|t| eval_pred(t, row, inputs, tables)),
            "exists" => {
                let target_rec = string_member(arg, "in").unwrap().to_utf8().unwrap();
                let match_entries = object_members(member(arg, "match").unwrap()).unwrap();
                let nested_where = member(arg, "where");
                let Some(candidates) = tables.get(&target_rec) else {
                    return false;
                };
                candidates.iter().any(|cand| {
                    let matched = match_entries.iter().all(|(k, v)| {
                        let col = k.to_utf8().unwrap();
                        let expected = resolve_expr_with_row(v, inputs, Some(row));
                        cand.fields.get(&col) == Some(&expected)
                    });
                    matched
                        && nested_where
                            .is_none_or(|w| eval_pred(w, cand, inputs, tables))
                })
            }
            _ => false,
        }
    }

    fn apply_json_patch_op(doc: &mut serde_json::Value, op: &Value, inputs: &Value) {
        if let Some(ptr) = string_member(op, "set").and_then(|s| s.to_utf8().ok()) {
            let val = umf_to_json(&resolve_expr(member(op, "value").unwrap(), inputs));
            let segs: Vec<&str> = ptr.strip_prefix('/').unwrap().split('/').collect();
            let mut cur = doc;
            for seg in &segs[..segs.len() - 1] {
                if !cur.is_object() {
                    *cur = serde_json::Value::Object(serde_json::Map::new());
                }
                cur = cur
                    .as_object_mut()
                    .unwrap()
                    .entry((*seg).to_string())
                    .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
            }
            if !cur.is_object() {
                *cur = serde_json::Value::Object(serde_json::Map::new());
            }
            cur.as_object_mut()
                .unwrap()
                .insert(segs[segs.len() - 1].to_string(), val);
        } else if let Some(ptr) = string_member(op, "remove").and_then(|s| s.to_utf8().ok()) {
            let segs: Vec<&str> = ptr.strip_prefix('/').unwrap().split('/').collect();
            let mut cur = doc;
            for seg in &segs[..segs.len() - 1] {
                let Some(next) = cur.as_object_mut().and_then(|m| m.get_mut(*seg)) else {
                    return;
                };
                cur = next;
            }
            if let Some(map) = cur.as_object_mut() {
                map.remove(segs[segs.len() - 1]);
            }
        } else if let Some(ptr) = string_member(op, "append").and_then(|s| s.to_utf8().ok()) {
            let val = umf_to_json(&resolve_expr(member(op, "value").unwrap(), inputs));
            let keep_last = member(op, "keep_last").and_then(value_int).map(|n| n as usize);
            let segs: Vec<&str> = ptr.strip_prefix('/').unwrap().split('/').collect();
            let mut cur = doc;
            for seg in &segs[..segs.len() - 1] {
                if !cur.is_object() {
                    *cur = serde_json::Value::Object(serde_json::Map::new());
                }
                cur = cur
                    .as_object_mut()
                    .unwrap()
                    .entry((*seg).to_string())
                    .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
            }
            if !cur.is_object() {
                *cur = serde_json::Value::Object(serde_json::Map::new());
            }
            let arr = cur
                .as_object_mut()
                .unwrap()
                .entry(segs[segs.len() - 1].to_string())
                .or_insert_with(|| serde_json::Value::Array(Vec::new()));
            if let Some(items) = arr.as_array_mut() {
                items.push(val);
                if let Some(k) = keep_last {
                    if items.len() > k {
                        let drop_n = items.len() - k;
                        items.drain(0..drop_n);
                    }
                }
            }
        } else if let Some(rep) = member(op, "replace") {
            *doc = umf_to_json(&resolve_expr(rep, inputs));
        }
    }

    fn execute_select_spec(
        spec: &Value,
        record: &str,
        inputs: &Value,
        tables: &BTreeMap<String, Vec<SimRow>>,
    ) -> Vec<serde_json::Value> {
        let rows = tables.get(record).cloned().unwrap_or_default();
        let pred = member(spec, "where");
        let fields: Vec<String> = member(spec, "fields")
            .and_then(array_items)
            .map(|items| items.iter().map(|v| v.as_str_utf8().unwrap()).collect())
            .unwrap_or_default();
        let limit = member(spec, "limit").and_then(value_int).unwrap_or(1000) as usize;
        let mut matched: Vec<SimRow> = rows
            .into_iter()
            .filter(|r| pred.is_none_or(|p| eval_pred(p, r, inputs, tables)))
            .collect();
        if let Some(order_by) = member(spec, "order_by").and_then(array_items) {
            matched.sort_by(|a, b| {
                for ord in order_by {
                    let field = string_member(ord, "field").unwrap().to_utf8().unwrap();
                    let desc = member(ord, "desc") == Some(&Value::Bool(true));
                    let av = a.fields.get(&field).map(umf_to_json).unwrap_or(serde_json::Value::Null);
                    let bv = b.fields.get(&field).map(umf_to_json).unwrap_or(serde_json::Value::Null);
                    let cmp = av.to_string().cmp(&bv.to_string());
                    if cmp != std::cmp::Ordering::Equal {
                        return if desc { cmp.reverse() } else { cmp };
                    }
                }
                std::cmp::Ordering::Equal
            });
        }
        matched
            .into_iter()
            .take(limit)
            .map(|r| {
                let mut m = serde_json::Map::new();
                for f in &fields {
                    let v = r.fields.get(f).map(umf_to_json).unwrap_or(serde_json::Value::Null);
                    m.insert(f.clone(), v);
                }
                serde_json::Value::Object(m)
            })
            .collect()
    }

    /// Normalizes `invoke.cursor` (CONTRACT-911 line 138: a single-column string
    /// or integer key, a composite-key object, or null) keeping its typed form
    /// for idempotency bindings and step-continuation comparisons.
    /// Absent and explicit null both mean "no cursor".
    fn cursor_key(cursor: &Value) -> Option<Value> {
        match cursor {
            Value::Null => None,
            other => Some(other.clone()),
        }
    }

    fn canonical_binding(issued_at: &str, inputs: &Value, cursor: Option<&Value>) -> String {
        let mut s = format!("{issued_at}|{}|", cursor.map(canonical_cursor).unwrap_or_default());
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

    /// Collects every `{"param": "<name>"}` reference inside `value`.
    fn collect_param_refs(value: &Value, out: &mut BTreeSet<String>) {
        if let Some(entries) = object_members(value) {
            if entries.len() == 1 {
                if let Some(name) = string_member(value, "param").and_then(|s| s.to_utf8().ok()) {
                    out.insert(name);
                    return;
                }
            }
            for (_, v) in entries {
                collect_param_refs(v, out);
            }
        } else if let Some(items) = array_items(value) {
            for v in items {
                collect_param_refs(v, out);
            }
        }
    }

    /// CONTRACT-915 admission for `read` effects: `(name, version)` must be a
    /// declared read, every declared parameter must be supplied, and every
    /// `{"param": ...}` reference in the declared select must name a declared
    /// parameter. Invalid bindings are rejected here instead of silently
    /// substituting null at resolution time.
    fn check_read_binding(
        effect: &Value,
        declared_reads: &BTreeMap<(String, i64), Value>,
        aname: &str,
        path: &std::path::Path,
    ) {
        let rname = string_member(effect, "name").unwrap().to_utf8().unwrap();
        let rver = member(effect, "version").and_then(value_int).unwrap();
        let eid = string_member(effect, "id").unwrap().to_utf8().unwrap();
        let Some(decl) = declared_reads.get(&(rname.clone(), rver)) else {
            panic!(
                "fixture {} action {aname}: read effect {eid} invokes undeclared read {rname}:{rver}",
                path.display()
            );
        };
        let param_keys = |v: Option<&Value>| -> BTreeSet<String> {
            v.and_then(object_members)
                .map(|m| m.iter().filter_map(|(k, _)| k.to_utf8().ok()).collect())
                .unwrap_or_default()
        };
        let supplied = param_keys(member(effect, "params"));
        let declared_params = param_keys(member(decl, "params"));
        for name in declared_params.difference(&supplied) {
            panic!(
                "fixture {} action {aname}: read effect {eid} omits declared param {name}",
                path.display()
            );
        }
        let mut refs = BTreeSet::new();
        if let Some(sel) = member(decl, "select") {
            collect_param_refs(sel, &mut refs);
        }
        for name in refs.difference(&declared_params) {
            panic!(
                "fixture {} action {aname}: read {rname}:{rver} references undeclared param {name}",
                path.display()
            );
        }
    }

    fn run_fixture_file(path: &std::path::Path) {
        let raw = std::fs::read_to_string(path).expect("read fixture");
        let doc = parse_json(&raw);

        let profiles: BTreeSet<String> = member(&doc, "profiles")
            .and_then(array_items)
            .map(|items| items.iter().map(|v| v.as_str_utf8().unwrap()).collect())
            .unwrap_or_default();
        let allow_merge = profiles.contains(PROFILE_MERGE_V1);

        // Parse record merge declarations and validate them with validate_merge_rule.
        let mut merge_rules: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        if let Some(records) = member(&doc, "records").and_then(object_members) {
            for (rec_name, rec_val) in records {
                let rname = rec_name.to_utf8().unwrap();
                let mut f_rules = BTreeMap::new();
                if let Some(fields) = member(rec_val, "fields").and_then(object_members) {
                    for (fname, fdecl) in fields {
                        let fname_s = fname.to_utf8().unwrap();
                        let ftype = string_member(fdecl, "type").unwrap().to_utf8().unwrap();
                        if let Some(rule) = string_member(fdecl, "merge").and_then(|s| s.to_utf8().ok()) {
                            validate_merge_rule(&ftype, &rule, &format!("/records/{rname}/fields/{fname_s}/merge"))
                                .unwrap_or_else(|e| panic!("fixture {} merge rule failed: {e:?}", path.display()));
                            f_rules.insert(fname_s, rule);
                        }
                    }
                }
                merge_rules.insert(rname, f_rules);
            }
        }

        // Parse declared reads.
        let mut declared_reads: BTreeMap<(String, i64), Value> = BTreeMap::new();
        if let Some(reads) = member(&doc, "reads").and_then(array_items) {
            for r in reads {
                let name = string_member(r, "name").unwrap().to_utf8().unwrap();
                let ver = value_int(member(r, "version").unwrap()).unwrap();
                declared_reads.insert((name, ver), r.clone());
            }
        }

        // Collect all actions (single "action" or multi "actions" map) and validate every effect + IR serde.
        let mut actions_map: BTreeMap<String, Value> = BTreeMap::new();
        let default_action_name: Option<String>;
        if let Some(single) = member(&doc, "action") {
            let aid = string_member(single, "id").unwrap().to_utf8().unwrap();
            default_action_name = Some(aid.clone());
            actions_map.insert(aid, single.clone());
        } else if let Some(multi) = member(&doc, "actions").and_then(object_members) {
            default_action_name = None;
            for (k, v) in multi {
                actions_map.insert(k.to_utf8().unwrap(), v.clone());
            }
        } else {
            panic!("fixture {} missing action or actions", path.display());
        }

        for (aname, action) in &actions_map {
            // Verify every fixture action deserializes cleanly into typed serde ActionDoc IR.
            let action_json = umf_to_json(action);
            let parsed_ir: crate::actions::ir::ActionDoc = serde_json::from_value(action_json)
                .unwrap_or_else(|e| panic!("fixture {} action {aname} IR serde failed: {e}", path.display()));
            assert_eq!(parsed_ir.id, string_member(action, "id").unwrap().to_utf8().unwrap());

            let indexed_map = member(action, "indexed_fields");
            let channels_set: BTreeSet<String> = member(action, "channels")
                .and_then(object_members)
                .map(|m| m.iter().map(|(k, _)| k.to_utf8().unwrap()).collect())
                .unwrap_or_default();

            let effects = array_items(member(action, "effects").unwrap()).unwrap();
            for (idx, effect) in effects.iter().enumerate() {
                let kind = string_member(effect, "kind").unwrap().to_utf8().unwrap();
                let epath = format!("/actions/{aname}/effects/{idx}");
                match kind.as_str() {
                    "emit" => validate_emit_effect(effect, &channels_set, &epath)
                        .unwrap_or_else(|e| panic!("fixture {} emit validation failed: {e:?}", path.display())),
                    "insert" => validate_insert_effect(effect, allow_merge, &epath)
                        .unwrap_or_else(|e| panic!("fixture {} insert validation failed: {e:?}", path.display())),
                    "read" => {
                        validate_read_effect(effect, &epath)
                            .unwrap_or_else(|e| panic!("fixture {} read validation failed: {e:?}", path.display()));
                        check_read_binding(effect, &declared_reads, aname, path);
                    }
                    "select" => {
                        let rec = string_member(effect, "record").unwrap().to_utf8().unwrap();
                        let idx_fields: BTreeSet<String> = indexed_map
                            .and_then(|m| member(m, &rec))
                            .and_then(array_items)
                            .map(|a| a.iter().map(|v| v.as_str_utf8().unwrap()).collect())
                            .unwrap_or_default();
                        validate_select_effect(effect, &idx_fields, &epath)
                            .unwrap_or_else(|e| panic!("fixture {} select validation failed: {e:?}", path.display()));
                    }
                    "patch" => {
                        let rec = string_member(effect, "record").unwrap().to_utf8().unwrap();
                        let idx_fields: BTreeSet<String> = indexed_map
                            .and_then(|m| member(m, &rec))
                            .and_then(array_items)
                            .map(|a| a.iter().map(|v| v.as_str_utf8().unwrap()).collect())
                            .unwrap_or_default();
                        validate_patch_effect(effect, &idx_fields, &epath)
                            .unwrap_or_else(|e| panic!("fixture {} patch validation failed: {e:?}", path.display()));
                    }
                    _ => {
                        let rec = string_member(effect, "record").unwrap().to_utf8().unwrap();
                        let idx_fields: BTreeSet<String> = indexed_map
                            .and_then(|m| member(m, &rec))
                            .and_then(array_items)
                            .map(|a| a.iter().map(|v| v.as_str_utf8().unwrap()).collect())
                            .unwrap_or_default();
                        validate_sets_effect(effect, &idx_fields, &epath)
                            .unwrap_or_else(|e| panic!("fixture {} sets validation failed: {e:?}", path.display()));
                    }
                }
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
                let id = member(item, "id").cloned().unwrap_or(Value::Null);
                let mut fields = BTreeMap::new();
                for (fk, fv) in object_members(item).unwrap() {
                    fields.insert(fk.to_utf8().unwrap(), fv.clone());
                }
                rows.push(SimRow { id, fields });
            }
            rows.sort_by(|a, b| cmp_ids(&a.id, &b.id));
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
                let id = member(entry, "id").cloned().unwrap_or(Value::Null);
                let mut fields = BTreeMap::new();
                for (fk, fv) in object_members(entry).unwrap() {
                    fields.insert(fk.to_utf8().unwrap(), fv.clone());
                }
                let rows = tables.entry("entries".to_string()).or_default();
                rows.push(SimRow { id, fields });
                rows.sort_by(|a, b| cmp_ids(&a.id, &b.id));
            }
            if let Some(invoke) = member(step, "invoke") {
                let step_action_name = string_member(step, "action")
                    .and_then(|s| s.to_utf8().ok())
                    .or_else(|| default_action_name.clone())
                    .expect("step action name");
                let action = &actions_map[&step_action_name];
                let effects = array_items(member(action, "effects").unwrap()).unwrap();

                let key = string_member(invoke, "key").unwrap().to_utf8().unwrap();
                let issued_str = string_member(invoke, "issued_at").unwrap().to_utf8().unwrap();
                let inputs = member(invoke, "inputs").unwrap();
                // CONTRACT-911 line 138: cursor may be a string, an integer,
                // a composite-key object, or null; never only a string.
                let cursor = member(invoke, "cursor").and_then(cursor_key);
                let binding = format!(
                    "{step_action_name}|{}",
                    canonical_binding(&issued_str, inputs, cursor.as_ref())
                );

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
                        results: Vec::new(),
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
                                    results: Vec::new(),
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
                            let mut effect_results: Vec<serde_json::Value> = Vec::new();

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

                                if kind == "select" {
                                    let rec = string_member(effect, "record").unwrap().to_utf8().unwrap();
                                    let rows = execute_select_spec(effect, &rec, inputs, &tx_tables);
                                    effect_results.push(serde_json::json!({"effect": eid, "rows": rows}));
                                    continue;
                                }

                                if kind == "read" {
                                    let rname = string_member(effect, "name").unwrap().to_utf8().unwrap();
                                    let rver = value_int(member(effect, "version").unwrap()).unwrap();
                                    let read_decl = &declared_reads[&(rname, rver)];
                                    let sel = member(read_decl, "select").unwrap();
                                    let rec = string_member(sel, "record").unwrap().to_utf8().unwrap();
                                    let mut param_entries = Vec::new();
                                    if let Some(params) = member(effect, "params").and_then(object_members) {
                                        for (pk, pv) in params {
                                            param_entries.push((pk.clone(), resolve_expr(pv, inputs)));
                                        }
                                    }
                                    let param_val = Value::Object(param_entries);
                                    let rows = execute_select_spec(sel, &rec, &param_val, &tx_tables);
                                    effect_results.push(serde_json::json!({"effect": eid, "rows": rows}));
                                    continue;
                                }

                                if kind == "insert" {
                                    let rec = string_member(effect, "record").unwrap().to_utf8().unwrap();
                                    let on_conflict = string_member(effect, "on_conflict")
                                        .and_then(|s| s.to_utf8().ok())
                                        .unwrap_or_else(|| "reject".into());
                                    let rec_rules = merge_rules.get(&rec);
                                    let rows = tx_tables.entry(rec.clone()).or_default();
                                    let mut statuses = Vec::new();
                                    for raw_row in array_items(member(effect, "rows").unwrap()).unwrap() {
                                        let mut fields = BTreeMap::new();
                                        for (fk, fv) in object_members(raw_row).unwrap() {
                                            fields.insert(fk.to_utf8().unwrap(), resolve_expr(fv, inputs));
                                        }
                                        let row_id = fields
                                            .get("id")
                                            .cloned()
                                            .expect("insert row without id field");
                                        if let Some(existing) = rows.iter_mut().find(|r| cmp_ids(&r.id, &row_id).is_eq()) {
                                            match on_conflict.as_str() {
                                                "reject" => {
                                                    rejection = Some(("conflict".into(), eid.clone(), eidx));
                                                    break;
                                                }
                                                "skip" => {
                                                    statuses.push(serde_json::json!({"key": umf_to_json(&row_id), "status": "exists"}));
                                                }
                                                "update" => {
                                                    existing.fields = fields;
                                                    statuses.push(serde_json::json!({"key": umf_to_json(&row_id), "status": "updated"}));
                                                }
                                                "merge" => {
                                                    // Check if any non_decreasing field is strictly stale.
                                                    let stale = rec_rules.is_some_and(|rules| {
                                                        rules.iter().any(|(f, rule)| {
                                                            rule == "non_decreasing"
                                                                && existing.fields.get(f).and_then(value_int).is_some_and(|old| {
                                                                    fields.get(f).and_then(value_int).is_some_and(|new| new < old)
                                                                })
                                                        })
                                                    });
                                                    for (fk, fv) in fields {
                                                        match rec_rules.and_then(|m| m.get(&fk)).map(String::as_str) {
                                                            Some("add_only") => {
                                                                let mut acc: Vec<Value> = existing
                                                                    .fields
                                                                    .get(&fk)
                                                                    .and_then(array_items)
                                                                    .map(|a| a.to_vec())
                                                                    .unwrap_or_default();
                                                                if let Some(incoming) = array_items(&fv) {
                                                                    for item in incoming {
                                                                        if !acc.contains(item) {
                                                                            acc.push(item.clone());
                                                                        }
                                                                    }
                                                                }
                                                                existing.fields.insert(fk, Value::Array(acc));
                                                            }
                                                            Some("non_decreasing") => {
                                                                let old = existing.fields.get(&fk).and_then(value_int);
                                                                let new = value_int(&fv);
                                                                if old.is_none_or(|o| new.is_some_and(|n| n >= o)) {
                                                                    existing.fields.insert(fk, fv);
                                                                }
                                                            }
                                                            _ => {
                                                                if !stale {
                                                                    existing.fields.insert(fk, fv);
                                                                }
                                                            }
                                                        }
                                                    }
                                                    statuses.push(serde_json::json!({"key": umf_to_json(&row_id), "status": "updated"}));
                                                }
                                                _ => unreachable!(),
                                            }
                                        } else {
                                            rows.push(SimRow { id: row_id.clone(), fields });
                                            statuses.push(serde_json::json!({"key": umf_to_json(&row_id), "status": "inserted"}));
                                        }
                                    }
                                    rows.sort_by(|a, b| cmp_ids(&a.id, &b.id));
                                    if rejection.is_some() {
                                        break;
                                    }
                                    effect_results.push(serde_json::json!({"effect": eid, "statuses": statuses}));
                                    continue;
                                }

                                let rec = string_member(effect, "record").unwrap().to_utf8().unwrap();
                                tx_tables.entry(rec.clone()).or_default().sort_by(|a, b| cmp_ids(&a.id, &b.id));

                                let limit = member(effect, "limit").and_then(value_int).map(|n| n as usize);
                                let on_limit = string_member(effect, "on_limit")
                                    .and_then(|s| s.to_utf8().ok())
                                    .unwrap_or_else(|| "reject".into());

                                let mut matched_indices: Vec<usize> = {
                                    let rows = &tx_tables[&rec];
                                    if let Some(kexpr) = member(effect, "key") {
                                        let target = resolve_expr(kexpr, inputs);
                                        rows.iter()
                                            .enumerate()
                                            .filter(|(_, r)| cmp_ids(&r.id, &target).is_eq())
                                            .map(|(i, _)| i)
                                            .collect()
                                    } else {
                                        let pred = member(effect, "where").unwrap();
                                        let cap = limit.unwrap() + 1;
                                        rows.iter()
                                            .enumerate()
                                            .filter(|(_, r)| {
                                                cursor.as_ref().is_none_or(|c| {
                                                    cmp_ids(&r.id, c) == std::cmp::Ordering::Greater
                                                })
                                                    && eval_pred(pred, r, inputs, &tx_tables)
                                            })
                                            .take(cap)
                                            .map(|(i, _)| i)
                                            .collect()
                                    }
                                };

                                let overflow = limit.is_some_and(|l| matched_indices.len() > l);
                                if overflow && on_limit == "reject" {
                                    rejection = Some(("limit_exceeded".into(), eid, eidx));
                                    break;
                                }

                                let count_for_expect = matched_indices.len();
                                let mut report_unmet = false;
                                if let Some(expect) = member(effect, "expect") {
                                    let min = member(expect, "min").and_then(value_int).unwrap_or(0) as usize;
                                    let max = member(expect, "max").and_then(value_int).map(|n| n as usize);
                                    let on_unmet = string_member(expect, "on_unmet")
                                        .and_then(|s| s.to_utf8().ok())
                                        .unwrap_or_else(|| "reject".into());
                                    let met = count_for_expect >= min && max.is_none_or(|m| count_for_expect <= m);
                                    if on_unmet == "report" {
                                        effect_results.push(serde_json::json!({
                                            "effect": eid,
                                            "matched": count_for_expect,
                                            "met": met,
                                        }));
                                        if !met {
                                            report_unmet = true;
                                        }
                                    } else if !met {
                                        rejection = Some(("expect_unmet".into(), eid, eidx));
                                        break;
                                    }
                                }
                                if report_unmet {
                                    continue;
                                }

                                let rows = tx_tables.get_mut(&rec).unwrap();
                                if on_limit == "step" {
                                    let l = limit.unwrap();
                                    if matched_indices.len() > l {
                                        matched_indices.truncate(l);
                                    }
                                    let last = matched_indices.last().map_or(Value::Null, |&i| rows[i].id.clone());
                                    last_step = Some(SimStepResult {
                                        matched: matched_indices.len(),
                                        more: overflow,
                                        last,
                                    });
                                }

                                if kind == "set" {
                                    let override_merge = member(effect, "override_merge") == Some(&Value::Bool(true));
                                    let rec_rules = merge_rules.get(&rec);
                                    let vals = object_members(member(effect, "values").unwrap()).unwrap();
                                    for i in matched_indices {
                                        for (fk, fv) in vals {
                                            let col = fk.to_utf8().unwrap();
                                            let resolved = resolve_expr(fv, inputs);
                                            if !override_merge {
                                                if let Some("non_decreasing") = rec_rules.and_then(|m| m.get(&col)).map(String::as_str) {
                                                    if let (Some(old), Some(new)) = (
                                                        rows[i].fields.get(&col).and_then(value_int),
                                                        value_int(&resolved),
                                                    ) {
                                                        if new < old {
                                                            rejection = Some(("merge_violation".into(), eid.clone(), eidx));
                                                            break;
                                                        }
                                                    }
                                                }
                                            }
                                            rows[i].fields.insert(col, resolved);
                                        }
                                        if rejection.is_some() {
                                            break;
                                        }
                                    }
                                    if rejection.is_some() {
                                        break;
                                    }
                                } else if kind == "delete" {
                                    let del: BTreeSet<usize> = matched_indices.into_iter().collect();
                                    let mut idx = 0usize;
                                    rows.retain(|_| {
                                        let keep = !del.contains(&idx);
                                        idx += 1;
                                        keep
                                    });
                                } else if kind == "patch" {
                                    let field = string_member(effect, "field").unwrap().to_utf8().unwrap();
                                    let ops = array_items(member(effect, "ops").unwrap()).unwrap();
                                    for i in matched_indices {
                                        let mut doc_json = rows[i]
                                            .fields
                                            .get(&field)
                                            .map(umf_to_json)
                                            .unwrap_or(serde_json::Value::Null);
                                        for op in ops {
                                            apply_json_patch_op(&mut doc_json, op, inputs);
                                        }
                                        rows[i].fields.insert(field.clone(), json_to_umf(&doc_json));
                                    }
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
                                    results: Vec::new(),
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
                                    results: effect_results,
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
                            umf_to_json(&actual.last),
                            umf_to_json(member(exp_step, "last").expect("expected step last")),
                            "{} step {step_idx} step last mismatch",
                            path.display()
                        );
                    }
                    if let Some(exp_results) = member(exp, "results") {
                        let expected_json = umf_to_json(exp_results);
                        assert_eq!(
                            serde_json::Value::Array(resp.results.clone()),
                            expected_json,
                            "{} step {step_idx} results mismatch",
                            path.display()
                        );
                    }
                }

                if let Some(exp_state) = member(step, "expect_state") {
                    if let Some(ws) = string_member(exp_state, "week_status").and_then(|s| s.to_utf8().ok()) {
                        let week1 = tables["weeks"]
                            .iter()
                            .find(|r| r.id == Value::String(Utf16::from("week-1")))
                            .unwrap();
                        assert_eq!(week1.fields["status"].as_str_utf8().as_deref(), Some(ws.as_str()));
                    }
                    if let Some(locked) = member(exp_state, "locked_entries").and_then(array_items) {
                        let expected: Vec<serde_json::Value> = locked.iter().map(umf_to_json).collect();
                        let actual: Vec<serde_json::Value> = tables["entries"]
                            .iter()
                            .filter(|r| r.fields.get("locked") == Some(&Value::Bool(true)))
                            .map(|r| umf_to_json(&r.id))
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
                    for (sk, sv) in object_members(exp_state).unwrap() {
                        let key = sk.to_utf8().unwrap();
                        if matches!(
                            key.as_str(),
                            "week_status" | "locked_entries" | "outbox_count" | "outbox_message_id"
                        ) {
                            continue;
                        }
                        if let Some(table_rows) = tables.get(&key) {
                            let actual_json = serde_json::Value::Array(
                                table_rows
                                    .iter()
                                    .map(|r| {
                                        let mut m = serde_json::Map::new();
                                        for (fk, fv) in &r.fields {
                                            m.insert(fk.clone(), umf_to_json(fv));
                                        }
                                        serde_json::Value::Object(m)
                                    })
                                    .collect(),
                            );
                            assert_eq!(
                                actual_json,
                                umf_to_json(sv),
                                "{} step {step_idx} table {key} mismatch",
                                path.display()
                            );
                        }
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

    #[test]
    fn extended_predicates_not_null_and_exists() {
        let indexed: BTreeSet<String> = ["id", "week"].into_iter().map(String::from).collect();

        // Valid conjunctive predicate using not, is_null, not_null, and exists with nested where.
        let ok_pred = parse_json(
            r#"{
                "and": [
                    {"eq": ["week", "w1"]},
                    {"not": {"eq": ["locked", true]}},
                    {"is_null": "deleted_at"},
                    {"not_null": "owner"},
                    {"exists": {"in": "weeks", "match": {"id": "w1"}, "where": {"eq": ["status", "open"]}}}
                ]
            }"#,
        );
        assert!(validate_sets_where(&ok_pred, &indexed, "/w").is_ok());

        // Standalone not / is_null / not_null / exists do not satisfy index rule.
        assert!(validate_sets_where(&parse_json(r#"{"not":{"eq":["week","w1"]}}"#), &indexed, "/w").is_err());
        assert!(validate_sets_where(&parse_json(r#"{"is_null":"week"}"#), &indexed, "/w").is_err());
        assert!(validate_sets_where(&parse_json(r#"{"not_null":"week"}"#), &indexed, "/w").is_err());
        assert!(validate_sets_where(
            &parse_json(r#"{"exists":{"in":"weeks","match":{"id":"w1"}}}"#),
            &indexed,
            "/w"
        )
        .is_err());

        // Invalid syntax inside is_null / not_null / exists.
        assert!(validate_sets_where(
            &parse_json(r#"{"and":[{"eq":["week","w1"]},{"is_null":123}]}"#),
            &indexed,
            "/w"
        )
        .is_err());
        assert!(validate_sets_where(
            &parse_json(r#"{"and":[{"eq":["week","w1"]},{"not_null":""}]}"#),
            &indexed,
            "/w"
        )
        .is_err());
        assert!(validate_sets_where(
            &parse_json(r#"{"and":[{"eq":["week","w1"]},{"exists":{"in":"weeks","match":{}}}]}"#),
            &indexed,
            "/w"
        )
        .is_err());
        assert!(validate_sets_where(
            &parse_json(r#"{"and":[{"eq":["week","w1"]},{"exists":{"match":{"id":"w1"}}}]}"#),
            &indexed,
            "/w"
        )
        .is_err());
        assert!(validate_sets_where(
            &parse_json(r#"{"and":[{"eq":["week","w1"]},{"exists":{"in":"weeks","match":{"id":"w1"},"extra":true}}]}"#),
            &indexed,
            "/w"
        )
        .is_err());

        // Depth limit 32 respected through `not` chains.
        let mut deep = String::from(r#"{"eq":["week","w1"]}"#);
        for _ in 0..33 {
            deep = format!(r#"{{"not":{deep}}}"#);
        }
        let depth_err = validate_sets_where(&parse_json(&deep), &indexed, "/w").unwrap_err();
        assert_eq!(depth_err.code, "SETS_PREDICATE_DEPTH");
    }

    #[test]
    fn expect_on_unmet_and_override_merge_validation() {
        let indexed: BTreeSet<String> = ["id", "week"].into_iter().map(String::from).collect();

        // on_unmet: report and override_merge: true on set -> valid.
        let ok_set = parse_json(
            r#"{"id":"s1","kind":"set","record":"entries","key":"e1","values":{"count":0},"override_merge":true,"expect":{"min":1,"max":1,"on_unmet":"report"}}"#,
        );
        assert!(validate_sets_effect(&ok_set, &indexed, "/e").is_ok());

        // on_unmet: report on assert -> valid.
        let ok_assert = parse_json(
            r#"{"id":"a1","kind":"assert","record":"entries","where":{"eq":["week","w1"]},"limit":10,"expect":{"max":0,"on_unmet":"report"}}"#,
        );
        assert!(validate_sets_effect(&ok_assert, &indexed, "/e").is_ok());

        // Invalid on_unmet value -> error.
        let bad_unmet = parse_json(
            r#"{"id":"a2","kind":"assert","record":"entries","key":"e1","expect":{"min":1,"on_unmet":"ignore"}}"#,
        );
        assert!(validate_sets_effect(&bad_unmet, &indexed, "/e").is_err());

        // override_merge on delete -> error; non-boolean override_merge on set -> error.
        let bad_ov_del = parse_json(
            r#"{"id":"d1","kind":"delete","record":"entries","key":"e1","override_merge":true}"#,
        );
        assert!(validate_sets_effect(&bad_ov_del, &indexed, "/e").is_err());

        let bad_ov_type = parse_json(
            r#"{"id":"s2","kind":"set","record":"entries","key":"e1","values":{"a":1},"override_merge":"yes"}"#,
        );
        assert!(validate_sets_effect(&bad_ov_type, &indexed, "/e").is_err());
    }

    #[test]
    fn insert_effect_validation() {
        let ok_ins = parse_json(
            r#"{"id":"i1","kind":"insert","record":"entries","rows":[{"id":"e1","week":"w1"}],"on_conflict":"skip"}"#,
        );
        assert!(validate_insert_effect(&ok_ins, false, "/e").is_ok());

        // on_conflict: merge requires allow_merge = true.
        let merge_ins = parse_json(
            r#"{"id":"i2","kind":"insert","record":"entries","rows":[{"id":"e1","tags":["a"]}],"on_conflict":"merge"}"#,
        );
        let merge_err = validate_insert_effect(&merge_ins, false, "/e").unwrap_err();
        assert_eq!(merge_err.code, "INSERT_MERGE_NOT_ALLOWED");
        assert!(validate_insert_effect(&merge_ins, true, "/e").is_ok());

        // Empty rows, empty row object, and invalid on_conflict rejected.
        let empty_rows = parse_json(r#"{"id":"i3","kind":"insert","record":"entries","rows":[]}"#);
        assert!(validate_insert_effect(&empty_rows, false, "/e").is_err());

        let empty_obj = parse_json(r#"{"id":"i4","kind":"insert","record":"entries","rows":[{}]}"#);
        assert!(validate_insert_effect(&empty_obj, false, "/e").is_err());

        let bad_conflict = parse_json(
            r#"{"id":"i5","kind":"insert","record":"entries","rows":[{"id":"e1"}],"on_conflict":"replace"}"#,
        );
        assert!(validate_insert_effect(&bad_conflict, true, "/e").is_err());
    }

    #[test]
    fn select_and_read_effect_validation() {
        let indexed: BTreeSet<String> = ["id", "week"].into_iter().map(String::from).collect();

        // Valid indexed fields select with order_by.
        let ok_sel = parse_json(
            r#"{"id":"q1","kind":"select","record":"entries","where":{"eq":["week","w1"]},"fields":["id","hours"],"order_by":[{"field":"id","desc":true}],"limit":50}"#,
        );
        assert!(validate_select_effect(&ok_sel, &indexed, "/e").is_ok());

        // Valid aggregate select covered by index (no where) and with indexed where.
        let ok_agg = parse_json(
            r#"{"id":"q2","kind":"select","record":"entries","aggregate":{"n":"count"},"group_by":["week"],"order_by":[{"field":"n","desc":true}],"limit":20}"#,
        );
        assert!(validate_select_effect(&ok_agg, &indexed, "/e").is_ok());

        let ok_agg_p = parse_json(
            r#"{"id":"q3","kind":"select","record":"entries","where":{"eq":["week","w1"]},"aggregate":{"total":{"sum":"hours"},"p95":{"percentile":["hours",0.95]}},"limit":10}"#,
        );
        assert!(validate_select_effect(&ok_agg_p, &indexed, "/e").is_ok());

        // Row select without where or with unindexed where rejected.
        let no_where = parse_json(
            r#"{"id":"q4","kind":"select","record":"entries","fields":["id"],"limit":10}"#,
        );
        assert_eq!(validate_select_effect(&no_where, &indexed, "/e").unwrap_err().code, "SETS_INDEX_REQUIRED");

        let unindexed_where = parse_json(
            r#"{"id":"q5","kind":"select","record":"entries","where":{"eq":["locked",true]},"fields":["id"],"limit":10}"#,
        );
        assert_eq!(
            validate_select_effect(&unindexed_where, &indexed, "/e").unwrap_err().code,
            "SETS_INDEX_REQUIRED"
        );

        // Both fields and aggregate, or group_by with fields, or order_by outside output -> rejected.
        let both = parse_json(
            r#"{"id":"q6","kind":"select","record":"entries","where":{"eq":["week","w1"]},"fields":["id"],"aggregate":{"n":"count"},"limit":10}"#,
        );
        assert!(validate_select_effect(&both, &indexed, "/e").is_err());

        let bad_order = parse_json(
            r#"{"id":"q7","kind":"select","record":"entries","where":{"eq":["week","w1"]},"fields":["id"],"order_by":[{"field":"hours"}],"limit":10}"#,
        );
        assert!(validate_select_effect(&bad_order, &indexed, "/e").is_err());

        // Declared read validation.
        let ok_read = parse_json(
            r#"{"id":"r1","kind":"read","name":"open_entries","version":1,"params":{"week":"w1"}}"#,
        );
        assert!(validate_read_effect(&ok_read, "/e").is_ok());

        let bad_ver = parse_json(r#"{"id":"r2","kind":"read","name":"open_entries","version":0}"#);
        assert!(validate_read_effect(&bad_ver, "/e").is_err());
    }

    #[test]
    fn patch_effect_and_merge_rule_validation() {
        let indexed: BTreeSet<String> = ["id", "week"].into_iter().map(String::from).collect();

        // Key-addressed patch with all 4 ops and on_unmet: report.
        let ok_patch = parse_json(
            r#"{
                "id":"p1",
                "kind":"patch",
                "record":"entries",
                "key":"e1",
                "field":"body",
                "ops":[
                    {"set":"/status","value":"ok"},
                    {"remove":"/tmp"},
                    {"append":"/audit","value":{"by":"u1"},"keep_last":16},
                    {"replace":{"fresh":true}}
                ],
                "expect":{"min":1,"max":1,"on_unmet":"report"}
            }"#,
        );
        assert!(validate_patch_effect(&ok_patch, &indexed, "/e").is_ok());

        // Where-addressed patch with indexed access and step.
        let ok_where_patch = parse_json(
            r#"{
                "id":"p2",
                "kind":"patch",
                "record":"entries",
                "where":{"eq":["week","w1"]},
                "limit":5,
                "on_limit":"step",
                "field":"body",
                "ops":[{"set":"/locked","value":true}]
            }"#,
        );
        assert!(validate_patch_effect(&ok_where_patch, &indexed, "/e").is_ok());

        // Bad JSON pointer, keep_last: 0, empty ops, unindexed where -> rejected.
        let bad_ptr = parse_json(
            r#"{"id":"p3","kind":"patch","record":"entries","key":"e1","field":"body","ops":[{"set":"status","value":1}]}"#,
        );
        assert!(validate_patch_effect(&bad_ptr, &indexed, "/e").is_err());

        let bad_keep = parse_json(
            r#"{"id":"p4","kind":"patch","record":"entries","key":"e1","field":"body","ops":[{"append":"/log","value":1,"keep_last":0}]}"#,
        );
        assert!(validate_patch_effect(&bad_keep, &indexed, "/e").is_err());

        let empty_ops = parse_json(
            r#"{"id":"p5","kind":"patch","record":"entries","key":"e1","field":"body","ops":[]}"#,
        );
        assert!(validate_patch_effect(&empty_ops, &indexed, "/e").is_err());

        let unindexed_patch = parse_json(
            r#"{"id":"p6","kind":"patch","record":"entries","where":{"eq":["locked",false]},"limit":5,"field":"body","ops":[{"remove":"/draft"}]}"#,
        );
        assert_eq!(
            validate_patch_effect(&unindexed_patch, &indexed, "/e").unwrap_err().code,
            "SETS_INDEX_REQUIRED"
        );

        // Merge rules (`umf.actions.merge/1`).
        assert!(validate_merge_rule("text_set", "add_only", "/f").is_ok());
        assert!(validate_merge_rule("set", "add_only", "/f").is_ok());
        assert!(validate_merge_rule("text", "add_only", "/f").is_err());
        assert!(validate_merge_rule("int", "add_only", "/f").is_err());

        assert!(validate_merge_rule("int", "non_decreasing", "/f").is_ok());
        assert!(validate_merge_rule("integer", "non_decreasing", "/f").is_ok());
        assert!(validate_merge_rule("float", "non_decreasing", "/f").is_ok());
        assert!(validate_merge_rule("timestamp", "non_decreasing", "/f").is_ok());
        assert!(validate_merge_rule("text", "non_decreasing", "/f").is_err());
        assert!(validate_merge_rule("bool", "non_decreasing", "/f").is_err());
        assert!(validate_merge_rule("text_set", "non_decreasing", "/f").is_err());

        assert_eq!(
            validate_merge_rule("int", "last_write_wins", "/f").unwrap_err().code,
            "MERGE_RULE_INVALID"
        );
    }

    #[test]
    fn extended_profile_admission_dependencies() {
        let all_profiles: BTreeSet<String> = [
            PROFILE_TX_V2,
            PROFILE_SETS_V1,
            PROFILE_EMIT_V1,
            PROFILE_INSERT_V1,
            PROFILE_READ_V1,
            PROFILE_PATCH_V1,
            PROFILE_MERGE_V1,
        ]
        .into_iter()
        .map(String::from)
        .collect();

        let exec = ExecutorCapabilities {
            isolation: IsolationLevel::Serializable,
            evaluation: EvaluationMode::InDatabase,
            predicate_protection: PredicateProtection::Predicate,
            profiles: all_profiles,
            capabilities: ["transactional_emit"].into_iter().map(String::from).collect(),
            retention_ms: 86_400_000,
            future_skew_ms: 300_000,
            supports_step: true,
        };

        // Every extension profile without tx/2 is refused.
        for ext in [
            PROFILE_SETS_V1,
            PROFILE_EMIT_V1,
            PROFILE_INSERT_V1,
            PROFILE_READ_V1,
            PROFILE_PATCH_V1,
            PROFILE_MERGE_V1,
        ] {
            let req = ActionRequirements {
                profiles: [ext].into_iter().map(String::from).collect(),
                min_isolation: None,
                required_evaluation: None,
                min_predicate_protection: None,
                caller_key: CallerKeyPolicy::Required,
                required_capabilities: BTreeSet::new(),
                uses_step: false,
                uses_emit: false,
                uses_late_sets: false,
            };
            assert!(
                check_executor_admission(&exec, &req).is_err(),
                "{ext} without tx/2 must be refused"
            );
        }

        // read/1 with tx/2 but without sets/1 is refused; with sets/1 it is admitted.
        let mut read_req = ActionRequirements {
            profiles: [PROFILE_TX_V2, PROFILE_READ_V1]
                .into_iter()
                .map(String::from)
                .collect(),
            min_isolation: None,
            required_evaluation: None,
            min_predicate_protection: None,
            caller_key: CallerKeyPolicy::Optional,
            required_capabilities: BTreeSet::new(),
            uses_step: false,
            uses_emit: false,
            uses_late_sets: false,
        };
        assert!(check_executor_admission(&exec, &read_req).is_err());

        read_req.profiles.insert(PROFILE_SETS_V1.into());
        assert!(check_executor_admission(&exec, &read_req).is_ok());

        // insert/1, patch/1, merge/1 with tx/2 are admitted.
        for ext in [PROFILE_INSERT_V1, PROFILE_PATCH_V1, PROFILE_MERGE_V1] {
            let req = ActionRequirements {
                profiles: [PROFILE_TX_V2, ext].into_iter().map(String::from).collect(),
                min_isolation: None,
                required_evaluation: None,
                min_predicate_protection: None,
                caller_key: CallerKeyPolicy::Optional,
                required_capabilities: BTreeSet::new(),
                uses_step: false,
                uses_emit: false,
                uses_late_sets: false,
            };
            assert!(check_executor_admission(&exec, &req).is_ok(), "{ext} with tx/2 should be admitted");
        }
    }
}
