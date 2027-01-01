// SPDX-License-Identifier: MIT OR Apache-2.0
//! `app.bind` (CONTRACT-092 "Actions", "Widened lowering for preconditions"): the checks that need
//! no data, in the order of refusals, and the inputs of the lowered `tx/2` action.
use serde_json::{json, Map, Value as Json};

use crate::dates::{Date, Instant};
use crate::decimal::Decimal;
use crate::{diagnostics, invalid, Diag};

/// The bound on how far `issued_at` may be from the store clock, when a clock-reading action runs
/// for the first time (CONTRACT-092 "The clock of `app.bind`").
const SKEW_SECONDS: i64 = 300;

fn refuse(code: &str, field: Option<&str>, message: &str) -> Json {
    let mut map = Map::new();
    map.insert("ok".into(), false.into());
    map.insert("code".into(), code.into());
    if let Some(field) = field {
        map.insert("field".into(), field.into());
    }
    map.insert("message".into(), message.into());
    Json::Object(map)
}

fn empty(value: Option<&Json>) -> bool {
    match value {
        None | Some(Json::Null) => true,
        Some(Json::String(text)) => text.is_empty(),
        _ => false,
    }
}

fn safe_integer(text: &str) -> Option<Json> {
    let whole = text.parse::<i64>().ok()?;
    (-(1 << 53)..(1 << 53))
        .contains(&whole)
        .then(|| json!(whole))
}

/// A value that fits its field, as the input the `tx/2` action takes: text stays text, whole
/// numbers within 2^53 are numbers, and every other number travels as text until a decimal
/// carrier exists.
pub(crate) fn fit(param: &Json, value: &Json) -> Result<Json, String> {
    let kind = param["type"].as_str().unwrap_or_default();
    let normalized = match kind {
        "boolean" => match value {
            Json::Bool(_) => value.clone(),
            _ => return Err("The value is not a boolean".into()),
        },
        "integer" | "decimal" => {
            let text = match value {
                Json::Number(number) => number.to_string(),
                Json::String(text) => text.clone(),
                _ => return Err("The value is not a number".into()),
            };
            let number = Decimal::parse(&text).ok_or("The value is not a number")?;
            let rendered = number.to_string();
            if kind == "integer" && rendered.contains('.') {
                return Err("The value is not a whole number".into());
            }
            if let Some(scale) = param["facets"].get("scale").and_then(Json::as_u64) {
                let fraction = rendered
                    .split_once('.')
                    .map_or(0, |(_, fraction)| fraction.len());
                if fraction as u64 > scale {
                    return Err(
                        "The value has more fractional digits than the field's scale".into(),
                    );
                }
            }
            if let Some(precision) = param["facets"].get("precision").and_then(Json::as_u64) {
                let digits = rendered.chars().filter(char::is_ascii_digit).count();
                if digits as u64 > precision {
                    return Err("The value has more digits than the field's precision".into());
                }
            }
            if let Some(width) = param["facets"].get("integerWidth") {
                let bits = width["bits"].as_u64().unwrap_or(64) as u32;
                let signed = width["signed"].as_bool().unwrap_or(true);
                let parsed = rendered
                    .parse::<i128>()
                    .map_err(|_| "The value is out of range")?;
                if bits == 0 || bits > 126 {
                    return Err("The value is outside the field's integer width".into());
                }
                let (low, high) = if signed {
                    (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
                } else {
                    (0, (1i128 << bits) - 1)
                };
                if parsed < low || parsed > high {
                    return Err("The value is outside the field's integer width".into());
                }
            }
            safe_integer(&rendered).unwrap_or_else(|| json!(rendered))
        }
        "date" => match value.as_str() {
            Some(text) if Date::parse(text).is_some() => value.clone(),
            _ => return Err("The value is not a date (YYYY-MM-DD)".into()),
        },
        "timestamp" => match value.as_str() {
            Some(text) if Instant::parse(text).is_some() => value.clone(),
            _ => return Err("The value is not an RFC 3339 instant".into()),
        },
        "string" => match value {
            Json::String(text) => {
                let length = param["facets"].get("length");
                let count = text.chars().count() as u64;
                if length
                    .and_then(|found| found["min"].as_u64())
                    .is_some_and(|min| count < min)
                    || length
                        .and_then(|found| found["max"].as_u64())
                        .is_some_and(|max| count > max)
                {
                    return Err("The value's length is outside the field's bounds".into());
                }
                value.clone()
            }
            _ => return Err("The value is not text".into()),
        },
        _ => value.clone(),
    };
    if let Some(allowed) = param["allowedValues"].as_array() {
        let fits = allowed.iter().any(|literal| {
            let candidate = if let Some(text) = literal.get("string") {
                text.clone()
            } else if let Some(flag) = literal.get("boolean") {
                flag.clone()
            } else {
                ["integerToken", "decimalToken"]
                    .iter()
                    .find_map(|token| literal.get(token).and_then(Json::as_str))
                    .and_then(|text| Decimal::parse(text))
                    .map(|number| {
                        let rendered = number.to_string();
                        safe_integer(&rendered).unwrap_or_else(|| json!(rendered))
                    })
                    .unwrap_or(Json::Null)
            };
            candidate == normalized
        });
        if !fits {
            return Err("The value is not one of the field's allowed values".into());
        }
    }
    Ok(normalized)
}

fn find_action<'a>(lowered: &'a Json, id: &str) -> Option<&'a Json> {
    lowered["actions"]
        .as_array()?
        .iter()
        .find(|action| action["id"] == id)
}

fn run(request: &Json) -> Result<Json, Vec<Diag>> {
    let document = request
        .get("document")
        .filter(|document| document.is_object())
        .ok_or_else(|| invalid("/document", "A document is an object"))?;
    let id = request
        .get("action")
        .and_then(Json::as_str)
        .ok_or_else(|| invalid("/action", "An action id is a string"))?;
    let identity = request
        .get("identity")
        .filter(|identity| identity.is_object())
        .ok_or_else(|| invalid("/identity", "An identity is {key, roles}"))?;
    let key = identity["key"]
        .as_str()
        .ok_or_else(|| invalid("/identity/key", "The signed subject is text"))?;
    let given = request
        .get("params")
        .and_then(Json::as_object)
        .cloned()
        .unwrap_or_default();
    let fresh = request
        .get("keys")
        .and_then(Json::as_object)
        .cloned()
        .unwrap_or_default();
    let lowered = crate::lower(&json!({"document": document}));
    if lowered.get("diagnostics").is_some() {
        return Err(lowered["diagnostics"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|diag| {
                Diag::new(
                    diag["code"].as_str().unwrap_or("INVALID"),
                    diag["path"].as_str().unwrap_or_default(),
                    diag["message"].as_str().unwrap_or_default(),
                )
            })
            .collect());
    }
    let Some(action) = find_action(&lowered, id) else {
        let declared = document["modules"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .find_map(|(m, module)| {
                module
                    .pointer("/extensions/umf.actions/actions")
                    .and_then(Json::as_array)?
                    .iter()
                    .position(|action| action["id"] == id)
                    .map(|a| format!("/modules/{m}/extensions/umf.actions/actions/{a}"))
            });
        let Some(declared) = declared else {
            return Err(vec![Diag::new(
                "APP_REF",
                "/action",
                "The document has no such action",
            )]);
        };
        let reason = Some(declared)
            .and_then(|path| {
                lowered["notLowered"].as_array()?.iter().find(|entry| {
                    entry["path"]
                        .as_str()
                        .is_some_and(|at| at.starts_with(&path))
                })
            })
            .map_or("The action is not lowered", |entry| {
                entry["message"].as_str().unwrap_or_default()
            });
        return Err(vec![Diag::new("APP_NOT_LOWERED", "/action", reason)]);
    };

    let roles: Vec<&str> = identity["roles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Json::as_str)
        .collect();
    let allowed = action["authorization"]["roles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Json::as_str)
        .any(|role| roles.contains(&role));
    if !allowed {
        return Ok(refuse(
            "FORBIDDEN",
            None,
            "No role of the caller may run the action",
        ));
    }

    let mut inputs = Map::new();
    let mut absent: Vec<String> = Vec::new();
    for param in action["parameters"].as_array().into_iter().flatten() {
        let name = param["id"].as_str().unwrap_or_default();
        let value = given.get(name);
        if empty(value) {
            if param["required"].as_bool() == Some(true) {
                return Ok(refuse(
                    "REQUIRED",
                    Some(name),
                    "A required parameter is missing",
                ));
            }
            absent.push(name.to_string());
            inputs.insert(name.to_string(), Json::Null);
            continue;
        }
        let value = value.unwrap_or(&Json::Null);
        if param["kind"] == "entity" {
            match value {
                Json::String(_) => {
                    inputs.insert(name.to_string(), value.clone());
                }
                Json::Number(number) => {
                    inputs.insert(name.to_string(), json!(number.to_string()));
                }
                _ => {
                    return Ok(refuse(
                        "INVALID",
                        Some(name),
                        "An entity parameter is its key",
                    ))
                }
            }
        } else {
            match fit(param, value) {
                Ok(fitted) => {
                    inputs.insert(name.to_string(), fitted);
                }
                Err(message) => return Ok(refuse("INVALID", Some(name), &message)),
            }
        }
    }
    for name in action["keys"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Json::as_str)
    {
        match fresh.get(name) {
            Some(Json::String(text)) if !text.is_empty() => {
                inputs.insert(name.to_string(), json!(text));
            }
            _ => {
                return Ok(refuse(
                    "REQUIRED",
                    Some(name),
                    "The host passes a fresh key",
                ))
            }
        }
    }
    inputs.insert("$user.key".into(), json!(key));

    let issued_at = request
        .get("issued_at")
        .and_then(Json::as_str)
        .and_then(Instant::parse);
    if action["clock"] == true {
        let Some(issued) = &issued_at else {
            return Err(invalid(
                "/issued_at",
                "An action that reads the clock takes issued_at",
            ));
        };
        if let Some(now) = request.get("store_now") {
            let now = now
                .as_str()
                .and_then(Instant::parse)
                .ok_or_else(|| invalid("/store_now", "The store clock is an RFC 3339 instant"))?;
            if (issued.seconds - now.seconds).abs() > SKEW_SECONDS {
                return Ok(refuse(
                    "INVALID",
                    Some("issued_at"),
                    "issued_at is too far from the store clock",
                ));
            }
        }
    }

    let mut scope_user = identity.as_object().cloned().unwrap_or_default();
    scope_user.insert("key".into(), json!(key));
    let scope_params: Map<String, Json> = action["parameters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|param| {
            let name = param["id"].as_str()?;
            Some((name.to_string(), inputs.get(name)?.clone()))
        })
        .collect();
    for check in action["inputChecks"].as_array().into_iter().flatten() {
        let mut call = json!({
            "rule": check["rule"],
            "scope": {"user": Json::Object(scope_user.clone()), "params": Json::Object(scope_params.clone())},
        });
        if let Some(issued) = &issued_at {
            call["clock"] = json!(issued.text);
        }
        let verdict = crate::evaluate(&call);
        if verdict.get("value") != Some(&Json::Bool(true)) {
            let failure = &check["failure"];
            return Ok(refuse(
                failure["code"].as_str().unwrap_or("PRECONDITION_FAILED"),
                None,
                failure["message"].as_str().unwrap_or_default(),
            ));
        }
    }

    let mut tx2 = action["tx2"].clone();
    let mut omitted: Vec<String> = Vec::new();
    for entry in action["omit"].as_array().into_iter().flatten() {
        let parameter = entry["parameter"].as_str().unwrap_or_default();
        if !absent.iter().any(|name| name == parameter) {
            continue;
        }
        let (effect, field) = (
            entry["effect"].as_str().unwrap_or_default(),
            entry["field"].as_str().unwrap_or_default(),
        );
        for candidate in tx2["effects"].as_array_mut().into_iter().flatten() {
            if candidate["id"] != effect {
                continue;
            }
            if let Some(values) = candidate.get_mut("values").and_then(Json::as_object_mut) {
                values.remove(field);
            }
            if let Some(row) = candidate
                .pointer_mut("/rows/0")
                .and_then(Json::as_object_mut)
            {
                row.remove(field);
            }
        }
    }
    if let Some(effects) = tx2["effects"].as_array_mut() {
        effects.retain(|effect| {
            let drop =
                effect["kind"] == "set" && effect["values"].as_object().is_some_and(Map::is_empty);
            if drop {
                omitted.push(effect["id"].as_str().unwrap_or_default().to_string());
            }
            !drop
        });
        for (index, effect) in effects.iter_mut().enumerate() {
            effect["index"] = json!(index);
        }
    }
    Ok(json!({"ok": true, "inputs": inputs, "action": tx2, "omitted": omitted}))
}

pub fn bind(request: &Json) -> Json {
    match run(request) {
        Ok(result) => result,
        Err(diags) => diagnostics(&diags),
    }
}
