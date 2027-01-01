// SPDX-License-Identifier: MIT OR Apache-2.0
//! Turns the status rows a statement program returned, or the native failure that stopped
//! it, into the outcome, the receipt record to store and the publications to stage.
use serde_json::{Map, Value};

use super::{diagnostics, invalid, text, RECEIPT_PROFILE};
use crate::native_failure;
use crate::read_sets::Diag;

const ROW_STATUSES: [&str; 5] = [
    "ok",
    "expect_unmet",
    "limit_exceeded",
    "merge_violation",
    "denied",
];

struct Effect<'a> {
    id: &'a str,
    kind: &'a str,
    on_conflict: &'a str,
    min: Option<u64>,
    max: Option<u64>,
}

fn effects(request: &Value) -> Result<Vec<Effect<'_>>, Diag> {
    let items = request
        .get("effects")
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty())
        .ok_or_else(|| {
            Diag::new(
                "INVALID",
                "/effects",
                "The admitted effects are a non-empty array",
            )
        })?;
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let at = format!("/effects/{index}");
            let id = text(item, "id")
                .ok_or_else(|| Diag::new("INVALID", format!("{at}/id"), "An effect has an id"))?;
            let kind = text(item, "kind")
                .filter(|kind| matches!(*kind, "insert" | "assert" | "set" | "delete"))
                .ok_or_else(|| {
                    Diag::new(
                        "INVALID",
                        format!("{at}/kind"),
                        "An effect is insert, assert, set or delete",
                    )
                })?;
            let on_conflict = text(item, "on_conflict").unwrap_or("reject");
            if kind == "insert" && !matches!(on_conflict, "reject" | "skip" | "update") {
                return Err(Diag::new(
                    "INVALID",
                    format!("{at}/on_conflict"),
                    "An insert's on_conflict is reject, skip or update; merge is not admitted",
                ));
            }
            let bound = |name: &str| {
                item.get("expect")
                    .and_then(|expect| expect.get(name))
                    .and_then(Value::as_u64)
            };
            Ok(Effect {
                id,
                kind,
                on_conflict,
                min: bound("min"),
                max: bound("max"),
            })
        })
        .collect()
}

fn result_entry(effect: &Effect<'_>, row: &Value, at: &str) -> Result<Option<Value>, Diag> {
    let mut entry = Map::new();
    entry.insert("effect".into(), effect.id.into());
    match effect.kind {
        "insert" => {
            let statuses = row
                .get("statuses")
                .and_then(Value::as_array)
                .filter(|items| !items.is_empty())
                .ok_or_else(|| {
                    Diag::new(
                        "INVALID",
                        format!("{at}/statuses"),
                        "An insert row reports a status per row",
                    )
                })?;
            let allowed = |status: &str| match effect.on_conflict {
                "reject" => status == "inserted",
                "skip" => matches!(status, "inserted" | "exists"),
                _ => matches!(status, "inserted" | "updated"),
            };
            if !statuses
                .iter()
                .all(|item| text(item, "status").is_some_and(allowed) && item.get("key").is_some())
            {
                return Err(Diag::new(
                    "INVALID",
                    format!("{at}/statuses"),
                    "Each status has a key and a status that the effect's on_conflict allows",
                ));
            }
            entry.insert("statuses".into(), Value::Array(statuses.clone()));
            Ok(Some(Value::Object(entry)))
        }
        "assert" if row.get("met") == Some(&Value::Bool(false)) => {
            let matched = row
                .get("matched")
                .filter(|matched| matched.is_u64())
                .ok_or_else(|| {
                    Diag::new(
                        "INVALID",
                        format!("{at}/matched"),
                        "A reported assert carries matched",
                    )
                })?;
            entry.insert("matched".into(), matched.clone());
            entry.insert("met".into(), false.into());
            Ok(Some(Value::Object(entry)))
        }
        "set" | "delete" => {
            let changed = row
                .get("changed")
                .and_then(Value::as_u64)
                .filter(|changed| *changed <= 1)
                .ok_or_else(|| {
                    Diag::new(
                        "INVALID",
                        format!("{at}/changed"),
                        "An exact-key row reports changed as 0 or 1",
                    )
                })?;
            if effect.min.is_some_and(|min| changed < min)
                || effect.max.is_some_and(|max| changed > max)
            {
                return Err(Diag::new(
                    "INVALID",
                    format!("{at}/changed"),
                    "An ok row's count meets the effect's expect; otherwise the status is expect_unmet",
                ));
            }
            entry.insert("changed".into(), changed.into());
            Ok(Some(Value::Object(entry)))
        }
        _ => Ok(None),
    }
}

fn record(request: &Value, outcome: &Value) -> Result<Value, Diag> {
    let mut map = Map::new();
    map.insert("profile".into(), RECEIPT_PROFILE.into());
    for name in ["scope_digest", "binding_digest", "issued_at"] {
        let value = request
            .get("receipt")
            .and_then(|receipt| text(receipt, name))
            .ok_or_else(|| {
                Diag::new(
                    "INVALID",
                    format!("/receipt/{name}"),
                    "A keyed call names its digests and issued_at",
                )
            })?;
        map.insert(name.into(), value.into());
    }
    map.insert("outcome".into(), outcome.clone());
    Ok(Value::Object(map))
}

fn classify(failure: &Value) -> Result<Value, Diag> {
    let sqlstate = text(failure, "sqlstate")
        .filter(|sqlstate| native_failure::valid_sqlstate(sqlstate))
        .ok_or_else(|| {
            Diag::new(
                "INVALID",
                "/failure/sqlstate",
                "A SQLSTATE is five digits or uppercase letters",
            )
        })?;
    let constraint = text(failure, "constraint");
    let refusals = match failure.get("refusals") {
        None | Some(Value::Null) => Vec::new(),
        Some(table) => native_failure::parse_refusals(table).ok_or_else(|| {
            Diag::new(
                "INVALID",
                "/failure/refusals",
                "Each refusal is a constraint name with a code and a message",
            )
        })?,
    };
    let refusal =
        constraint.and_then(|name| refusals.iter().find(|found| found.constraint == name));
    Ok(native_failure::to_json(sqlstate, None, refusal))
}

fn outcome_at(status: &str, effect: &Effect<'_>, index: usize) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("status".into(), status.into());
    map.insert("effect".into(), effect.id.into());
    map.insert("index".into(), index.into());
    map
}

fn interpret_checked(request: &Value) -> Result<Value, Diag> {
    let effects = effects(request)?;
    let rows = request
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(|| Diag::new("INVALID", "/rows", "The status rows are an array"))?;
    if rows.len() > effects.len() {
        return Err(Diag::new(
            "INVALID",
            "/rows",
            "There is one status row per effect at most",
        ));
    }
    let mut entries = Vec::new();
    for (index, (row, effect)) in rows.iter().zip(&effects).enumerate() {
        let at = format!("/rows/{index}");
        if text(row, "effect") != Some(effect.id) {
            return Err(Diag::new(
                "INVALID",
                format!("{at}/effect"),
                "Status rows follow the effects in order",
            ));
        }
        let status = text(row, "status")
            .filter(|status| ROW_STATUSES.contains(status))
            .ok_or_else(|| {
                Diag::new(
                    "INVALID",
                    format!("{at}/status"),
                    "A status is ok, expect_unmet, limit_exceeded, merge_violation or denied",
                )
            })?;
        if status == "denied" && text(row, "sqlstate") != Some("42501") {
            return Err(Diag::new(
                "INVALID",
                format!("{at}/sqlstate"),
                "A denied status row carries sqlstate 42501",
            ));
        }
        if status != "ok" && index + 1 != rows.len() {
            return Err(Diag::new(
                "INVALID",
                at,
                "The host stops at the first status that is not ok",
            ));
        }
        if status == "ok" {
            entries.extend(result_entry(effect, row, &at)?);
        }
    }
    let stopped = rows
        .last()
        .is_some_and(|row| text(row, "status") != Some("ok"));
    let failure = request.get("failure").filter(|failure| !failure.is_null());
    let next = rows.len();
    let (outcome, keyed) = if let Some(failure) = failure {
        if stopped || next == effects.len() {
            return Err(Diag::new(
                "INVALID",
                "/failure",
                "A native failure stops the effect after the last ok row",
            ));
        }
        let failure = classify(failure)?;
        let name = text(&failure, "name").unwrap_or_default();
        let mut map = outcome_at(
            match name {
                "CONFLICT" | "PRECONDITION_FAILED" => "rejected",
                "DENIED" => "denied",
                "RETRY" => "retry",
                _ => "failed",
            },
            &effects[next],
            next,
        );
        if matches!(name, "CONFLICT" | "PRECONDITION_FAILED") {
            map.insert("code".into(), failure["code"].clone());
        }
        map.insert("failure".into(), failure);
        let keyed = map["status"] == "rejected";
        (Value::Object(map), keyed)
    } else if rows
        .last()
        .is_some_and(|row| text(row, "status") == Some("denied"))
    {
        let last = next - 1;
        let mut map = outcome_at("denied", &effects[last], last);
        map.insert("failure".into(), classify(&rows[last])?);
        (Value::Object(map), false)
    } else if stopped {
        let last = next - 1;
        let mut map = outcome_at("rejected", &effects[last], last);
        map.insert("code".into(), rows[last]["status"].clone());
        (Value::Object(map), true)
    } else if next == effects.len() {
        let mut map = Map::new();
        map.insert("status".into(), "committed".into());
        map.insert("results".into(), Value::Array(entries));
        (Value::Object(map), true)
    } else {
        return Err(Diag::new(
            "INVALID",
            "/rows",
            "The program stopped before its last effect with no failure",
        ));
    };
    let mut map = Map::new();
    let receipt = match request.get("receipt").filter(|receipt| !receipt.is_null()) {
        Some(_) if keyed => record(request, &outcome)?,
        _ => Value::Null,
    };
    map.insert("outcome".into(), outcome);
    map.insert("receipt".into(), receipt);
    map.insert("publications".into(), Value::Array(Vec::new()));
    Ok(Value::Object(map))
}

/// `actions/tx2/interpret`: `{effects, rows, failure?, receipt?}` to
/// `{outcome, receipt, publications}`.
///
/// `effects` is the admitted effect list (`id`, `kind`, and `on_conflict` for inserts). `rows`
/// are the status rows the host's program returned in order, one per effect at most. `failure`
/// is the raw native failure (`sqlstate`, `constraint?`, `refusals?`) of the next effect.
/// `receipt` is `{scope_digest, binding_digest, issued_at}` of a keyed call and is omitted for
/// a keyless one. A committed or rejected outcome of a keyed call comes with the record to store;
/// `denied`, `retry` and `failed` never do.
pub fn interpret(request: &Value) -> Value {
    if !request.is_object() {
        return invalid("", "An interpret request is an object");
    }
    interpret_checked(request).unwrap_or_else(|diag| diagnostics(&[diag]))
}
