// SPDX-License-Identifier: MIT OR Apache-2.0
//! `app.preview` for writes (CONTRACT-092 "The preview store"): one bound `tx/2` invocation applied
//! to the preview rows. Effects run in order, each over the rows the earlier ones left, and a
//! stopped invocation leaves the rows as they were.
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value as Json};

use super::derive::{data_json, key_text, roots, Shape};
use super::preview::{visible, Scope};
use super::{array, text, Model};
use crate::{invalid, load_data, Diag};

type Rows = BTreeMap<String, BTreeMap<String, Json>>;

pub(super) struct Context<'a> {
    pub doc: &'a Json,
    pub model: &'a Model,
    pub shapes: &'a BTreeMap<String, Shape>,
    pub selects: BTreeMap<String, &'a Json>,
    pub names: BTreeMap<String, String>,
    pub identity: &'a Json,
    pub subject: &'a str,
    pub clock: Option<&'a crate::dates::Instant>,
}

fn unsupported(at: &str, message: &str) -> Vec<Diag> {
    vec![Diag::new("APP_NOT_LOWERED", at, message)]
}

fn operand(value: &Json, inputs: &Json) -> Json {
    match value.get("input").and_then(Json::as_str) {
        Some(name) => inputs.get(name).cloned().unwrap_or(Json::Null),
        None => value.clone(),
    }
}

fn number(value: &Json) -> Option<f64> {
    value.as_f64()
}

fn compare(left: &Json, right: &Json) -> Option<std::cmp::Ordering> {
    match (left, right) {
        (Json::Number(_), Json::Number(_)) => number(left)?.partial_cmp(&number(right)?),
        (Json::String(a), Json::String(b)) => Some(a.cmp(b)),
        (Json::Bool(a), Json::Bool(b)) => Some(a.cmp(b)),
        _ => None,
    }
}

struct Store<'a> {
    context: &'a Context<'a>,
    rows: Rows,
    inputs: &'a Json,
    errors: Vec<Json>,
}

impl Store<'_> {
    fn visible_rows(&mut self, record: &str) -> Result<Vec<(String, Json)>, Vec<Diag>> {
        let context = self.context;
        let payload = &context.doc["extensions"]["umf.app"];
        let data = load_data(&data_json(
            context.doc,
            payload,
            context.model,
            context.shapes,
            &self.rows,
        ))?;
        let scope = Scope {
            selects: context.selects.clone(),
            roots: roots(context.doc, context.identity, &data)?,
            data: &data,
            names: context.names.clone(),
            held: array(context.identity, "roles")
                .iter()
                .filter_map(|role| role.as_str().map(str::to_string))
                .collect(),
            subject: context.subject.to_string(),
            clock: context.clock,
        };
        let mut seen = BTreeSet::new();
        let mut found = Vec::new();
        for row in data.records.get(record).map_or(&[][..], |r| &r.rows[..]) {
            let crate::value::Value::Row(fields) = row else {
                continue;
            };
            let Some(crate::value::Value::Text(key)) = fields.get("$key") else {
                continue;
            };
            match visible(&scope, record, row, &mut Vec::new()) {
                Ok(true) => {
                    if let Some(original) = self.rows.get(record).and_then(|set| set.get(key)) {
                        if seen.insert(key.clone()) {
                            found.push((key.clone(), original.clone()));
                        }
                    }
                }
                Ok(false) => {}
                Err(diag) => self.errors.push(json!({
                    "record": record,
                    "key": key,
                    "code": diag.code,
                    "path": diag.path,
                })),
            }
        }
        Ok(found)
    }

    fn matches(&mut self, predicate: &Json, row: &Json) -> Result<bool, Vec<Diag>> {
        let Some((name, args)) = predicate.as_object().and_then(|o| o.iter().next()) else {
            return Err(unsupported(
                "",
                "A predicate is an object with one operator",
            ));
        };
        let field = |name: &Json| -> Json {
            name.as_str()
                .and_then(|name| row.get(name))
                .cloned()
                .unwrap_or(Json::Null)
        };
        let pair = |args: &Json| -> Option<(Json, Json)> {
            let [left, right] = args.as_array()?.as_slice() else {
                return None;
            };
            Some((field(left), operand(right, self.inputs)))
        };
        Ok(match name.as_str() {
            "eq" | "ne" | "lt" | "lte" | "gt" | "gte" => {
                let (left, right) = pair(args)
                    .ok_or_else(|| unsupported("", "A comparison takes a field and a value"))?;
                if left.is_null() || right.is_null() {
                    return Ok(false);
                }
                let order = compare(&left, &right);
                match name.as_str() {
                    "eq" => order.is_some_and(|o| o.is_eq()),
                    "ne" => order.is_some_and(|o| o.is_ne()),
                    "lt" => order.is_some_and(|o| o.is_lt()),
                    "lte" => order.is_some_and(|o| o.is_le()),
                    "gt" => order.is_some_and(|o| o.is_gt()),
                    _ => order.is_some_and(|o| o.is_ge()),
                }
            }
            "in" => {
                let parts = args.as_array().map(Vec::as_slice).unwrap_or(&[]);
                let [name, values] = parts else {
                    return Err(unsupported("", "An in takes a field and values"));
                };
                let value = field(name);
                !value.is_null()
                    && values.as_array().into_iter().flatten().any(|candidate| {
                        compare(&value, &operand(candidate, self.inputs)).is_some_and(|o| o.is_eq())
                    })
            }
            "is_null" => field(args).is_null(),
            "not_null" => !field(args).is_null(),
            "and" | "or" => {
                let all = name == "and";
                for inner in args.as_array().into_iter().flatten() {
                    if self.matches(inner, row)? != all {
                        return Ok(!all);
                    }
                }
                all
            }
            "not" => !self.matches(args, row)?,
            "exists" => {
                let target = text(args, "in").to_string();
                let Some(keys) = args["match"].as_object() else {
                    return Err(unsupported("", "An exists names its match"));
                };
                let candidates = self.visible_rows(&target)?;
                for (_, candidate) in candidates {
                    let joined = keys.iter().all(|(theirs, source)| {
                        let own = source
                            .get("field")
                            .and_then(Json::as_str)
                            .and_then(|name| row.get(name));
                        match (own, candidate.get(theirs)) {
                            (Some(own), Some(other)) if !own.is_null() => {
                                compare(own, other).is_some_and(|o| o.is_eq())
                            }
                            _ => false,
                        }
                    });
                    if joined && self.matches(&args["where"], &candidate)? {
                        return Ok(true);
                    }
                }
                false
            }
            _ => {
                return Err(unsupported(
                    "",
                    "The predicate has an operator this preview does not know",
                ))
            }
        })
    }

    fn shape(&self, record: &str) -> Result<&Shape, Vec<Diag>> {
        self.context.shapes.get(record).ok_or_else(|| {
            invalid(
                "/invoke/action/effects",
                "An effect names no record of the document",
            )
        })
    }

    fn values(&self, effect: &Json) -> Map<String, Json> {
        effect["values"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, value)| (name.clone(), operand(value, self.inputs)))
            .collect()
    }
}

fn limit(effect: &Json) -> Result<usize, Vec<Diag>> {
    if effect.get("on_limit").is_some_and(|mode| mode != "reject") {
        return Err(unsupported(
            "/invoke/action/effects",
            "A preview applies on_limit reject only",
        ));
    }
    Ok(effect["limit"].as_u64().unwrap_or(1) as usize)
}

fn bounds(effect: &Json) -> (u64, Option<u64>, bool) {
    let expect = &effect["expect"];
    (
        expect["min"].as_u64().unwrap_or(0),
        expect["max"].as_u64(),
        expect["on_unmet"] == "report",
    )
}

fn stopped(id: &str, status: &str) -> Json {
    json!({"effect": id, "status": status})
}

enum Step {
    Row(Json),
    Stop(Json),
    Failure(Json),
}

fn exact(store: &mut Store, effect: &Json, delete: bool) -> Result<Step, Vec<Diag>> {
    let id = text(effect, "id");
    let record = text(effect, "record");
    let key = key_of(&operand(&effect["key"], store.inputs));
    let (min, _, _) = bounds(effect);
    store.shape(record)?;
    let found = match key {
        Some(key) => store
            .visible_rows(record)?
            .into_iter()
            .find(|(candidate, _)| *candidate == key),
        None => None,
    };
    let changed = u64::from(found.is_some());
    if changed < min {
        return Ok(Step::Stop(stopped(id, "expect_unmet")));
    }
    if let Some((key, row)) = found {
        let assigned = store.values(effect);
        let set = store.rows.entry(record.to_string()).or_default();
        if delete {
            set.remove(&key);
        } else if let Some(fields) = row.as_object() {
            let mut fields = fields.clone();
            fields.extend(assigned);
            set.insert(key, Json::Object(fields));
        }
    }
    Ok(Step::Row(
        json!({"effect": id, "status": "ok", "changed": changed}),
    ))
}

fn key_of(value: &Json) -> Option<String> {
    let mut row = Map::new();
    row.insert("k".into(), value.clone());
    key_text(&row, "k")
}

fn assertion(store: &mut Store, effect: &Json) -> Result<Step, Vec<Diag>> {
    let id = text(effect, "id");
    let record = text(effect, "record");
    store.shape(record)?;
    let ceiling = limit(effect)?;
    let mut matched = 0usize;
    for (_, row) in store.visible_rows(record)? {
        if store.matches(&effect["where"], &row)? {
            matched += 1;
            if matched > ceiling {
                return Ok(Step::Stop(stopped(id, "limit_exceeded")));
            }
        }
    }
    let (min, max, report) = bounds(effect);
    let met = matched as u64 >= min && max.is_none_or(|max| matched as u64 <= max);
    if met {
        return Ok(Step::Row(
            json!({"effect": id, "status": "ok", "matched": matched}),
        ));
    }
    if report {
        return Ok(Step::Row(
            json!({"effect": id, "status": "ok", "matched": matched, "met": false}),
        ));
    }
    Ok(Step::Stop(stopped(id, "expect_unmet")))
}

fn insertion(store: &mut Store, effect: &Json) -> Result<Step, Vec<Diag>> {
    let id = text(effect, "id");
    let record = text(effect, "record").to_string();
    let key_field = store.shape(&record)?.key.clone();
    let mode = effect["on_conflict"].as_str().unwrap_or("reject");
    if !matches!(mode, "reject" | "skip" | "update") {
        return Err(unsupported(
            "/invoke/action/effects",
            "A preview applies on_conflict reject, skip and update",
        ));
    }
    let mut statuses = Vec::new();
    let mut seen = BTreeSet::new();
    let mut pending = Vec::new();
    for (index, source) in array(effect, "rows").iter().enumerate() {
        let at = format!("/invoke/action/effects/{id}/rows/{index}");
        let Some(source) = source.as_object() else {
            return Err(invalid(&at, "A row is an object"));
        };
        let row: Map<String, Json> = source
            .iter()
            .map(|(name, value)| (name.clone(), operand(value, store.inputs)))
            .collect();
        let Some(key) = key_text(&row, &key_field) else {
            return Err(invalid(&at, "A row has a text or number key"));
        };
        if !seen.insert(key.clone()) {
            return Err(invalid(&at, "A key appears once in one insert"));
        }
        pending.push((key, row));
    }
    let original = store.rows.clone();
    for (key, row) in pending {
        let shown = row[&key_field].clone();
        let existing = store
            .rows
            .get(&record)
            .and_then(|set| set.get(&key))
            .cloned();
        match (existing, mode) {
            (None, _) => {
                store
                    .rows
                    .entry(record.clone())
                    .or_default()
                    .insert(key, Json::Object(row));
                statuses.push(json!({"key": shown, "status": "inserted"}));
            }
            (Some(_), "skip") => statuses.push(json!({"key": shown, "status": "exists"})),
            (Some(current), "update") => {
                let mut fields = current.as_object().cloned().unwrap_or_default();
                fields.extend(row);
                store
                    .rows
                    .entry(record.clone())
                    .or_default()
                    .insert(key, Json::Object(fields));
                statuses.push(json!({"key": shown, "status": "updated"}));
            }
            (Some(_), _) => {
                store.rows = original;
                return Ok(Step::Failure(json!({"sqlstate": "23505"})));
            }
        }
    }
    Ok(Step::Row(
        json!({"effect": id, "status": "ok", "statuses": statuses}),
    ))
}

pub(super) fn write(
    context: &Context,
    lowered: &Json,
    invoke: &Json,
    rows: Rows,
) -> Result<Json, Vec<Diag>> {
    let Some(action) = invoke.get("action").filter(|action| action.is_object()) else {
        return Err(invalid(
            "/invoke/action",
            "An invocation is the result of app.bind",
        ));
    };
    let Some(inputs) = invoke.get("inputs").filter(|inputs| inputs.is_object()) else {
        return Err(invalid(
            "/invoke/inputs",
            "An invocation is the result of app.bind",
        ));
    };
    if inputs["$user.key"] != json!(context.subject) {
        return Err(invalid(
            "/invoke/inputs/$user.key",
            "The invocation is bound to the identity",
        ));
    }
    let Some(declared) = array(lowered, "actions")
        .iter()
        .find(|declared| declared["id"] == action["id"])
    else {
        return Err(invalid(
            "/invoke/action/id",
            "The action is not one the lowered document lowers",
        ));
    };
    let effects = array(action, "effects");
    if effects.is_empty() {
        return Err(invalid("/invoke/action/effects", "An action has effects"));
    }
    for (index, effect) in effects.iter().enumerate() {
        let known = array(&declared["tx2"], "effects").iter().any(|candidate| {
            candidate["id"] == effect["id"]
                && candidate["kind"] == effect["kind"]
                && candidate["record"] == effect["record"]
        });
        if !known {
            return Err(invalid(
                &format!("/invoke/action/effects/{index}"),
                "The effect is not one of the lowered action",
            ));
        }
        if !matches!(text(effect, "kind"), "insert" | "assert" | "set" | "delete") {
            return Err(unsupported(
                &format!("/invoke/action/effects/{index}/kind"),
                "A preview applies insert, assert and exact-key set and delete",
            ));
        }
        if matches!(text(effect, "kind"), "set" | "delete") && effect.get("key").is_none() {
            return Err(unsupported(
                &format!("/invoke/action/effects/{index}"),
                "A preview applies exact-key set and delete",
            ));
        }
    }
    let original = rows.clone();
    let mut store = Store {
        context,
        rows,
        inputs,
        errors: Vec::new(),
    };
    let mut status_rows = Vec::new();
    let mut failure: Option<Json> = None;
    for effect in effects {
        let step = match text(effect, "kind") {
            "assert" => assertion(&mut store, effect)?,
            "insert" => insertion(&mut store, effect)?,
            "set" => exact(&mut store, effect, false)?,
            _ => exact(&mut store, effect, true)?,
        };
        match step {
            Step::Row(row) => status_rows.push(row),
            Step::Stop(row) => {
                status_rows.push(row);
                store.rows = original.clone();
                break;
            }
            Step::Failure(raw) => {
                failure = Some(raw);
                store.rows = original.clone();
                break;
            }
        }
    }
    let mut request = Map::new();
    request.insert("effects".into(), json!(effects));
    request.insert("rows".into(), Json::Array(status_rows));
    if let Some(failure) = failure {
        request.insert("failure".into(), failure);
    }
    let result = umf_core::tx2::interpret::interpret(&Json::Object(request));
    let Some(outcome) = result.get("outcome") else {
        return Err(result["diagnostics"]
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
    };
    let committed = outcome["status"] == "committed";
    let kept = if committed { &store.rows } else { &original };
    let mut records = Map::new();
    for (record, set) in kept {
        records.insert(
            record.clone(),
            json!({"rows": set.values().collect::<Vec<_>>()}),
        );
    }
    Ok(json!({
        "outcome": outcome,
        "rows": {"records": records},
        "publications": result["publications"],
        "errors": store.errors,
    }))
}
