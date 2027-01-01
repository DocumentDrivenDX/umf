// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value as Json};

use super::derive::{compute, key_text, roots, shapes};
use super::{array, element_of, model, text, Lowering};
use crate::eval::Evaluator;
use crate::tree::{Node, Parser};
use crate::{invalid, load_clock, rule_tree, Diag};

const MAX_ROWS: usize = 10_000;

pub fn preview(request: &Json) -> Json {
    match run(request) {
        Ok(result) => result,
        Err(diags) => crate::diagnostics(&diags),
    }
}

fn preview_rows(
    doc: &Json,
    request: &Json,
    shapes: &BTreeMap<String, super::derive::Shape>,
) -> Result<BTreeMap<String, BTreeMap<String, Json>>, Vec<Diag>> {
    let payload = &doc["extensions"]["umf.app"];
    let mut given: Vec<(String, String, &Json)> = Vec::new();
    match request.get("rows") {
        None | Some(Json::Null) => {
            for (i, records) in array(&payload["samples"], "records").iter().enumerate() {
                let record = element_of(&records["record"])
                    .unwrap_or_default()
                    .to_string();
                for (r, row) in array(records, "rows").iter().enumerate() {
                    let at = format!("/extensions/umf.app/samples/records/{i}/rows/{r}");
                    given.push((record.clone(), at, row));
                }
            }
        }
        Some(rows) => {
            let Some(records) = rows.get("records").and_then(Json::as_object) else {
                return Err(invalid(
                    "/rows/records",
                    "Rows are {records: {<record id>: {rows}}}",
                ));
            };
            for (record, members) in records {
                for (r, row) in array(members, "rows").iter().enumerate() {
                    given.push((
                        record.clone(),
                        format!("/rows/records/{record}/rows/{r}"),
                        row,
                    ));
                }
            }
        }
    }
    if given.len() > MAX_ROWS {
        return Err(vec![Diag::new(
            "APP_PREVIEW_LIMIT",
            "/rows",
            "A preview holds at most 10000 rows",
        )]);
    }
    let mut rows: BTreeMap<String, BTreeMap<String, Json>> = BTreeMap::new();
    for (record, at, row) in given {
        let Some(shape) = shapes.get(&record) else {
            return Err(invalid(&at, "The rows name no record of the document"));
        };
        let Some(object) = row.as_object() else {
            return Err(invalid(&at, "A row is an object"));
        };
        let Some(key) = key_text(object, &shape.key) else {
            return Err(invalid(
                &format!("{at}/{}", shape.key),
                "A row has a text or number key",
            ));
        };
        if rows
            .entry(record)
            .or_default()
            .insert(key, row.clone())
            .is_some()
        {
            return Err(vec![Diag::new(
                "CONFLICT",
                &at,
                "Two rows of a record share a key",
            )]);
        }
    }
    Ok(rows)
}

fn run(request: &Json) -> Result<Json, Vec<Diag>> {
    let Some(doc) = request.get("document").filter(|doc| doc.is_object()) else {
        return Err(invalid("/document", "A document is an object"));
    };
    let errors: Vec<Diag> = super::validate(doc)
        .into_iter()
        .filter(|finding| finding.severity == "error")
        .map(|finding| Diag {
            code: finding.code,
            path: finding.path,
            message: finding.message,
        })
        .collect();
    if !errors.is_empty() {
        return Err(errors);
    }
    let Some(identity) = request.get("identity").filter(|i| i.is_object()) else {
        return Err(invalid(
            "/identity",
            "An identity is {key, roles?, groups?}",
        ));
    };
    if identity.get("key").and_then(Json::as_str).is_none() {
        return Err(invalid("/identity/key", "The identity has a text key"));
    }
    let clock = load_clock(request)?;
    let payload = &doc["extensions"]["umf.app"];
    let model = model(doc);
    let shapes = shapes(doc, &model);
    let Some(read) = request.get("read").and_then(Json::as_str) else {
        return Err(invalid("/read", "A read names the record it reads"));
    };
    if !shapes.contains_key(read) {
        return Err(invalid("/read", "The read names no record of the document"));
    }
    let rows = preview_rows(doc, request, &shapes)?;

    let mut index: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut nodes: BTreeMap<usize, Node> = BTreeMap::new();
    let derived_roots: BTreeSet<String> = ["user", "app", "row"].map(String::from).into();
    for (i, value) in array(payload, "derived").iter().enumerate() {
        let record = element_of(&value["record"]).unwrap_or_default();
        index.insert((record.to_string(), text(value, "name").to_string()), i);
        let path = format!("{}/derived/{i}/expression", super::APP);
        let tree = Parser::parse(&rule_tree(&value["expression"], &path)?, &derived_roots)?;
        nodes.insert(i, tree);
    }
    let no_params = BTreeMap::new();
    let lowering = Lowering {
        model: &model,
        derived: &index,
        nodes: &nodes,
        params: &no_params,
    };
    let when_roots: BTreeSet<String> = ["user", "row"].map(String::from).into();
    let mut rules: Vec<(usize, BTreeSet<String>, Option<Node>)> = Vec::new();
    for (i, rule) in array(payload, "access").iter().enumerate() {
        if element_of(&rule["record"]) != Some(read) {
            continue;
        }
        let roles = array(rule, "roles")
            .iter()
            .filter_map(|role| role.as_str().map(str::to_string))
            .collect();
        let node = match rule.get("when") {
            Some(when) => {
                let path = format!("{}/access/{i}/when", super::APP);
                let node = Parser::parse(&rule_tree(when, &path)?, &when_roots)?;
                if !lowering.lowers(&node, Some(read), 0) {
                    return Err(vec![Diag::new(
                        "APP_NOT_LOWERED",
                        &path,
                        "The rule does not lower to a row rule, so a host would refuse the document; the preview does not serve it",
                    )]);
                }
                Some(node)
            }
            None => None,
        };
        rules.push((i, roles, node));
    }

    let held: BTreeSet<String> = array(identity, "roles")
        .iter()
        .filter_map(|role| role.as_str().map(str::to_string))
        .collect();
    let computed = compute(doc, identity, &rows, clock.as_ref())?;
    let scope = roots(doc, identity, &computed.data)?;
    let mut visible: Vec<&Json> = Vec::new();
    let mut failures = Vec::new();
    let stored = computed
        .data
        .records
        .get(read)
        .map_or(&[][..], |r| &r.rows[..]);
    for row in stored {
        let crate::value::Value::Row(fields) = row else {
            continue;
        };
        let Some(crate::value::Value::Text(key)) = fields.get("$key") else {
            continue;
        };
        let mut admitted = false;
        for (i, roles, node) in &rules {
            if roles.is_disjoint(&held) {
                continue;
            }
            let holds = match node {
                None => true,
                Some(node) => {
                    let mut roots = scope.clone();
                    roots.insert("row".into(), row.clone());
                    let mut evaluator = Evaluator {
                        data: Some(&computed.data),
                        clock: clock.as_ref(),
                        applications: 0,
                    };
                    match evaluator.run(node, &roots) {
                        Ok(crate::value::Value::Bool(flag)) => flag,
                        Ok(_) => false,
                        Err(diag) => {
                            failures.push(json!({
                                "record": read,
                                "key": key,
                                "rule": text(&array(payload, "access")[*i], "id"),
                                "code": diag.code,
                                "path": diag.path,
                            }));
                            false
                        }
                    }
                }
            };
            if holds {
                admitted = true;
                break;
            }
        }
        if admitted {
            if let Some(original) = rows.get(read).and_then(|set| set.get(key)) {
                visible.push(original);
            }
        }
    }
    let mut data = Map::new();
    data.insert(read.to_string(), json!({"items": visible}));
    Ok(json!({
        "response": {"readSet": read, "consistency": "snapshot", "data": data},
        "nodes": {read: {"record": read}},
        "errors": failures,
    }))
}
