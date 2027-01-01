// SPDX-License-Identifier: MIT OR Apache-2.0
//! `app.samples` and `app.checks` (CONTRACT-092 "Samples and checks"): the seed rows of a document and
//! its checks as database cases of the fixture format (ADR-010 decision 4).
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value as Json};

use super::derive::shapes;
use super::{array, element_of, model, text};
use crate::{diagnostics, invalid, Diag};

fn checked(request: &Json) -> Result<&Json, Vec<Diag>> {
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
    if errors.is_empty() {
        Ok(doc)
    } else {
        Err(errors)
    }
}

fn record_order(doc: &Json, declared: &[String]) -> Vec<String> {
    let payload = &doc["extensions"]["umf.app"];
    let model = model(doc);
    let mut needs: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for link in array(payload, "foreignKeys") {
        let relationship = text(link, "relationship");
        if let Some(found) = model
            .relationships
            .iter()
            .find(|found| found.id == relationship)
        {
            if found.source != found.target {
                needs
                    .entry(found.source.as_str())
                    .or_default()
                    .insert(found.target.as_str());
            }
        }
    }
    let mut placed: Vec<String> = Vec::new();
    let mut waiting: Vec<&String> = declared.iter().collect();
    while !waiting.is_empty() {
        let next = waiting
            .iter()
            .position(|record| {
                needs.get(record.as_str()).is_none_or(|targets| {
                    targets.iter().all(|target| {
                        placed.iter().any(|done| done == target)
                            || !declared.iter().any(|d| d == target)
                    })
                })
            })
            .unwrap_or(0);
        placed.push(waiting.remove(next).clone());
    }
    placed
}

fn samples_of(doc: &Json) -> Result<Json, Vec<Diag>> {
    let payload = &doc["extensions"]["umf.app"];
    let samples = &payload["samples"];
    let model = model(doc);
    let shapes = shapes(doc, &model);
    let mut given: BTreeMap<String, Vec<Json>> = BTreeMap::new();
    let mut declared: Vec<String> = Vec::new();
    for (i, entry) in array(samples, "records").iter().enumerate() {
        let record = element_of(&entry["record"]).unwrap_or_default().to_string();
        let Some(shape) = shapes.get(&record) else {
            return Err(invalid(
                &format!("/extensions/umf.app/samples/records/{i}/record"),
                "The samples name no record of the document",
            ));
        };
        let mut rows = Vec::new();
        for (r, row) in array(entry, "rows").iter().enumerate() {
            let at = format!("/extensions/umf.app/samples/records/{i}/rows/{r}");
            let Some(object) = row.as_object() else {
                return Err(invalid(&at, "A row is an object"));
            };
            let mut converted = Map::new();
            for (name, value) in object {
                let Some(kind) = shape.types.get(name) else {
                    return Err(invalid(
                        &format!("{at}/{name}"),
                        "The row has a field the record does not have",
                    ));
                };
                let value = if value.is_null() {
                    Json::Null
                } else {
                    crate::bind::fit(&json!({"type": kind}), value)
                        .map_err(|message| invalid(&format!("{at}/{name}"), &message))?
                };
                converted.insert(name.clone(), value);
            }
            rows.push(Json::Object(converted));
        }
        if !declared.contains(&record) {
            declared.push(record.clone());
        }
        given.entry(record).or_default().extend(rows);
    }
    let order = record_order(doc, &declared);
    let records: Vec<Json> = order
        .iter()
        .map(|record| json!({"record": record, "rows": given[record]}))
        .collect();
    let identities: Vec<Json> = array(samples, "identities")
        .iter()
        .map(|identity| {
            let mut map = Map::new();
            map.insert("id".into(), identity["id"].clone());
            map.insert(
                "key".into(),
                identity
                    .get("key")
                    .cloned()
                    .unwrap_or(identity["id"].clone()),
            );
            map.insert("roles".into(), identity["roles"].clone());
            Json::Object(map)
        })
        .collect();
    let mut result = Map::new();
    if let Some(clock) = samples.get("clock") {
        result.insert("clock".into(), clock.clone());
    }
    result.insert("identities".into(), Json::Array(identities));
    result.insert("records".into(), Json::Array(records));
    Ok(Json::Object(result))
}

pub fn samples(request: &Json) -> Json {
    match checked(request).and_then(samples_of) {
        Ok(result) => result,
        Err(diags) => diagnostics(&diags),
    }
}

fn case_of(
    check: &Json,
    index: usize,
    samples: &Json,
    lowered: &BTreeSet<String>,
) -> Result<Json, (String, String)> {
    let clock = check
        .get("clock")
        .or_else(|| samples.get("clock"))
        .cloned()
        .unwrap_or(Json::Null);
    let steps = array(check, "steps");
    let mut statements = vec![json!({"action": {
        "name": "app.load", "clock": clock, "samples": {
            "identities": samples["identities"], "records": samples["records"],
        },
    }})];
    let mut expected = Map::new();
    let mut last = Json::Null;
    for (s, step) in steps.iter().enumerate() {
        let at = format!("/extensions/umf.app/checks/{index}/steps/{s}");
        let identity = array(samples, "identities")
            .iter()
            .find(|identity| identity["id"] == step["as"])
            .ok_or_else(|| {
                (
                    format!("{at}/as"),
                    "The step runs as no sample identity".to_string(),
                )
            })?;
        let person = json!({"key": identity["key"], "roles": identity["roles"]});
        let (action, declared) = if let Some(rule) = step.get("assert") {
            (
                json!({"name": "app.step", "index": s, "as": person, "clock": clock, "assert": rule}),
                json!(true),
            )
        } else {
            let id = text(step, "action");
            if !lowered.contains(id) {
                return Err((
                    format!("{at}/action"),
                    "The action does not lower whole, so its step is not a database case".into(),
                ));
            }
            let outcome = step.get("outcome").and_then(Json::as_str).unwrap_or("ok");
            let mut map = Map::new();
            map.insert("name".into(), "app.step".into());
            map.insert("index".into(), s.into());
            map.insert("as".into(), person);
            map.insert("clock".into(), clock.clone());
            map.insert("action".into(), id.into());
            map.insert(
                "params".into(),
                step.get("params").cloned().unwrap_or_else(|| json!({})),
            );
            if let Some(bind) = step.get("bind") {
                map.insert("bind".into(), bind.clone());
            }
            if let Some(notified) = step.get("notified") {
                map.insert("notified".into(), notified.clone());
            }
            map.insert("declared".into(), outcome.into());
            (Json::Object(map), json!(outcome))
        };
        let name = format!("step-{s}");
        let mut statement = Map::new();
        statement.insert("action".into(), action);
        statement.insert("observe".into(), name.clone().into());
        statements.push(Json::Object(statement));
        if s + 1 == steps.len() {
            last = json!({"result": declared});
        } else {
            expected.insert(name, json!({"result": declared}));
        }
    }
    let mut expect = Map::new();
    expect.insert("result".into(), last["result"].clone());
    if !expected.is_empty() {
        expect.insert("steps".into(), Json::Object(expected));
    }
    Ok(json!({
        "kind": "database",
        "id": text(check, "id"),
        "section": "CONTRACT-092 Samples and checks",
        "statements": statements,
        "expect": expect,
    }))
}

fn checks_of(doc: &Json) -> Result<Json, Vec<Diag>> {
    let payload = &doc["extensions"]["umf.app"];
    let samples = samples_of(doc)?;
    let lowered = crate::lower(&json!({"document": doc}));
    let lowered_ids: BTreeSet<String> = array(&lowered, "actions")
        .iter()
        .map(|action| text(action, "id").to_string())
        .collect();
    let mut cases = Vec::new();
    let mut not_lowered = Vec::new();
    for (index, check) in array(payload, "checks").iter().enumerate() {
        match case_of(check, index, &samples, &lowered_ids) {
            Ok(case) => cases.push(case),
            Err((path, message)) => not_lowered
                .push(json!({"code": "APP_NOT_LOWERED", "path": path, "message": message})),
        }
    }
    Ok(json!({"cases": cases, "notLowered": not_lowered}))
}

pub fn checks(request: &Json) -> Json {
    match checked(request).and_then(checks_of) {
        Ok(result) => result,
        Err(diags) => diagnostics(&diags),
    }
}
