// SPDX-License-Identifier: MIT OR Apache-2.0
//! `admit_action_tx2` for the SD-911 subset, and the effect validators it runs: exact-key `set` and
//! `delete`, `insert/1` and `assert` (CONTRACT-912, CONTRACT-914), against the host's declared
//! capabilities (CONTRACT-911). The output is the admitted IR for Weft.
use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

pub const PROFILE_TX_V2: &str = "umf.actions.tx/2";
pub const PROFILE_SETS_V1: &str = "umf.actions.sets/1";
pub const PROFILE_EMIT_V1: &str = "umf.actions.emit/1";
pub const PROFILE_INSERT_V1: &str = "umf.actions.insert/1";
pub const PROFILE_READ_V1: &str = "umf.actions.read/1";
pub const PROFILE_PATCH_V1: &str = "umf.actions.patch/1";
pub const PROFILE_MERGE_V1: &str = "umf.actions.merge/1";

pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Refusal {
    pub code: String,
    pub path: String,
    pub message: String,
}

type Res<T> = Result<T, Refusal>;

fn refuse(code: &str, path: impl Into<String>, message: impl Into<String>) -> Refusal {
    Refusal {
        code: code.into(),
        path: path.into(),
        message: message.into(),
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum IsolationLevel {
    ReadCommitted = 1,
    Serializable = 2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvaluationMode {
    ExternalSnapshot,
    InDatabase,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum PredicateProtection {
    None = 0,
    MatchedRows = 1,
    Predicate = 2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallerKeyPolicy {
    Required,
    Optional,
}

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

pub fn is_valid_id(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || bytes.len() > 128 {
        return false;
    }
    bytes[0].is_ascii_alphanumeric()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub fn int_of(value: &Value) -> Option<i64> {
    let number = value.as_number()?;
    if let Some(whole) = number.as_i64() {
        return (whole.abs() <= MAX_SAFE_INTEGER).then_some(whole);
    }
    let float = number.as_f64()?;
    (float.fract() == 0.0 && float.abs() <= MAX_SAFE_INTEGER as f64).then_some(float as i64)
}

fn single(pred: &Value) -> Option<(&str, &Value)> {
    let map = pred.as_object()?;
    if map.len() != 1 {
        return None;
    }
    map.iter().next().map(|(name, arg)| (name.as_str(), arg))
}

fn field_pair<'a>(arg: &'a Value) -> Option<(&'a str, &'a Value)> {
    let pair = arg.as_array()?;
    (pair.len() == 2).then(|| Some((pair[0].as_str()?, &pair[1])))?
}

/// The shape of a `where` predicate (CONTRACT-912 "Index rule").
pub fn predicate_structure(pred: &Value, path: &str, depth: usize) -> Res<()> {
    let syntax = |at: &str, message: &str| refuse("SETS_PREDICATE_SYNTAX", at, message);
    if depth > 32 {
        return Err(refuse(
            "SETS_PREDICATE_DEPTH",
            path,
            "predicate depth limit exceeded",
        ));
    }
    let map = pred
        .as_object()
        .ok_or_else(|| syntax(path, "predicate must be an object"))?;
    if map.len() != 1 {
        return Err(syntax(
            path,
            "predicate object must have exactly one operator",
        ));
    }
    let (op, arg) = single(pred)
        .ok_or_else(|| syntax(path, "predicate object must have exactly one operator"))?;
    match op {
        "eq" | "contains" | "lt" | "lte" | "gt" | "gte" | "ne" => {
            let pair = arg
                .as_array()
                .ok_or_else(|| syntax(path, "operator requires 2-element array"))?;
            if pair.len() != 2 {
                return Err(syntax(path, "operator requires [field, value]"));
            }
            let field = pair[0]
                .as_str()
                .ok_or_else(|| syntax(path, "first operand must be a field name"))?;
            if !is_valid_id(field) {
                return Err(syntax(path, "invalid field identifier"));
            }
            Ok(())
        }
        "in" => {
            let (field, list) =
                field_pair(arg).ok_or_else(|| syntax(path, "in requires [field, values[]]"))?;
            if !is_valid_id(field) {
                return Err(syntax(path, "invalid field identifier"));
            }
            match list.as_array() {
                Some(values) if !values.is_empty() => Ok(()),
                _ => Err(syntax(path, "in values must be a non-empty array")),
            }
        }
        "and" | "or" => {
            let terms = arg
                .as_array()
                .ok_or_else(|| syntax(path, &format!("{op} requires an array of predicates")))?;
            if op == "and" && terms.is_empty() {
                return Err(syntax(path, "and must be non-empty"));
            }
            if op == "or" && terms.len() < 2 {
                return Err(syntax(path, "or requires at least 2 branches"));
            }
            for (index, term) in terms.iter().enumerate() {
                predicate_structure(term, &format!("{path}/{op}/{index}"), depth + 1)?;
            }
            Ok(())
        }
        "not" => predicate_structure(arg, &format!("{path}/not"), depth + 1),
        "is_null" | "not_null" => match arg.as_str() {
            Some(field) if is_valid_id(field) => Ok(()),
            Some(_) => Err(syntax(path, "invalid field identifier")),
            None => Err(syntax(path, "null predicate requires a field name string")),
        },
        "exists" => {
            let at = format!("{path}/exists");
            let entries = arg
                .as_object()
                .ok_or_else(|| syntax(&at, "exists requires a lookup object with in and match"))?;
            let (mut has_in, mut has_match) = (false, false);
            for (key, value) in entries {
                match key.as_str() {
                    "in" => {
                        match value.as_str() {
                            Some(record) if is_valid_id(record) => {}
                            _ => {
                                return Err(syntax(
                                    &format!("{at}/in"),
                                    "exists.in must be a record identifier string",
                                ))
                            }
                        }
                        has_in = true;
                    }
                    "match" => {
                        let matched = value
                            .as_object()
                            .filter(|matched| !matched.is_empty())
                            .ok_or_else(|| {
                                syntax(
                                    &format!("{at}/match"),
                                    "exists.match must be a non-empty object",
                                )
                            })?;
                        if !matched.keys().all(|name| is_valid_id(name)) {
                            return Err(syntax(
                                &format!("{at}/match"),
                                "invalid field identifier in exists.match",
                            ));
                        }
                        has_match = true;
                    }
                    "where" => predicate_structure(value, &format!("{at}/where"), depth + 1)?,
                    other => {
                        return Err(syntax(
                            &at,
                            &format!("unsupported key {other} in exists lookup"),
                        ))
                    }
                }
            }
            if !has_in {
                return Err(syntax(&at, "exists requires in record identifier"));
            }
            if !has_match {
                return Err(syntax(&at, "exists requires a non-empty match map"));
            }
            Ok(())
        }
        other => Err(syntax(
            path,
            &format!("unsupported predicate operator {other}"),
        )),
    }
}

/// CONTRACT-912: a top-level conjunctive `eq`, `in` or `contains` on a key or indexed field.
pub fn indexed_access(pred: &Value, indexed: &BTreeSet<String>) -> bool {
    match single(pred) {
        Some(("eq" | "in" | "contains", arg)) => arg
            .as_array()
            .and_then(|pair| pair.first())
            .and_then(Value::as_str)
            .is_some_and(|field| indexed.contains(field)),
        Some(("and", arg)) => arg
            .as_array()
            .is_some_and(|terms| terms.iter().any(|term| indexed_access(term, indexed))),
        _ => false,
    }
}

pub fn sets_where(predicate: &Value, indexed: &BTreeSet<String>, path: &str) -> Res<()> {
    predicate_structure(predicate, path, 0)?;
    if indexed_access(predicate, indexed) {
        Ok(())
    } else {
        Err(refuse(
            "SETS_INDEX_REQUIRED",
            path,
            "where must contain a top-level conjunctive eq, in, or contains term on a key or indexed field",
        ))
    }
}

pub fn expect_block(
    expect: &Value,
    on_limit: &str,
    limit: Option<i64>,
    code: &str,
    path: &str,
) -> Res<()> {
    let at = format!("{path}/expect");
    let entries = expect
        .as_object()
        .ok_or_else(|| refuse(code, &at, "expect must be an object"))?;
    for key in entries.keys() {
        if !matches!(key.as_str(), "min" | "max" | "on_unmet") {
            return Err(refuse(
                code,
                &at,
                format!("unsupported expect property {key}"),
            ));
        }
    }
    if let Some(mode) = expect.get("on_unmet") {
        if !matches!(mode.as_str(), Some("reject" | "report")) {
            return Err(refuse(
                code,
                format!("{at}/on_unmet"),
                "expect.on_unmet must be reject or report",
            ));
        }
    }
    let bound = |name: &str| -> Res<Option<i64>> {
        match expect.get(name) {
            None => Ok(None),
            Some(value) => match int_of(value) {
                Some(n) if n >= 0 => Ok(Some(n)),
                _ => Err(refuse(
                    code,
                    path,
                    format!("expect.{name} must be a non-negative integer"),
                )),
            },
        }
    };
    let (min, max) = (bound("min")?, bound("max")?);
    if min.is_none() && max.is_none() {
        return Err(refuse(code, path, "expect must set min, max, or both"));
    }
    if let (Some(low), Some(high)) = (min, max) {
        if low > high {
            return Err(refuse(code, path, "expect.min must not exceed expect.max"));
        }
    }
    if on_limit == "step" {
        let cap = limit.unwrap_or(0);
        if min.is_some_and(|n| n > cap) || max.is_some_and(|n| n > cap) {
            return Err(refuse(
                code,
                path,
                "on_limit: step requires expect bounds to be at most limit",
            ));
        }
    }
    Ok(())
}

pub fn sets_effect(effect: &Value, indexed: &BTreeSet<String>, path: &str) -> Res<()> {
    let invalid = |at: &str, message: &str| refuse("SETS_EFFECT_INVALID", at, message);
    let kind = effect
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(path, "effect missing kind"))?;
    if !matches!(kind, "set" | "delete" | "assert") {
        return Err(invalid(path, "unsupported sets/1 effect kind"));
    }
    if let Some(flag) = effect.get("override_merge") {
        let at = format!("{path}/override_merge");
        if kind != "set" {
            return Err(invalid(&at, "override_merge is only valid on set effects"));
        }
        if !flag.is_boolean() {
            return Err(invalid(&at, "override_merge must be a boolean"));
        }
    }
    let has_key = effect.get("key").is_some();
    let has_where = effect.get("where").is_some();
    if has_key == has_where {
        return Err(invalid(
            path,
            "effect must specify exactly one of key or where",
        ));
    }
    let limit = match effect.get("limit") {
        Some(value) => {
            if has_key {
                return Err(invalid(path, "key-addressed effect must not carry limit"));
            }
            let n = int_of(value).ok_or_else(|| invalid(path, "limit must be an integer"))?;
            if !(1..=1000).contains(&n) {
                return Err(invalid(path, "limit must be between 1 and 1000"));
            }
            Some(n)
        }
        None if has_where => return Err(invalid(path, "where-addressed effect requires limit")),
        None => None,
    };
    let on_limit = match effect.get("on_limit").and_then(Value::as_str) {
        Some(mode) => {
            if has_key || kind == "assert" {
                return Err(invalid(
                    path,
                    "on_limit is only valid on where-addressed set/delete effects",
                ));
            }
            if mode != "reject" && mode != "step" {
                return Err(invalid(path, "on_limit must be reject or step"));
            }
            mode
        }
        None => "reject",
    };
    if let Some(predicate) = effect.get("where") {
        sets_where(predicate, indexed, &format!("{path}/where"))?;
    }
    if kind == "assert" && effect.get("expect").is_none() {
        return Err(invalid(path, "assert requires expect"));
    }
    if let Some(expect) = effect.get("expect") {
        expect_block(expect, on_limit, limit, "SETS_EFFECT_INVALID", path)?;
    }
    Ok(())
}

pub fn insert_effect(effect: &Value, allow_merge: bool, path: &str) -> Res<()> {
    let invalid = |at: &str, message: &str| refuse("INSERT_EFFECT_INVALID", at, message);
    if effect.get("kind").and_then(Value::as_str) != Some("insert") {
        return Err(invalid(path, "expected kind insert"));
    }
    let record = effect
        .get("record")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(&format!("{path}/record"), "insert missing record"))?;
    if !is_valid_id(record) {
        return Err(invalid(
            &format!("{path}/record"),
            "insert record must be a valid identifier",
        ));
    }
    let rows = effect
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            invalid(
                &format!("{path}/rows"),
                "insert rows must be a non-empty array",
            )
        })?;
    if rows.is_empty() || rows.len() > 1000 {
        return Err(invalid(
            &format!("{path}/rows"),
            "insert rows must contain between 1 and 1000 objects",
        ));
    }
    for (index, row) in rows.iter().enumerate() {
        let at = format!("{path}/rows/{index}");
        let fields = row
            .as_object()
            .ok_or_else(|| invalid(&at, "each insert row must be a non-empty object"))?;
        if fields.is_empty() {
            return Err(invalid(&at, "insert row must not be empty"));
        }
        if !fields.keys().all(|name| is_valid_id(name)) {
            return Err(invalid(
                &at,
                "insert row field names must be valid identifiers",
            ));
        }
    }
    if let Some(mode) = effect.get("on_conflict") {
        let at = format!("{path}/on_conflict");
        match mode.as_str() {
            Some("reject" | "skip" | "update") => {}
            Some("merge") if allow_merge => {}
            Some("merge") => {
                return Err(refuse(
                    "INSERT_MERGE_NOT_ALLOWED",
                    at,
                    "on_conflict: merge requires umf.actions.merge/1",
                ))
            }
            _ => {
                return Err(invalid(
                    &at,
                    "on_conflict must be reject, skip, update, or merge",
                ))
            }
        }
    }
    Ok(())
}

/// Capability admission (CONTRACT-911, 912, 913): the action's requirements against the host's.
pub fn executor_admission(executor: &ExecutorCapabilities, action: &ActionRequirements) -> Res<()> {
    let refused = |path: &str, message: &str| refuse("TX2_ADMISSION_REFUSED", path, message);
    for extension in [
        PROFILE_SETS_V1,
        PROFILE_EMIT_V1,
        PROFILE_INSERT_V1,
        PROFILE_READ_V1,
        PROFILE_PATCH_V1,
        PROFILE_MERGE_V1,
    ] {
        if action.profiles.contains(extension) && !action.profiles.contains(PROFILE_TX_V2) {
            return Err(refused(
                "/profiles",
                &format!("{extension} requires {PROFILE_TX_V2}"),
            ));
        }
    }
    if action.profiles.contains(PROFILE_READ_V1) && !action.profiles.contains(PROFILE_SETS_V1) {
        return Err(refused(
            "/profiles",
            "umf.actions.read/1 requires umf.actions.sets/1",
        ));
    }
    let emits = action.uses_emit || action.profiles.contains(PROFILE_EMIT_V1);
    if emits && action.caller_key != CallerKeyPolicy::Required {
        return Err(refused("/caller_key", "emit effects require a caller key"));
    }
    if emits && !executor.capabilities.contains("transactional_emit") {
        return Err(refused(
            "/capabilities",
            "executor does not qualify transactional_emit",
        ));
    }
    for profile in &action.profiles {
        if !executor.profiles.contains(profile) {
            return Err(refused(
                "/profiles",
                &format!("executor does not support required profile {profile}"),
            ));
        }
    }
    for capability in &action.required_capabilities {
        if !executor.capabilities.contains(capability) {
            return Err(refused(
                "/required_capabilities",
                &format!("executor does not support required capability {capability}"),
            ));
        }
    }
    if action.uses_step && !executor.supports_step {
        return Err(refused(
            "/supports_step",
            "executor does not advertise on_limit: step",
        ));
    }
    if action
        .min_isolation
        .is_some_and(|minimum| executor.isolation < minimum)
    {
        return Err(refused(
            "/isolation",
            "executor isolation is weaker than action requires",
        ));
    }
    if action
        .required_evaluation
        .is_some_and(|mode| executor.evaluation != mode)
    {
        return Err(refused(
            "/evaluation",
            "executor guard evaluation mode differs from action requirement",
        ));
    }
    if action.uses_late_sets && executor.evaluation == EvaluationMode::ExternalSnapshot {
        return Err(refused(
            "/evaluation",
            "external-snapshot executor cannot evaluate late effect-time sets/1 guards",
        ));
    }
    if action
        .min_predicate_protection
        .is_some_and(|minimum| executor.predicate_protection < minimum)
    {
        return Err(refused(
            "/predicate_protection",
            "executor predicate protection is weaker than action requires",
        ));
    }
    Ok(())
}

fn strings(json: &Value, name: &str, path: &str) -> Res<BTreeSet<String>> {
    let bad = || {
        refuse(
            "INVALID",
            format!("{path}/{name}"),
            "An array of strings is required",
        )
    };
    match json.get(name) {
        None | Some(Value::Null) => Ok(BTreeSet::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect::<Option<_>>()
            .ok_or_else(bad),
        Some(_) => Err(bad()),
    }
}

fn name<'a>(json: &'a Value, key: &str, path: &str) -> Res<&'a str> {
    json.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| refuse("INVALID", format!("{path}/{key}"), "A string is required"))
}

fn capabilities(json: &Value) -> Res<ExecutorCapabilities> {
    let isolation = match name(json, "isolation", "/capabilities")? {
        "read_committed" => IsolationLevel::ReadCommitted,
        "serializable" => IsolationLevel::Serializable,
        _ => {
            return Err(refuse(
                "INVALID",
                "/capabilities/isolation",
                "isolation is read_committed or serializable",
            ))
        }
    };
    let evaluation = match name(json, "evaluation", "/capabilities")? {
        "external-snapshot" => EvaluationMode::ExternalSnapshot,
        "in-database" => EvaluationMode::InDatabase,
        _ => {
            return Err(refuse(
                "INVALID",
                "/capabilities/evaluation",
                "evaluation is external-snapshot or in-database",
            ))
        }
    };
    let predicate_protection = match json.get("predicate_protection").and_then(Value::as_str) {
        None | Some("none") => PredicateProtection::None,
        Some("matched_rows") => PredicateProtection::MatchedRows,
        Some("predicate") => PredicateProtection::Predicate,
        Some(_) => {
            return Err(refuse(
                "INVALID",
                "/capabilities/predicate_protection",
                "predicate_protection is none, matched_rows or predicate",
            ))
        }
    };
    Ok(ExecutorCapabilities {
        isolation,
        evaluation,
        predicate_protection,
        profiles: strings(json, "profiles", "/capabilities")?,
        capabilities: strings(json, "capabilities", "/capabilities")?,
        retention_ms: json
            .get("retention_ms")
            .and_then(Value::as_i64)
            .unwrap_or(1),
        future_skew_ms: json
            .get("future_skew_ms")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        supports_step: false,
    })
}

fn admit_checked(request: &Value) -> Res<Value> {
    let action = request
        .get("action")
        .filter(|action| action.is_object())
        .ok_or_else(|| refuse("INVALID", "/action", "An action is required"))?;
    let executor = capabilities(
        request
            .get("capabilities")
            .filter(|found| found.is_object())
            .ok_or_else(|| {
                refuse(
                    "INVALID",
                    "/capabilities",
                    "The host's capabilities are required",
                )
            })?,
    )?;
    let declared = strings(action, "profiles", "/action")?;
    if !declared.contains(PROFILE_TX_V2) {
        return Err(refuse(
            "TX2_ADMISSION_REFUSED",
            "/action/profiles",
            "The action declares umf.actions.tx/2",
        ));
    }
    let effects = action
        .get("effects")
        .and_then(Value::as_array)
        .filter(|effects| !effects.is_empty())
        .ok_or_else(|| {
            refuse(
                "INVALID",
                "/action/effects",
                "An action has at least one effect",
            )
        })?;
    let indexed = action.get("indexed_fields");
    let mut required = BTreeSet::from([PROFILE_TX_V2.to_string()]);
    let mut seen = BTreeSet::new();
    let mut admitted = Vec::new();
    for (index, effect) in effects.iter().enumerate() {
        let path = format!("/action/effects/{index}");
        let kind = name(effect, "kind", &path)?;
        let id = name(effect, "id", &path)?;
        if !seen.insert(id) {
            return Err(refuse(
                "TX2_EFFECT_ID_DUPLICATE",
                format!("{path}/id"),
                "An effect id is unique within the action",
            ));
        }
        let unsupported = |message: &str| refuse("TX2_EFFECT_UNSUPPORTED", path.clone(), message);
        match kind {
            "insert" => {
                required.insert(PROFILE_INSERT_V1.to_string());
                insert_effect(effect, false, &path)?;
            }
            "assert" | "set" | "delete" => {
                if effect.get("where").is_some() && kind != "assert" {
                    return Err(unsupported(
                        "Selector set and delete are not in this version; use an exact key",
                    ));
                }
                if effect.get("on_limit").is_some() || effect.get("override_merge").is_some() {
                    return Err(unsupported(
                        "Stepping and merge rules are not in this version",
                    ));
                }
                required.insert(PROFILE_SETS_V1.to_string());
                let record = name(effect, "record", &path)?;
                let fields: BTreeSet<String> = indexed
                    .and_then(|map| map.get(record))
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                sets_effect(effect, &fields, &path)?;
            }
            _ => {
                return Err(unsupported(
                    "Only insert, assert, and exact-key set and delete are in this version",
                ))
            }
        }
        let mut entry = effect.as_object().cloned().unwrap_or_default();
        entry.insert("index".into(), index.into());
        admitted.push(Value::Object(entry));
    }
    if let Some(missing) = required.difference(&declared).next() {
        return Err(refuse(
            "TX2_ADMISSION_REFUSED",
            "/action/profiles",
            format!("The action uses {missing} and must declare it"),
        ));
    }
    let keyless = match action.get("caller_key").and_then(Value::as_str) {
        None | Some("required") => false,
        Some("optional") => true,
        Some(_) => {
            return Err(refuse(
                "INVALID",
                "/action/caller_key",
                "caller_key is required or optional",
            ))
        }
    };
    let only_asserts = effects
        .iter()
        .all(|effect| effect.get("kind") == Some(&json!("assert")));
    if keyless && !only_asserts {
        return Err(refuse(
            "TX2_ADMISSION_REFUSED",
            "/action/caller_key",
            "Only a read-only action may omit its caller key",
        ));
    }
    executor_admission(
        &executor,
        &ActionRequirements {
            profiles: declared.clone(),
            min_isolation: None,
            required_evaluation: None,
            min_predicate_protection: None,
            caller_key: if keyless {
                CallerKeyPolicy::Optional
            } else {
                CallerKeyPolicy::Required
            },
            required_capabilities: strings(action, "required_capabilities", "/action")?,
            uses_step: false,
            uses_emit: false,
            uses_late_sets: effects
                .iter()
                .any(|effect| effect.get("kind") == Some(&json!("assert"))),
        },
    )?;
    let mut map = Map::new();
    map.insert("id".into(), name(action, "id", "/action")?.into());
    map.insert(
        "profiles".into(),
        Value::Array(declared.into_iter().map(Value::from).collect()),
    );
    map.insert(
        "caller_key".into(),
        if keyless { "optional" } else { "required" }.into(),
    );
    map.insert("effects".into(), Value::Array(admitted));
    let mut out = Map::new();
    out.insert("admitted".into(), Value::Object(map));
    Ok(Value::Object(out))
}

/// `actions/tx2/admit`: `{action, capabilities}` to `{admitted}`, or one diagnostic.
pub fn admit(request: &Value) -> Value {
    admit_checked(request).unwrap_or_else(|refusal| {
        let mut map = Map::new();
        map.insert("code".into(), refusal.code.into());
        map.insert("path".into(), refusal.path.into());
        map.insert("message".into(), refusal.message.into());
        let mut out = Map::new();
        out.insert("diagnostics".into(), Value::Array(vec![Value::Object(map)]));
        Value::Object(out)
    })
}
