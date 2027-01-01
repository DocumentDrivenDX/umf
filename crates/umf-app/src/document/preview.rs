// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value as Json};

use super::derive::{data_json, key_text, roots, shapes};
use super::{array, element_of, model, text};
use crate::eval::{Data, Evaluator};
use crate::tree::Parser;
use crate::value::Value;
use crate::{invalid, load_clock, load_data, Diag};

const MAX_ROWS: usize = 10_000;

pub fn preview(request: &Json) -> Json {
    match run(request) {
        Ok(result) => result,
        Err(diags) => crate::diagnostics(&diags),
    }
}

pub(super) fn preview_rows(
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

pub(super) struct Scope<'a> {
    pub selects: BTreeMap<String, &'a Json>,
    pub data: &'a Data,
    pub names: BTreeMap<String, String>,
    pub roots: BTreeMap<String, Value>,
    pub held: BTreeSet<String>,
    pub subject: String,
    pub clock: Option<&'a crate::dates::Instant>,
}

fn field_name(scope: &Scope, reference: &Json) -> Result<String, Diag> {
    element_of(reference)
        .and_then(|id| scope.names.get(id))
        .cloned()
        .ok_or_else(|| {
            Diag::new(
                "APP_NOT_LOWERED",
                "",
                "A rule names a field the document does not have",
            )
        })
}

fn literal(lit: &Json) -> Json {
    if let Some(text) = lit.get("string") {
        return text.clone();
    }
    if let Some(flag) = lit.get("boolean") {
        return flag.clone();
    }
    for key in ["integerToken", "decimalToken"] {
        if let Some(token) = lit.get(key).and_then(Json::as_str) {
            return serde_json::from_str(token).unwrap_or(Json::Null);
        }
    }
    Json::Null
}

fn tree(scope: &Scope, expr: &Json) -> Result<Json, Diag> {
    let two = |scope: &Scope| -> Result<Vec<Json>, Diag> {
        Ok(vec![
            tree(scope, &expr["left"])?,
            tree(scope, &expr["right"])?,
        ])
    };
    Ok(match text(expr, "op") {
        "field" => json!({"var": format!("row.{}", field_name(scope, &expr["field"])?)}),
        "literal" => literal(&expr["value"]),
        "eq" => json!({"==": two(scope)?}),
        "ne" => json!({"!=": two(scope)?}),
        "lt" => json!({"<": two(scope)?}),
        "le" => json!({"<=": two(scope)?}),
        "gt" => json!({">": two(scope)?}),
        "ge" => json!({">=": two(scope)?}),
        "and" | "or" => {
            let args: Vec<Json> = array(expr, "args")
                .iter()
                .map(|arg| tree(scope, arg))
                .collect::<Result<_, _>>()?;
            json!({ text(expr, "op"): args })
        }
        "not" => json!({"not": [tree(scope, &expr["arg"])?]}),
        "isNull" => json!({"not": [{"present": [tree(scope, &expr["arg"])?]}]}),
        "in" => json!({"in": [
            tree(scope, &expr["arg"])?,
            array(expr, "values").iter().map(literal).collect::<Vec<_>>(),
        ]}),
        _ => {
            return Err(Diag::new(
                "APP_NOT_LOWERED",
                "",
                "The lowered rule has an expression this preview does not know",
            ))
        }
    })
}

fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::Text(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

pub(super) fn visible(
    scope: &Scope,
    record: &str,
    row: &Value,
    stack: &mut Vec<(String, String)>,
) -> Result<bool, Diag> {
    let Some(select) = scope.selects.get(record) else {
        return Ok(false);
    };
    let Value::Row(fields) = row else {
        return Ok(false);
    };
    let key = match fields.get("$key") {
        Some(Value::Text(key)) => key.clone(),
        _ => return Ok(false),
    };
    let entry = (record.to_string(), key);
    if stack.contains(&entry) {
        return Err(Diag::new(
            "APP_NOT_LOWERED",
            "",
            "Row rules of related records read each other in a cycle",
        ));
    }
    stack.push(entry);
    let result = admits(scope, select, record, row, stack);
    stack.pop();
    result
}

fn admits(
    scope: &Scope,
    rule: &Json,
    record: &str,
    row: &Value,
    stack: &mut Vec<(String, String)>,
) -> Result<bool, Diag> {
    let Value::Row(fields) = row else {
        return Ok(false);
    };
    Ok(match text(rule, "kind") {
        "allow" => true,
        "deny" => false,
        "memberOfRole" => scope.held.contains(text(rule, "role")),
        "owner" => {
            let name = field_name(scope, &rule["field"])?;
            fields
                .get(&name)
                .and_then(text_of)
                .is_some_and(|value| value == scope.subject)
        }
        "any" | "all" => {
            let all = text(rule, "kind") == "all";
            for inner in array(rule, "rules") {
                if admits(scope, inner, record, row, stack)? != all {
                    return Ok(!all);
                }
            }
            all
        }
        "where" => {
            let expression = tree(scope, &rule["expr"])?;
            let parsed = Parser::parse(&expression, &["row".to_string()].into())
                .map_err(|mut d| d.remove(0))?;
            let mut roots = scope.roots.clone();
            roots.insert("row".into(), row.clone());
            let mut evaluator = Evaluator {
                data: Some(scope.data),
                clock: scope.clock,
                applications: 0,
            };
            matches!(evaluator.run(&parsed, &roots)?, Value::Bool(true))
        }
        "via" => {
            let [step] = array(rule, "path") else {
                return Err(Diag::new(
                    "APP_NOT_LOWERED",
                    "",
                    "A lowered via path has exactly one relationship step",
                ));
            };
            let Some(found) = scope
                .data
                .relationships
                .iter()
                .find(|rel| rel.id == text(step, "id"))
            else {
                return Err(Diag::new(
                    "APP_NOT_LOWERED",
                    "",
                    "The lowered rule names a relationship the document does not have",
                ));
            };
            let forward = text(step, "direction") == "forward";
            let (other, own, theirs) = if forward {
                (&found.target, found.field.as_str(), "$key")
            } else {
                (&found.source, "$key", found.field.as_str())
            };
            let Some(own) = fields.get(own).and_then(text_of) else {
                return Ok(false);
            };
            let candidates = scope
                .data
                .records
                .get(other)
                .map_or(&[][..], |r| &r.rows[..]);
            for candidate in candidates {
                let Value::Row(theirs_fields) = candidate else {
                    continue;
                };
                if theirs_fields.get(theirs).and_then(text_of).as_deref() == Some(own.as_str())
                    && admits(scope, &rule["rule"], other, candidate, stack)?
                    && visible(scope, other, candidate, stack)?
                {
                    return Ok(true);
                }
            }
            false
        }
        _ => {
            return Err(Diag::new(
                "APP_NOT_LOWERED",
                "",
                "The lowered rule has a kind this preview does not know",
            ))
        }
    })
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
    let Some(subject) = identity.get("key").and_then(Json::as_str) else {
        return Err(invalid("/identity/key", "The identity has a text key"));
    };
    let clock = load_clock(request)?;
    let payload = &doc["extensions"]["umf.app"];
    let model = model(doc);
    let shapes = shapes(doc, &model);
    let Some(lowered) = request.get("lowered").filter(|l| l.is_object()) else {
        return Err(invalid(
            "/lowered",
            "The lowered document is the output of app.lower",
        ));
    };
    if let Some(invoke) = request.get("invoke") {
        let mut names = BTreeMap::new();
        for module in array(doc, "modules") {
            for element in array(module, "elements") {
                if text(element, "kind") == "field" {
                    names.insert(
                        text(element, "id").to_string(),
                        text(element, "name").to_string(),
                    );
                }
            }
        }
        let context = super::preview_write::Context {
            doc,
            model: &model,
            shapes: &shapes,
            selects: array(lowered, "rules")
                .iter()
                .map(|rule| (text(rule, "record").to_string(), &rule["select"]))
                .collect(),
            names,
            identity,
            subject,
            clock: clock.as_ref(),
        };
        let rows = preview_rows(doc, request, &shapes)?;
        return super::preview_write::write(&context, lowered, invoke, rows);
    }
    let Some(read) = request.get("read").and_then(Json::as_str) else {
        return Err(invalid(
            "/read",
            "A read names a read set of the lowered document",
        ));
    };
    let Some(read_set) = array(lowered, "readSets")
        .iter()
        .find(|set| text(set, "id") == read)
    else {
        return Err(invalid(
            "/read",
            "The read names no read set of the lowered document",
        ));
    };
    let node_map = read_set["nodes"].clone();
    let Some(roots_of_set) = node_map.as_object() else {
        return Err(invalid("/lowered/readSets", "A read set has a nodes map"));
    };
    let rows = preview_rows(doc, request, &shapes)?;
    let data = load_data(&data_json(doc, payload, &model, &shapes, &rows))?;
    let mut names = BTreeMap::new();
    for module in array(doc, "modules") {
        for element in array(module, "elements") {
            if text(element, "kind") == "field" {
                names.insert(
                    text(element, "id").to_string(),
                    text(element, "name").to_string(),
                );
            }
        }
    }
    let selects = array(lowered, "rules")
        .iter()
        .map(|rule| (text(rule, "record").to_string(), &rule["select"]))
        .collect();
    let scope = Scope {
        selects,
        roots: roots(doc, identity, &data)?,
        data: &data,
        names,
        held: array(identity, "roles")
            .iter()
            .filter_map(|role| role.as_str().map(str::to_string))
            .collect(),
        subject: subject.to_string(),
        clock: clock.as_ref(),
    };
    let mut response_data = Map::new();
    let mut failures = Vec::new();
    for (name, node) in roots_of_set {
        let record = text(node, "record");
        let mut items: Vec<&Json> = Vec::new();
        for row in data.records.get(record).map_or(&[][..], |r| &r.rows[..]) {
            let Value::Row(fields) = row else { continue };
            let Some(Value::Text(key)) = fields.get("$key") else {
                continue;
            };
            match visible(&scope, record, row, &mut Vec::new()) {
                Ok(true) => {
                    if let Some(original) = rows.get(record).and_then(|set| set.get(key)) {
                        items.push(original);
                    }
                }
                Ok(false) => {}
                Err(diag) => failures.push(json!({
                    "record": record,
                    "key": key,
                    "code": diag.code,
                    "path": diag.path,
                })),
            }
        }
        response_data.insert(name.clone(), json!({"items": items}));
    }
    Ok(json!({
        "response": {"readSet": read, "consistency": "snapshot", "data": response_data},
        "nodes": node_map,
        "errors": failures,
    }))
}
