// SPDX-License-Identifier: MIT OR Apache-2.0
//! The `umf.app` interpreter: pure functions over data (ADR-009, CONTRACT-091 and CONTRACT-092).
//! Nothing here reads a database, a clock or the host.
mod bind;
mod dates;
mod decimal;
mod document;
mod eval;
mod interpret;
mod tree;
mod value;
mod written;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value as Json};

use crate::dates::Instant;
use crate::eval::{Data, Evaluator, Record, Relationship};
use crate::tree::Parser;
use crate::value::{from_json, Value};

pub(crate) const MAX_LIST_ITEMS: usize = 100_000;
pub(crate) const MAX_TEXT_BYTES: usize = 1 << 20;
pub(crate) const MAX_OPERATIONS: usize = 1_000_000;

pub const OPERATIONS: &[&str] = &[
    "app/evaluate",
    "app/validate",
    "app/derive",
    "app/preview",
    "app/lower",
    "app/bind",
    "app/interpret",
    "app/samples",
    "app/checks",
];

pub use bind::bind;
pub use document::derive::derive;
pub use document::lower::lower;
pub use document::preview::preview;
pub use document::samples::{checks, samples};
pub use interpret::interpret;

pub fn validate(document: &Json) -> Json {
    let findings = document::validate(document);
    let mut map = Map::new();
    map.insert(
        "diagnostics".into(),
        Json::Array(findings.iter().map(document::Finding::to_json).collect()),
    );
    Json::Object(map)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    pub code: String,
    pub path: String,
    pub message: String,
}

impl Diag {
    pub fn new(code: &str, path: &str, message: &str) -> Self {
        Self {
            code: code.into(),
            path: path.into(),
            message: message.into(),
        }
    }

    pub fn to_json(&self) -> Json {
        let mut map = Map::new();
        map.insert("code".into(), self.code.clone().into());
        map.insert("path".into(), self.path.clone().into());
        map.insert("message".into(), self.message.clone().into());
        Json::Object(map)
    }
}

fn diagnostics(diags: &[Diag]) -> Json {
    let mut map = Map::new();
    map.insert(
        "diagnostics".into(),
        Json::Array(diags.iter().map(Diag::to_json).collect()),
    );
    Json::Object(map)
}

fn invalid(path: &str, message: &str) -> Vec<Diag> {
    vec![Diag::new("INVALID", path, message)]
}

fn string_member<'a>(object: &'a Json, name: &str) -> Option<&'a str> {
    object.get(name).and_then(Json::as_str)
}

fn load_data(data: &Json) -> Result<Data, Vec<Diag>> {
    let Some(object) = data.as_object() else {
        return Err(invalid("/data", "Data is an object"));
    };
    let mut keys: BTreeMap<String, String> = BTreeMap::new();
    let mut types: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let empty = Map::new();
    let described = object
        .get("records")
        .and_then(Json::as_object)
        .unwrap_or(&empty);
    for (record, description) in described {
        let path = format!("/data/records/{record}");
        let Some(key) = string_member(description, "key") else {
            return Err(invalid(
                &format!("{path}/key"),
                "A record names its key field",
            ));
        };
        keys.insert(record.clone(), key.to_string());
        let declared = description
            .get("types")
            .and_then(Json::as_object)
            .map(|declared| {
                declared
                    .iter()
                    .filter_map(|(field, name)| Some((field.clone(), name.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        types.insert(record.clone(), declared);
    }
    let lookup = |record: &str| types.get(record).cloned();
    let mut loaded = Data::default();
    for (record, description) in described {
        let path = format!("/data/records/{record}/rows");
        let key = &keys[record];
        let mut rows = Vec::new();
        for (index, row) in description
            .get("rows")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let at = format!("{path}/{index}");
            let Some(fields) = row.as_object() else {
                return Err(invalid(&at, "A row is an object"));
            };
            let mut tagged = fields.clone();
            tagged.insert("$record".into(), record.clone().into());
            let converted = from_json(&Json::Object(tagged), &lookup)
                .map_err(|message| vec![Diag::new("EXPR_TYPE", &at, &message)])?;
            let Value::Row(mut converted) = converted else {
                unreachable!()
            };
            let key_text = match converted.get(key) {
                Some(Value::Number(number)) => number.to_string(),
                Some(Value::Text(text)) => text.clone(),
                _ => {
                    return Err(invalid(
                        &format!("{at}/{key}"),
                        "A row has a text or number key",
                    ))
                }
            };
            converted.insert("$key".into(), Value::Text(key_text));
            rows.push(Value::Row(converted));
        }
        rows.sort_by(|a, b| key_order(a).cmp(&key_order(b)));
        loaded.records.insert(record.clone(), Record { rows });
    }
    for (index, relationship) in object
        .get("relationships")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let at = format!("/data/relationships/{index}");
        let get = |name: &str| string_member(relationship, name).map(str::to_string);
        let (Some(id), Some(source), Some(field), Some(target)) =
            (get("id"), get("source"), get("field"), get("target"))
        else {
            return Err(invalid(
                &at,
                "A relationship has id, source, field and target",
            ));
        };
        loaded.relationships.push(Relationship {
            id,
            name: get("name"),
            reverse_name: get("reverseName"),
            source,
            field,
            target,
        });
    }
    Ok(loaded)
}

fn key_order(row: &Value) -> (u8, Option<decimal::Decimal>, String) {
    let Value::Row(fields) = row else {
        return (2, None, String::new());
    };
    let key = match fields.get("$key") {
        Some(Value::Text(text)) => text.clone(),
        _ => String::new(),
    };
    match decimal::Decimal::parse(&key) {
        Some(number) => (0, Some(number), key),
        None => (1, None, key),
    }
}

fn load_scope(scope: &Json) -> Result<BTreeMap<String, Value>, Vec<Diag>> {
    let Some(object) = scope.as_object() else {
        return Err(invalid("/scope", "A scope is an object of roots"));
    };
    let no_types = |_: &str| None;
    object
        .iter()
        .map(|(root, member)| {
            from_json(member, &no_types)
                .map(|value| (root.clone(), value))
                .map_err(|message| {
                    vec![Diag::new("EXPR_TYPE", &format!("/scope/{root}"), &message)]
                })
        })
        .collect()
}

pub fn evaluate(request: &Json) -> Json {
    match run_evaluate(request) {
        Ok(value) => {
            let mut map = Map::new();
            map.insert("value".into(), value.to_json());
            Json::Object(map)
        }
        Err(diags) => diagnostics(&diags),
    }
}

pub(crate) fn rule_tree(rule: &Json, base: &str) -> Result<Json, Vec<Diag>> {
    if string_member(rule, "language") != Some("umf.app.expr") {
        return Err(vec![Diag::new(
            "EXPR_LANGUAGE",
            &format!("{base}/language"),
            "The language is umf.app.expr",
        )]);
    }
    if string_member(rule, "version") != Some("2") {
        return Err(vec![Diag::new(
            "EXPR_VERSION",
            &format!("{base}/version"),
            "The version is \"2\"",
        )]);
    }
    match string_member(rule, "expression").map(serde_json::from_str) {
        Some(Ok(json)) => Ok(json),
        _ => Err(vec![Diag::new(
            "EXPR_JSON",
            &format!("{base}/expression"),
            "The expression is one JSON text",
        )]),
    }
}

fn load_clock(request: &Json) -> Result<Option<Instant>, Vec<Diag>> {
    match request.get("clock") {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => Instant::parse(text)
            .map(Some)
            .ok_or_else(|| invalid("/clock", "The clock is an RFC 3339 instant")),
        Some(_) => Err(invalid("/clock", "The clock is an RFC 3339 instant")),
    }
}

fn run_evaluate(request: &Json) -> Result<Value, Vec<Diag>> {
    let Some(rule) = request.get("rule").filter(|rule| rule.is_object()) else {
        return Err(invalid(
            "/rule",
            "A rule is {language, version, expression}",
        ));
    };
    let tree_json = rule_tree(rule, "/rule")?;
    let data = request
        .get("data")
        .filter(|data| !data.is_null())
        .map(load_data)
        .transpose()?;
    let clock = load_clock(request)?;
    let scope = match request.get("scope") {
        None | Some(Json::Null) => BTreeMap::new(),
        Some(scope) => load_scope(scope)?,
    };
    let roots: BTreeSet<String> = scope.keys().cloned().collect();
    let node = Parser::parse(&tree_json, &roots)?;
    let mut evaluator = Evaluator {
        data: data.as_ref(),
        clock: clock.as_ref(),
        applications: 0,
    };
    evaluator.run(&node, &scope).map_err(|diag| vec![diag])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn eval(expression: Json) -> Json {
        evaluate(&json!({
            "rule": {"language": "umf.app.expr", "version": "2", "expression": expression.to_string()},
            "scope": {"user": {"key": "u1"}},
        }))
    }

    #[test]
    fn exact_decimals_and_null_logic() {
        assert_eq!(eval(json!({"+": [0.1, 0.2]})), json!({"value": 0.3}));
        assert_eq!(eval(json!({"and": [false, null]})), json!({"value": false}));
        assert_eq!(eval(json!({"and": [true, null]})), json!({"value": null}));
        assert_eq!(eval(json!({"round": -2.5})), json!({"value": -3}));
        let wide = "12345678901234567890123456789012345678";
        let result = evaluate(&json!({
            "rule": {"language": "umf.app.expr", "version": "2", "expression": wide},
        }));
        assert_eq!(result["value"].to_string(), wide);
        let sum = evaluate(&json!({
            "rule": {"language": "umf.app.expr", "version": "2", "expression": "{\"+\":[12345678901234567890,1]}"},
        }));
        assert_eq!(sum["value"].to_string(), "12345678901234567891");
        assert_eq!(
            eval(json!({"==": [1, "1"]}))["diagnostics"][0]["code"],
            "EXPR_TYPE"
        );
        assert_eq!(
            eval(json!({"var": "nobody.key"}))["diagnostics"][0]["code"],
            "EXPR_INVALID"
        );
    }

    fn owner_document() -> Json {
        let corpus: Json = serde_json::from_str(include_str!(
            "../../../fixtures/app/preview/reads.cases.json"
        ))
        .unwrap();
        let case = corpus["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["id"] == "owner-rule-admits-own-row")
            .unwrap();
        case["input"]["document"].clone()
    }

    #[test]
    fn a_preview_holds_at_most_10000_rows() {
        let rows: Vec<Json> = (0..10_001)
            .map(|i| json!({"id": format!("p{i}"), "name": "n", "team_id": "t"}))
            .collect();
        let document = owner_document();
        let result = preview(&json!({
            "lowered": lower(&json!({"document": document})),
            "document": document,
            "identity": {"key": "p1", "roles": ["member"]},
            "read": "person",
            "rows": {"records": {"person": {"rows": rows}}},
        }));
        assert_eq!(result["diagnostics"][0]["code"], "APP_PREVIEW_LIMIT");
    }

    #[test]
    fn a_preview_read_is_what_derive_takes() {
        let mut document = owner_document();
        document["extensions"]["umf.app"]["derived"] = json!([{
            "id": "shout", "record": {"module": "app", "element": "person"}, "name": "shout",
            "scalarType": "string",
            "expression": {"language": "umf.app.expr", "version": "2",
                "expression": "{\"cat\":[{\"var\":\"row.name\"},\"!\"]}", "references": []},
        }]);
        let read = preview(&json!({
            "lowered": lower(&json!({"document": document})),
            "document": document,
            "identity": {"key": "alex", "roles": ["member"]},
            "read": "person",
            "rows": {"records": {"person": {"rows": [{"id": "alex", "name": "Alex", "team_id": "t1"}]}}},
        }));
        let derived = derive(&json!({
            "document": document,
            "identity": {"key": "alex", "roles": ["member"]},
            "response": read["response"],
            "nodes": read["nodes"],
        }));
        assert_eq!(
            derived["response"]["data"]["person"]["items"][0]["shout"],
            "Alex!"
        );
    }
}
