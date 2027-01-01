// SPDX-License-Identifier: MIT OR Apache-2.0
//! `app.lower` for actions (CONTRACT-092 "Actions" and "Widened lowering for preconditions"):
//! one `tx/2` action per recipe action, with the leading entity asserts (D-18), entity fields
//! and to-one relationships in preconditions (D-18, D-21), and the input checks that `app.bind`
//! decides (D-20, D-22). An action that does not lower whole is reported `APP_NOT_LOWERED` and
//! not emitted.
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value as Json};

use super::lowering::{ActionScope, Lowering, Rule, Target};
use super::{array, element_of, text, Model};
use crate::rule_tree;
use crate::tree::{Node, Parser};

type Res<T> = Result<T, String>;

const ROWS_OPS: [&str; 13] = [
    "rows", "related", "some", "all", "count", "sum", "min", "max", "filter", "map", "distinct",
    "first", "last",
];

struct Param {
    id: String,
    record: Option<String>,
    field: Option<String>,
    required: bool,
}

pub(super) struct Lowered {
    pub actions: Vec<Json>,
    pub not_lowered: Vec<Json>,
}

pub(super) struct Context<'a> {
    pub doc: &'a Json,
    pub payload: &'a Json,
    pub model: &'a Model,
    pub derived: &'a BTreeMap<(String, String), usize>,
    pub nodes: &'a BTreeMap<usize, Node>,
}

fn field_names(doc: &Json) -> BTreeMap<String, &Json> {
    array(doc, "modules")
        .iter()
        .flat_map(|module| array(module, "elements"))
        .filter(|element| text(element, "kind") == "field")
        .map(|element| (text(element, "id").to_string(), element))
        .collect()
}

fn name_of(model: &Model, record: &str, field_id: &str) -> Option<String> {
    model
        .records
        .get(record)?
        .names
        .iter()
        .find(|(_, id)| id.as_str() == field_id)
        .map(|(name, _)| name.clone())
}

fn owner_of(model: &Model, field_id: &str) -> Option<String> {
    model
        .records
        .iter()
        .find(|(_, record)| record.members.contains(field_id))
        .map(|(id, _)| id.clone())
}

fn key_name(model: &Model, record: &str) -> Option<String> {
    let found = model.records.get(record)?;
    name_of(model, record, found.key_fields.first()?)
}

fn literal(value: &Json) -> Res<Json> {
    if value.is_null() {
        return Ok(Json::Null);
    }
    if let Some(flag) = value.get("boolean") {
        return Ok(flag.clone());
    }
    if let Some(text) = value.get("string") {
        return Ok(text.clone());
    }
    for token in ["integerToken", "decimalToken"] {
        if let Some(text) = value.get(token).and_then(Json::as_str) {
            return Ok(match text.parse::<i64>() {
                Ok(whole) if (-(1 << 53)..(1 << 53)).contains(&whole) => json!(whole),
                _ => json!(text),
            });
        }
    }
    Err("A literal is null, a boolean, a number or text".into())
}

fn input_or_literal(value: &Json) -> Res<Json> {
    match (
        value.get("parameter").and_then(Json::as_str),
        value.get("literal"),
    ) {
        (Some(parameter), _) => Ok(json!({"input": parameter})),
        (_, Some(value)) => literal(value),
        _ => Err("A value is a parameter or a literal".into()),
    }
}

fn collect(node: &Node, variables: &mut Vec<String>, ops: &mut BTreeSet<String>) {
    match node {
        Node::Lit { .. } => {}
        Node::List { items, .. } => items.iter().for_each(|item| collect(item, variables, ops)),
        Node::Op { name, args, .. } => {
            if name == "var" {
                if let Some(path) = args.first().and_then(Node::literal_text) {
                    variables.push(path.to_string());
                }
            } else {
                ops.insert(name.clone());
            }
            args.iter().for_each(|arg| collect(arg, variables, ops));
        }
    }
}

/// What a precondition reads: the paths of its variables and the operators it applies.
pub(crate) fn reads(node: &Node) -> (Vec<String>, BTreeSet<String>) {
    let mut found = Vec::new();
    let mut ops = BTreeSet::new();
    collect(node, &mut found, &mut ops);
    (found, ops)
}

pub(crate) fn reads_clock(ops: &BTreeSet<String>) -> bool {
    ["today", "now", "short-date"]
        .iter()
        .any(|op| ops.contains(*op))
}

fn refuse(path: String, reason: impl Into<String>) -> Json {
    json!({"code": "APP_NOT_LOWERED", "path": path, "message": reason.into()})
}

pub(super) fn lower_actions(cx: &Context<'_>) -> Lowered {
    let mut out = Lowered {
        actions: Vec::new(),
        not_lowered: Vec::new(),
    };
    let fields = field_names(cx.doc);
    let foreign_keys: BTreeMap<String, String> = array(cx.payload, "foreignKeys")
        .iter()
        .filter_map(|fk| {
            let relationship = cx
                .model
                .relationships
                .iter()
                .find(|rel| rel.id == text(fk, "relationship"))?;
            let field = element_of(&fk["field"])?;
            Some((
                relationship.id.clone(),
                name_of(cx.model, &relationship.source, field)?,
            ))
        })
        .collect();
    for (m, module) in array(cx.doc, "modules").iter().enumerate() {
        let actions = module
            .pointer("/extensions/umf.actions")
            .map_or(&[][..], |actions| array(actions, "actions"));
        for (a, action) in actions.iter().enumerate() {
            let path = format!("/modules/{m}/extensions/umf.actions/actions/{a}");
            match lower_one(
                cx,
                &fields,
                &foreign_keys,
                text(module, "id"),
                action,
                &path,
            ) {
                Ok(lowered) => out.actions.push(lowered),
                Err((at, reason)) => out.not_lowered.push(refuse(at, reason)),
            }
        }
    }
    out
}

fn lower_one(
    cx: &Context<'_>,
    fields: &BTreeMap<String, &Json>,
    foreign_keys: &BTreeMap<String, String>,
    module: &str,
    action: &Json,
    path: &str,
) -> Result<Json, (String, String)> {
    let at = |suffix: &str| format!("{path}{suffix}");
    let binding = &action["binding"];
    if text(binding, "kind") != "recipe" {
        return Err((
            at("/binding"),
            "A handler action is not lowered in this version (track C)".into(),
        ));
    }
    let version = text(&binding["profile"], "version");
    let roles: Vec<&str> = array(&action["authorization"], "roles")
        .iter()
        .filter_map(Json::as_str)
        .collect();
    if text(&action["authorization"], "kind") != "roles" {
        return Err((
            at("/authorization"),
            "Only role authorization is lowered".into(),
        ));
    }

    let mut params: Vec<Param> = Vec::new();
    let mut entities: BTreeMap<String, String> = BTreeMap::new();
    let mut values: BTreeSet<String> = BTreeSet::new();
    let mut parameters = Vec::new();
    for (p, param) in array(action, "parameters").iter().enumerate() {
        let id = text(param, "id").to_string();
        let required = param
            .get("required")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        if text(param, "kind") == "entity" {
            let record = element_of(&param["target"]).unwrap_or_default().to_string();
            let key = key_name(cx.model, &record).ok_or_else(|| {
                (
                    at(&format!("/parameters/{p}")),
                    "The entity has no key".to_string(),
                )
            })?;
            entities.insert(id.clone(), record.clone());
            parameters.push(
                json!({"id": id, "kind": "entity", "record": record, "key": key, "required": true}),
            );
            params.push(Param {
                id,
                record: Some(record),
                field: None,
                required: true,
            });
        } else {
            let field_id = element_of(&param["field"]).unwrap_or_default().to_string();
            let record = owner_of(cx.model, &field_id);
            let name = record
                .as_deref()
                .and_then(|record| name_of(cx.model, record, &field_id));
            let element = fields.get(&field_id);
            values.insert(id.clone());
            parameters.push(json!({
                "id": id,
                "kind": "value",
                "record": record,
                "field": name,
                "type": element.map_or("", |element| text(element, "scalarType")),
                "facets": element.and_then(|element| element.get("facets")).cloned().unwrap_or(Json::Null),
                "allowedValues": element.and_then(|element| element.get("allowedValues")).cloned().unwrap_or(Json::Null),
                "required": required,
            }));
            params.push(Param {
                id,
                record,
                field: name,
                required,
            });
        }
    }
    let param_of = |id: &str| params.iter().find(|param| param.id == id);

    let scope = ActionScope {
        values: values.clone(),
        foreign_keys: foreign_keys.clone(),
    };
    let lowering = Lowering {
        model: cx.model,
        derived: cx.derived,
        nodes: cx.nodes,
        params: &entities,
        target: Target::Action,
        action: Some(&scope),
    };

    let mut effects: Vec<Json> = Vec::new();
    let mut failures = Map::new();
    let mut indexed: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut index_key = |record: &str| {
        if let Some(key) = key_name(cx.model, record) {
            indexed.entry(record.to_string()).or_default().insert(key);
        }
    };

    for param in params
        .iter()
        .filter(|param| param.record.is_some() && entities.contains_key(&param.id))
    {
        let record = param.record.clone().unwrap_or_default();
        let key = key_name(cx.model, &record).unwrap_or_default();
        index_key(&record);
        let id = format!("found-{}", param.id);
        failures.insert(id.clone(), json!({"code": "NOT_FOUND", "field": param.id}));
        effects.push(json!({
            "id": id, "kind": "assert", "record": record,
            "where": {"eq": [key, {"input": param.id}]},
            "limit": 1, "expect": {"min": 1, "max": 1},
        }));
    }

    let mut input_checks = Vec::new();
    let mut clock = false;
    for (c, condition) in array(action, "preconditions").iter().enumerate() {
        let cpath = at(&format!("/preconditions/{c}/rule"));
        let tree = rule_tree(&condition["rule"], &cpath)
            .map_err(|diags| (cpath.clone(), diags[0].message.clone()))?;
        let roots: BTreeSet<String> = ["user", "params"].map(String::from).into();
        let node = Parser::parse(&tree, &roots)
            .map_err(|diags| (cpath.clone(), diags[0].message.clone()))?;
        let (variables, ops) = reads(&node);
        let entity_read = variables.iter().any(|variable| {
            let parts: Vec<&str> = variable.split('.').collect();
            parts[0] == "params" && parts.len() >= 3 && entities.contains_key(parts[1])
        });
        let failure = &condition["failure"];
        let reads_rows = ops.iter().any(|op| ROWS_OPS.contains(&op.as_str()));
        if !entity_read && !reads_rows {
            clock |= reads_clock(&ops);
            input_checks.push(json!({
                "id": text(condition, "id"),
                "rule": condition["rule"],
                "failure": {"code": text(failure, "code"), "message": text(failure, "message")},
            }));
            continue;
        }
        let lowered = lowering
            .lower(&node, None)
            .and_then(|rule| match rule {
                Rule::Where(expr) => lowering.action_predicate(&expr),
                _ => Err("The condition mixes a role test with a stored field; a role test is an input check".into()),
            })
            .map_err(|reason| (cpath.clone(), reason))?;
        let (param, predicate) = lowered;
        let record = entities.get(&param).cloned().unwrap_or_default();
        let key = key_name(cx.model, &record).unwrap_or_default();
        index_key(&record);
        let id = format!("pre-{}", text(condition, "id"));
        failures.insert(
            id.clone(),
            json!({"code": text(failure, "code"), "message": text(failure, "message")}),
        );
        effects.push(json!({
            "id": id, "kind": "assert", "record": record,
            "where": {"and": [{"eq": [key, {"input": param}]}, predicate]},
            "limit": 1, "expect": {"min": 1, "max": 1},
        }));
    }

    let mut keys: Vec<String> = Vec::new();
    let mut created: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut omit = Vec::new();
    for (e, effect) in array(binding, "effects").iter().enumerate() {
        let epath = at(&format!("/binding/effects/{e}"));
        let fail = |reason: &str| (epath.clone(), reason.to_string());
        let id = text(effect, "id").to_string();
        let assignments = |record: &str, omit: &mut Vec<Json>| -> Res<Map<String, Json>> {
            let mut row = Map::new();
            for assignment in array(effect, "values") {
                let field_id = element_of(&assignment["field"]).unwrap_or_default();
                let name = name_of(cx.model, record, field_id)
                    .ok_or_else(|| format!("{field_id} is not a field of {record}"))?;
                if let Some(parameter) = assignment["value"].get("parameter").and_then(Json::as_str)
                {
                    let optional = param_of(parameter)
                        .is_some_and(|param| !param.required && param.field.is_some());
                    if optional && version == "2" {
                        omit.push(json!({"effect": id, "field": name, "parameter": parameter}));
                    }
                }
                row.insert(name, input_or_literal(&assignment["value"])?);
            }
            Ok(row)
        };
        let target_of = |entity: &Json| -> Res<(String, Json, String)> {
            if let Some(parameter) = entity.get("parameter").and_then(Json::as_str) {
                let record = entities
                    .get(parameter)
                    .ok_or_else(|| format!("{parameter} is not an entity parameter"))?;
                return Ok((
                    record.clone(),
                    json!({"input": parameter}),
                    parameter.to_string(),
                ));
            }
            let made = entity
                .get("created")
                .and_then(Json::as_str)
                .unwrap_or_default();
            created
                .get(made)
                .map(|(record, key)| (record.clone(), json!({"input": key}), key.clone()))
                .ok_or_else(|| format!("{made} is not created earlier in the action"))
        };
        match text(effect, "kind") {
            "create" => {
                let record = element_of(&effect["record"])
                    .unwrap_or_default()
                    .to_string();
                let key = text(effect, "key").to_string();
                let key_field =
                    key_name(cx.model, &record).ok_or_else(|| fail("The record has no key"))?;
                let mut row =
                    assignments(&record, &mut omit).map_err(|reason| (epath.clone(), reason))?;
                row.insert(key_field, json!({"input": key}));
                keys.push(key.clone());
                created.insert(id.clone(), (record.clone(), key));
                effects.push(json!({
                    "id": id, "kind": "insert", "record": record,
                    "rows": [row], "on_conflict": "reject",
                }));
            }
            kind @ ("set" | "delete") => {
                let (record, key, owner) =
                    target_of(&effect["entity"]).map_err(|reason| (epath.clone(), reason))?;
                index_key(&record);
                failures.insert(id.clone(), json!({"code": "NOT_FOUND", "field": owner}));
                let mut lowered = json!({
                    "id": id, "kind": kind, "record": record, "key": key,
                    "expect": {"min": 1, "max": 1},
                });
                if kind == "set" {
                    let row = assignments(&record, &mut omit)
                        .map_err(|reason| (epath.clone(), reason))?;
                    lowered["values"] = Json::Object(row);
                }
                effects.push(lowered);
            }
            kind @ ("link" | "unlink") => {
                if effect.get("association").is_some() {
                    return Err(fail("A many-to-many association is not lowered"));
                }
                let relationship = cx
                    .model
                    .relationships
                    .iter()
                    .find(|rel| rel.id == text(&effect["relationship"], "relationship"))
                    .ok_or_else(|| fail("The relationship is not in the document"))?;
                let fk = foreign_keys
                    .get(&relationship.id)
                    .ok_or_else(|| fail("The relationship has no foreignKeys entry"))?;
                let (record, key, owner) =
                    target_of(&effect["source"]).map_err(|reason| (epath.clone(), reason))?;
                let (target_record, target_key, _) =
                    target_of(&effect["target"]).map_err(|reason| (epath.clone(), reason))?;
                if record != relationship.source || target_record != relationship.target {
                    return Err(fail(
                        "The source and target are not the relationship's ends",
                    ));
                }
                index_key(&record);
                failures.insert(id.clone(), json!({"code": "NOT_FOUND", "field": owner}));
                let value = if kind == "link" {
                    target_key
                } else {
                    Json::Null
                };
                effects.push(json!({
                    "id": id, "kind": "set", "record": record, "key": key,
                    "values": {fk.clone(): value}, "expect": {"min": 1, "max": 1},
                }));
            }
            other => {
                return Err(fail(&format!(
                "The effect kind {other} (a notify or custom step) is not lowered in this version"
            )))
            }
        }
    }
    if effects.iter().any(|effect| text(effect, "id").is_empty()) {
        return Err((at("/binding/effects"), "Every effect has an id".into()));
    }

    let mut profiles = BTreeSet::from(["umf.actions.tx/2".to_string()]);
    for effect in &effects {
        profiles.insert(
            if text(effect, "kind") == "insert" {
                "umf.actions.insert/1"
            } else {
                "umf.actions.sets/1"
            }
            .to_string(),
        );
    }
    let indexed_fields: Map<String, Json> = indexed
        .into_iter()
        .map(|(record, names)| (record, json!(names)))
        .collect();
    Ok(json!({
        "id": text(action, "id"),
        "module": module,
        "path": path,
        "profile": version,
        "authorization": {"roles": roles},
        "parameters": parameters,
        "keys": keys,
        "inputChecks": input_checks,
        "clock": clock,
        "omit": omit,
        "failures": failures,
        "tx2": {
            "id": text(action, "id"),
            "profiles": profiles,
            "caller_key": "required",
            "indexed_fields": indexed_fields,
            "effects": effects,
        },
    }))
}
