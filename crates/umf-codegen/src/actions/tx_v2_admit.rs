// SPDX-License-Identifier: MIT OR Apache-2.0
//! `admit_action_tx2` for the SD-911 subset: exact-key `set` and `delete`, `insert/1` and
//! `assert`. It validates each effect with the rules of `tx_v2` and checks the action
//! against the capabilities the host declares; the output is the admitted IR for Weft.
use std::collections::BTreeSet;

use serde_json::{Map, Value as Json};
use umf_core::{
    serialization::{read_json_value, Format},
    Context, EngineError, Utf16,
};

use super::tx_v2::{
    check_executor_admission, validate_insert_effect, validate_sets_effect, ActionRequirements,
    CallerKeyPolicy, EvaluationMode, ExecutorCapabilities, IsolationLevel, PredicateProtection,
    PROFILE_INSERT_V1, PROFILE_SETS_V1, PROFILE_TX_V2,
};

struct Refusal {
    code: String,
    path: String,
    message: String,
}

impl Refusal {
    fn new(code: &str, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            path: path.into(),
            message: message.into(),
        }
    }
}

impl From<EngineError> for Refusal {
    fn from(error: EngineError) -> Self {
        Self {
            code: error.code,
            path: error.path.to_utf8().unwrap_or_default(),
            message: error.message.to_utf8().unwrap_or_default(),
        }
    }
}

fn to_value(json: &Json) -> Result<umf_core::Value, Refusal> {
    read_json_value(
        Utf16::from(json.to_string().as_str()).units(),
        Format::Json,
        &mut Context::catalog(),
    )
    .map_err(Refusal::from)
}

fn strings(json: &Json, name: &str, path: &str) -> Result<BTreeSet<String>, Refusal> {
    match json.get(name) {
        None | Some(Json::Null) => Ok(BTreeSet::new()),
        Some(Json::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect::<Option<_>>()
            .ok_or_else(|| {
                Refusal::new(
                    "INVALID",
                    format!("{path}/{name}"),
                    "An array of strings is required",
                )
            }),
        Some(_) => Err(Refusal::new(
            "INVALID",
            format!("{path}/{name}"),
            "An array of strings is required",
        )),
    }
}

fn name<'a>(json: &'a Json, key: &str, path: &str) -> Result<&'a str, Refusal> {
    json.get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| Refusal::new("INVALID", format!("{path}/{key}"), "A string is required"))
}

fn capabilities(json: &Json) -> Result<ExecutorCapabilities, Refusal> {
    let isolation = match name(json, "isolation", "/capabilities")? {
        "read_committed" => IsolationLevel::ReadCommitted,
        "serializable" => IsolationLevel::Serializable,
        _ => {
            return Err(Refusal::new(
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
            return Err(Refusal::new(
                "INVALID",
                "/capabilities/evaluation",
                "evaluation is external-snapshot or in-database",
            ))
        }
    };
    let predicate_protection = match json.get("predicate_protection").and_then(Json::as_str) {
        None | Some("none") => PredicateProtection::None,
        Some("matched_rows") => PredicateProtection::MatchedRows,
        Some("predicate") => PredicateProtection::Predicate,
        Some(_) => {
            return Err(Refusal::new(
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
        retention_ms: json.get("retention_ms").and_then(Json::as_i64).unwrap_or(1),
        future_skew_ms: json
            .get("future_skew_ms")
            .and_then(Json::as_i64)
            .unwrap_or(0),
        supports_step: false,
    })
}

fn admit_checked(request: &Json) -> Result<Json, Refusal> {
    let action = request
        .get("action")
        .filter(|action| action.is_object())
        .ok_or_else(|| Refusal::new("INVALID", "/action", "An action is required"))?;
    let executor = capabilities(
        request
            .get("capabilities")
            .filter(|found| found.is_object())
            .ok_or_else(|| {
                Refusal::new(
                    "INVALID",
                    "/capabilities",
                    "The host's capabilities are required",
                )
            })?,
    )?;
    let declared = strings(action, "profiles", "/action")?;
    if !declared.contains(PROFILE_TX_V2) {
        return Err(Refusal::new(
            "TX2_ADMISSION_REFUSED",
            "/action/profiles",
            "The action declares umf.actions.tx/2",
        ));
    }
    let effects = action
        .get("effects")
        .and_then(Json::as_array)
        .filter(|effects| !effects.is_empty())
        .ok_or_else(|| {
            Refusal::new(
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
            return Err(Refusal::new(
                "TX2_EFFECT_ID_DUPLICATE",
                format!("{path}/id"),
                "An effect id is unique within the action",
            ));
        }
        let unsupported =
            |message: &str| Refusal::new("TX2_EFFECT_UNSUPPORTED", path.clone(), message);
        match kind {
            "insert" => {
                required.insert(PROFILE_INSERT_V1.to_string());
                validate_insert_effect(&to_value(effect)?, false, &path)?;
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
                    .and_then(Json::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                validate_sets_effect(&to_value(effect)?, &fields, &path)?;
            }
            _ => {
                return Err(unsupported(
                    "Only insert, assert, and exact-key set and delete are in this version",
                ))
            }
        }
        let mut entry = effect.as_object().cloned().unwrap_or_default();
        entry.insert("index".into(), index.into());
        admitted.push(Json::Object(entry));
    }
    if let Some(missing) = required.difference(&declared).next() {
        return Err(Refusal::new(
            "TX2_ADMISSION_REFUSED",
            "/action/profiles",
            format!("The action uses {missing} and must declare it"),
        ));
    }
    let keyless = match action.get("caller_key").and_then(Json::as_str) {
        None | Some("required") => false,
        Some("optional") => true,
        Some(_) => {
            return Err(Refusal::new(
                "INVALID",
                "/action/caller_key",
                "caller_key is required or optional",
            ))
        }
    };
    if keyless
        && effects
            .iter()
            .any(|effect| effect.get("kind") != Some(&Json::from("assert")))
    {
        return Err(Refusal::new(
            "TX2_ADMISSION_REFUSED",
            "/action/caller_key",
            "Only a read-only action may omit its caller key",
        ));
    }
    check_executor_admission(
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
                .any(|effect| effect.get("kind") == Some(&Json::from("assert"))),
        },
    )?;
    let mut map = Map::new();
    map.insert("id".into(), name(action, "id", "/action")?.into());
    map.insert(
        "profiles".into(),
        Json::Array(declared.into_iter().map(Json::from).collect()),
    );
    map.insert(
        "caller_key".into(),
        if keyless { "optional" } else { "required" }.into(),
    );
    map.insert("effects".into(), Json::Array(admitted));
    let mut out = Map::new();
    out.insert("admitted".into(), Json::Object(map));
    Ok(Json::Object(out))
}

/// `actions/tx2/admit`: `{action, capabilities}` to `{admitted}`, or one diagnostic.
pub fn admit_action_tx2(request: &Json) -> Json {
    admit_checked(request).unwrap_or_else(|refusal| {
        let mut map = Map::new();
        map.insert("code".into(), refusal.code.into());
        map.insert("path".into(), refusal.path.into());
        map.insert("message".into(), refusal.message.into());
        let mut out = Map::new();
        out.insert("diagnostics".into(), Json::Array(vec![Json::Object(map)]));
        Json::Object(out)
    })
}
