// SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value as Json};

use super::{array, element_of, model, text, Env, Walk};
use crate::decimal::Decimal;
use crate::eval::Evaluator;
use crate::tree::{Node, Parser};
use crate::value::{from_json, Value};
use crate::{invalid, load_clock, load_data, rule_tree, Diag};

pub(super) struct Planned {
    pub record: String,
    pub name: String,
    pub node: Node,
    pub id: String,
}

pub(super) struct Shape {
    pub key: String,
    pub types: BTreeMap<String, String>,
}

pub fn derive(request: &Json) -> Json {
    match run(request) {
        Ok(result) => result,
        Err(diags) => crate::diagnostics(&diags),
    }
}

pub(super) fn shapes(doc: &Json, model: &super::Model) -> BTreeMap<String, Shape> {
    let mut fields: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    for module in array(doc, "modules") {
        for element in array(module, "elements") {
            if text(element, "kind") == "field" {
                fields.insert(
                    text(element, "id"),
                    (text(element, "name"), text(element, "scalarType")),
                );
            }
        }
    }
    model
        .records
        .iter()
        .map(|(id, record)| {
            let key = record
                .key_fields
                .first()
                .and_then(|field| fields.get(field.as_str()))
                .map_or_else(String::new, |(name, _)| (*name).to_string());
            let types = record
                .members
                .iter()
                .filter_map(|member| fields.get(member.as_str()))
                .map(|(name, scalar)| ((*name).to_string(), (*scalar).to_string()))
                .collect();
            (id.clone(), Shape { key, types })
        })
        .collect()
}

fn plan(payload: &Json, model: &super::Model) -> Result<Vec<Planned>, Vec<Diag>> {
    let roots: BTreeSet<String> = ["user", "app", "row"].map(String::from).into();
    let mut items = Vec::new();
    let mut index: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (i, value) in array(payload, "derived").iter().enumerate() {
        let record = element_of(&value["record"]).unwrap_or_default().to_string();
        let name = text(value, "name").to_string();
        let path = format!("{}/derived/{i}/expression", super::APP);
        let node = Parser::parse(&rule_tree(&value["expression"], &path)?, &roots)?;
        index.insert((record.clone(), name.clone()), i);
        items.push(Planned {
            record,
            name,
            node,
            id: text(value, "id").to_string(),
        });
    }
    let deps: Vec<BTreeSet<usize>> = items
        .iter()
        .map(|item| {
            let mut walk = Walk {
                model,
                derived: &index,
                reads: BTreeSet::new(),
                reads_rows: false,
            };
            walk.walk(
                &item.node,
                &Env {
                    row: Some(item.record.clone()),
                    item: Some(item.record.clone()),
                    ..Env::default()
                },
            );
            walk.reads
        })
        .collect();
    let mut done: BTreeSet<usize> = BTreeSet::new();
    let mut order = Vec::new();
    while order.len() < items.len() {
        let next = (0..items.len())
            .find(|i| !done.contains(i) && deps[*i].iter().all(|dep| done.contains(dep)));
        let Some(next) = next else {
            return Err(vec![Diag::new(
                "APP_DERIVED_CYCLE",
                &format!("{}/derived", super::APP),
                "Derived values read each other in a cycle",
            )]);
        };
        done.insert(next);
        order.push(next);
    }
    let mut slots: Vec<Option<Planned>> = items.into_iter().map(Some).collect();
    Ok(order.into_iter().filter_map(|i| slots[i].take()).collect())
}

struct Level {
    record: String,
    children: BTreeMap<String, Level>,
}

fn load_nodes(
    nodes: &Json,
    shapes: &BTreeMap<String, Shape>,
    path: &str,
) -> Result<BTreeMap<String, Level>, Vec<Diag>> {
    let Some(object) = nodes.as_object() else {
        return Err(invalid(
            path,
            "Nodes map each node name to {record, children?}",
        ));
    };
    object
        .iter()
        .map(|(name, node)| {
            let at = format!("{path}/{name}");
            let record = node
                .get("record")
                .and_then(Json::as_str)
                .unwrap_or_default();
            if !shapes.contains_key(record) {
                return Err(invalid(
                    &format!("{at}/record"),
                    "The node names no record of the document",
                ));
            }
            let children = match node.get("children") {
                None | Some(Json::Null) => BTreeMap::new(),
                Some(children) => load_nodes(children, shapes, &format!("{at}/children"))?,
            };
            Ok((
                name.clone(),
                Level {
                    record: record.to_string(),
                    children,
                },
            ))
        })
        .collect()
}

pub(super) fn key_text(row: &Map<String, Json>, key: &str) -> Option<String> {
    match row.get(key)? {
        Json::String(text) => Some(text.clone()),
        Json::Number(number) => Decimal::parse(&number.to_string()).map(|d| d.to_string()),
        _ => None,
    }
}

fn members_of(value: &mut Json) -> Vec<&mut Json> {
    if value.get("items").is_some_and(Json::is_array) {
        return value
            .get_mut("items")
            .and_then(Json::as_array_mut)
            .map_or_else(Vec::new, |items| items.iter_mut().collect());
    }
    if value.is_object() {
        vec![value]
    } else {
        Vec::new()
    }
}

fn visit(
    level: &mut Json,
    nodes: &BTreeMap<String, Level>,
    shapes: &BTreeMap<String, Shape>,
    path: &str,
    each: &mut dyn FnMut(&str, &mut Map<String, Json>, &str) -> Result<(), Vec<Diag>>,
) -> Result<(), Vec<Diag>> {
    let Some(object) = level.as_object_mut() else {
        return Err(invalid(path, "A node level is an object"));
    };
    for (name, value) in object.iter_mut() {
        let Some(node) = nodes.get(name) else {
            return Err(invalid(
                &format!("{path}/{name}"),
                "The response has a node that the nodes do not name",
            ));
        };
        let at = format!("{path}/{name}");
        for (index, member) in members_of(value).into_iter().enumerate() {
            let item_path = format!("{at}/items/{index}");
            let Some(row) = member.as_object_mut() else {
                return Err(invalid(&item_path, "A row is an object"));
            };
            let mut children = Map::new();
            for child in node.children.keys() {
                if let Some(value) = row.remove(child) {
                    children.insert(child.clone(), value);
                }
            }
            each(&node.record, row, &item_path)?;
            let mut below = Json::Object(children);
            visit(&mut below, &node.children, shapes, &item_path, each)?;
            if let Json::Object(below) = below {
                row.extend(below);
            }
        }
    }
    Ok(())
}

pub(super) fn data_json(
    doc: &Json,
    payload: &Json,
    model: &super::Model,
    shapes: &BTreeMap<String, Shape>,
    rows: &BTreeMap<String, BTreeMap<String, Json>>,
) -> Json {
    let mut records = Map::new();
    for (id, shape) in shapes {
        let members: Vec<&Json> = rows.get(id).map_or_else(Vec::new, |r| r.values().collect());
        records.insert(
            id.clone(),
            json!({"key": shape.key, "types": shape.types, "rows": members}),
        );
    }
    let field_names: BTreeMap<&str, &str> = array(doc, "modules")
        .iter()
        .flat_map(|module| array(module, "elements"))
        .filter(|element| text(element, "kind") == "field")
        .map(|element| (text(element, "id"), text(element, "name")))
        .collect();
    let relationships: Vec<Json> = model
        .relationships
        .iter()
        .filter_map(|relationship| {
            let key = array(payload, "foreignKeys")
                .iter()
                .find(|fk| text(fk, "relationship") == relationship.id)?;
            let field = field_names.get(element_of(&key["field"])?)?;
            Some(json!({
                "id": relationship.id,
                "name": relationship.name,
                "source": relationship.source,
                "field": field,
                "target": relationship.target,
            }))
        })
        .collect();
    json!({"records": records, "relationships": relationships})
}

pub(super) struct Computed {
    pub data: crate::eval::Data,
    pub errors: Vec<Json>,
    pub planned: Vec<Planned>,
}

pub(super) fn roots(
    doc: &Json,
    identity: &Json,
    data: &crate::eval::Data,
) -> Result<BTreeMap<String, Value>, Vec<Diag>> {
    let payload = &doc["extensions"]["umf.app"];
    let subject = identity
        .get("key")
        .and_then(Json::as_str)
        .unwrap_or_default();
    let mut user = json!({
        "key": subject,
        "roles": identity.get("roles").cloned().unwrap_or(json!([])),
        "groups": identity.get("groups").cloned().unwrap_or(json!([])),
    });
    if let Some(record) = element_of(&payload["identity"]["record"]) {
        let found = data.records.get(record).and_then(|rows| {
            rows.rows.iter().find(|row| {
                matches!(row, Value::Row(fields) if matches!(fields.get("$key"), Some(Value::Text(key)) if key == subject))
            })
        });
        if let Some(Value::Row(fields)) = found {
            for name in ["name", "email"] {
                if let Some(value) = fields.get(name) {
                    user[name] = value.to_json();
                }
            }
            user["row"] = Value::Row(fields.clone()).to_json();
        }
    }
    let no_types = |_: &str| None;
    let mut roots: BTreeMap<String, Value> = BTreeMap::new();
    roots.insert(
        "user".into(),
        from_json(&user, &no_types)
            .map_err(|message| vec![Diag::new("EXPR_TYPE", "/identity", &message)])?,
    );
    roots.insert(
        "app".into(),
        from_json(
            &json!({"name": payload["name"], "version": payload["version"]}),
            &no_types,
        )
        .map_err(|message| vec![Diag::new("EXPR_TYPE", "/document", &message)])?,
    );

    Ok(roots)
}

pub(super) fn compute(
    doc: &Json,
    identity: &Json,
    rows: &BTreeMap<String, BTreeMap<String, Json>>,
    clock: Option<&crate::dates::Instant>,
) -> Result<Computed, Vec<Diag>> {
    let payload = &doc["extensions"]["umf.app"];
    let model = model(doc);
    let shapes = shapes(doc, &model);
    let planned = plan(payload, &model)?;
    let mut data = load_data(&data_json(doc, payload, &model, &shapes, &rows))?;

    let mut roots = roots(doc, identity, &data)?;

    let mut errors = Vec::new();
    for item in &planned {
        let count = data.records.get(&item.record).map_or(0, |r| r.rows.len());
        for position in 0..count {
            let row = data.records[&item.record].rows[position].clone();
            let key = match &row {
                Value::Row(fields) => fields.get("$key").map(Value::to_json),
                _ => None,
            };
            roots.insert("row".into(), row);
            let mut evaluator = Evaluator {
                data: Some(&data),
                clock: clock,
                applications: 0,
            };
            let value = match evaluator.run(&item.node, &roots) {
                Ok(value) => value,
                Err(diag) => {
                    errors.push(json!({
                        "record": item.record,
                        "key": key,
                        "derived": item.id,
                        "code": diag.code,
                        "path": diag.path,
                    }));
                    Value::Null
                }
            };
            if let Some(Value::Row(fields)) = data
                .records
                .get_mut(&item.record)
                .and_then(|r| r.rows.get_mut(position))
            {
                fields.insert(item.name.clone(), value);
            }
        }
    }

    Ok(Computed {
        data,
        errors,
        planned,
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
    if identity.get("key").and_then(Json::as_str).is_none() {
        return Err(invalid("/identity/key", "The identity has a text key"));
    }
    let clock = load_clock(request)?;
    let model = model(doc);
    let shapes = shapes(doc, &model);
    let nodes = load_nodes(
        request
            .get("nodes")
            .ok_or_else(|| invalid("/nodes", "The nodes that the response answers are required"))?,
        &shapes,
        "/nodes",
    )?;
    let mut response = request
        .get("response")
        .cloned()
        .ok_or_else(|| invalid("/response", "A response is required"))?;
    let mut rows: BTreeMap<String, BTreeMap<String, Json>> = BTreeMap::new();
    {
        let Some(level) = response.get_mut("data") else {
            return Err(invalid("/response/data", "A response has a data member"));
        };
        visit(
            level,
            &nodes,
            &shapes,
            "/response/data",
            &mut |record, row, at| {
                let key = &shapes[record].key;
                let Some(text) = key_text(row, key) else {
                    return Err(invalid(
                        &format!("{at}/{key}"),
                        "A row has a text or number key",
                    ));
                };
                let entry = rows
                    .entry(record.to_string())
                    .or_default()
                    .entry(text)
                    .or_insert_with(|| Json::Object(Map::new()));
                if let Some(known) = entry.as_object_mut() {
                    for (name, value) in row.iter() {
                        match known.get(name) {
                            Some(seen) if seen != value => {
                                return Err(vec![Diag::new(
                                    "APP_DERIVE_ROW_CONFLICT",
                                    &format!("{at}/{name}"),
                                    "Two nodes return this row with different values for this field",
                                )]);
                            }
                            Some(_) => {}
                            None => {
                                known.insert(name.clone(), value.clone());
                            }
                        }
                    }
                }
                Ok(())
            },
        )?;
    }
    let computed = compute(doc, identity, &rows, clock.as_ref())?;
    let Computed {
        data,
        errors,
        planned,
    } = computed;

    let mut derived: BTreeMap<(String, String), Map<String, Json>> = BTreeMap::new();
    for item in &planned {
        for row in data
            .records
            .get(&item.record)
            .map_or(&[][..], |r| &r.rows[..])
        {
            let Value::Row(fields) = row else { continue };
            let (Some(Value::Text(key)), Some(value)) =
                (fields.get("$key"), fields.get(&item.name))
            else {
                continue;
            };
            derived
                .entry((item.record.clone(), key.clone()))
                .or_default()
                .insert(item.name.clone(), value.to_json());
        }
    }
    if let Some(level) = response.get_mut("data") {
        visit(
            level,
            &nodes,
            &shapes,
            "/response/data",
            &mut |record, row, at| {
                let key = &shapes[record].key;
                let Some(text) = key_text(row, key) else {
                    return Err(invalid(
                        &format!("{at}/{key}"),
                        "A row has a text or number key",
                    ));
                };
                if let Some(values) = derived.get(&(record.to_string(), text)) {
                    row.extend(values.clone());
                }
                Ok(())
            },
        )?;
    }
    Ok(json!({"response": response, "errors": errors}))
}
