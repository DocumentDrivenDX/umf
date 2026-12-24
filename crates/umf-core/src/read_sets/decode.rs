// SPDX-License-Identifier: MIT OR Apache-2.0
//! CONTRACT-090 result decoding: one raw statement result in, one response out.
use serde_json::{Map, Value};

use super::admit::{Bind, FieldOut, Plan, ResultKind};
use super::cursor;
use super::{canonical, digest_of, is_hex, pointer, valid_text, Diag};

const FRAME_LIMIT: usize = 8_388_608;

pub struct Verified {
    pub node: usize,
    pub parent: Option<Map<String, Value>>,
    pub after: Map<String, Value>,
}

pub struct Call<'a> {
    pub plan: &'a Plan,
    pub inputs: &'a Value,
    pub raw: &'a Value,
    pub continuation: Option<&'a Verified>,
    pub binding: &'a Map<String, Value>,
    pub secret: &'a [u8],
}

struct State<'a> {
    call: &'a Call<'a>,
    input_digest: String,
    octets: u64,
}

fn result_error(path: &str, message: &str) -> Diag {
    Diag::new("READ_SET_RESULT", path, message.to_owned())
}

fn float_text(text: &str) -> Option<String> {
    if text.len() != 16 || !is_hex(text) || text.bytes().any(|byte| byte.is_ascii_uppercase()) {
        return None;
    }
    let value = f64::from_bits(u64::from_str_radix(text, 16).ok()?);
    value.is_finite().then(|| {
        if value == 0.0 && value.is_sign_negative() {
            "-0".to_owned()
        } else {
            crate::value::ecma_number_to_string(value)
        }
    })
}

fn carrier(field: &FieldOut, raw: &Value) -> Result<(Value, u64), &'static str> {
    if raw.is_null() {
        return if field.nullable {
            Ok((Value::Null, 0))
        } else {
            Err("A required Field is null")
        };
    }
    let mismatch = "The value does not match its Field's carrier";
    let tag = match field.scalar.as_str() {
        "boolean" => {
            let Value::Bool(flag) = raw else {
                return Err(mismatch);
            };
            let mut map = Map::new();
            map.insert("boolean".into(), Value::Bool(*flag));
            return Ok((Value::Object(map), if *flag { 4 } else { 5 }));
        }
        "string" => "string",
        "integer" => "integerToken",
        "decimal" => "decimalToken",
        "float" => "floatToken",
        "date" => "date",
        "timestamp" => "timestamp",
        "uuid" => "uuid",
        "bits128" => "bits128Hex",
        "binary" => "binaryHex",
        _ => return Err(mismatch),
    };
    let Value::String(text) = raw else {
        return Err(mismatch);
    };
    let text = if field.scalar == "float" {
        float_text(text).ok_or(mismatch)?
    } else if valid_text(&field.scalar, text) {
        text.clone()
    } else {
        return Err(mismatch);
    };
    let octets = text.len() as u64;
    let mut map = Map::new();
    map.insert(tag.into(), Value::String(text));
    Ok((Value::Object(map), octets))
}

fn rows_of<'a>(raw: &'a Value, path: &str) -> Result<&'a Vec<Value>, Diag> {
    raw.as_object()
        .filter(|map| map.len() == 1)
        .and_then(|map| map.get("rows"))
        .and_then(Value::as_array)
        .ok_or_else(|| result_error(path, "A node result is an object with only a rows array"))
}

impl State<'_> {
    fn node_value(
        &mut self,
        node_index: usize,
        raw: &Value,
        parent_row: Option<&Map<String, Value>>,
        raw_path: &str,
        out_path: &str,
    ) -> Result<Value, Diag> {
        let node = &self.call.plan.nodes[node_index];
        let rows = rows_of(raw, raw_path)?;
        let limit = if node.result.is_collection() {
            node.page as usize + 1
        } else {
            2
        };
        if rows.len() > limit {
            return Err(result_error(
                &pointer(raw_path, "rows"),
                "The statement returned more rows than its fetch limit",
            ));
        }
        if !node.result.is_collection() {
            let wrong = match node.result {
                ResultKind::One => rows.len() != 1,
                _ => rows.len() > 1,
            };
            if wrong {
                return Err(Diag::new(
                    "READ_SET_CARDINALITY",
                    out_path,
                    "A one or optional read returned the wrong number of rows",
                ));
            }
        }
        let more = node.result.is_collection() && rows.len() > node.page as usize;
        let kept = if more { node.page as usize } else { rows.len() };
        let mut items = Vec::with_capacity(kept);
        let mut last: Option<Map<String, Value>> = None;
        for (index, row) in rows.iter().take(kept).enumerate() {
            let row_raw_path = pointer(&pointer(raw_path, "rows"), &index.to_string());
            let row_out_path = if node.result.is_collection() {
                pointer(&pointer(out_path, "items"), &index.to_string())
            } else {
                out_path.to_owned()
            };
            let item = self.row(node_index, row, &row_raw_path, &row_out_path)?;
            if let Value::Object(map) = &item {
                last = Some(map.clone());
            }
            items.push(item);
        }
        if !node.result.is_collection() {
            return Ok(items.into_iter().next().unwrap_or(Value::Null));
        }
        let mut collection = Map::new();
        collection.insert("items".into(), Value::Array(items));
        if more {
            if node.cursor {
                let last = last.expect("a collection with more rows has a last row");
                let token = self.mint(node_index, parent_row, &last, out_path)?;
                collection.insert("next".into(), Value::String(token));
            } else {
                collection.insert("more".into(), Value::String("omitted".into()));
            }
        }
        Ok(Value::Object(collection))
    }

    fn row(
        &mut self,
        node_index: usize,
        raw: &Value,
        raw_path: &str,
        out_path: &str,
    ) -> Result<Value, Diag> {
        let plan = self.call.plan;
        let node = &plan.nodes[node_index];
        let Some(map) = raw.as_object() else {
            return Err(result_error(raw_path, "A row is an object"));
        };
        let expected = node.fields.len() + node.children.len();
        let known = |name: &str| {
            node.fields.iter().any(|field| field.name == name)
                || node
                    .children
                    .iter()
                    .any(|child| plan.nodes[*child].name == name)
        };
        if map.len() != expected || !map.keys().all(|name| known(name)) {
            return Err(result_error(
                raw_path,
                "A row has exactly its returned fields and child nodes",
            ));
        }
        let mut item = Map::new();
        for field in &node.fields {
            let value = &map[&field.name];
            let (decoded, octets) = carrier(field, value)
                .map_err(|message| result_error(&pointer(raw_path, &field.name), message))?;
            self.octets += octets;
            item.insert(field.name.clone(), decoded);
        }
        if self.octets > plan.max_bytes {
            return Err(Diag::new(
                "LIMIT_EXCEEDED",
                out_path,
                "The response crossed maxBytes",
            ));
        }
        for child in &node.children {
            let child_node = &plan.nodes[*child];
            let value = self.node_value(
                *child,
                &map[&child_node.name],
                Some(&item),
                &pointer(raw_path, &child_node.name),
                &pointer(out_path, &child_node.name),
            )?;
            item.insert(child_node.name.clone(), value);
        }
        Ok(Value::Object(item))
    }

    fn mint(
        &self,
        node_index: usize,
        parent_row: Option<&Map<String, Value>>,
        last: &Map<String, Value>,
        out_path: &str,
    ) -> Result<String, Diag> {
        let plan = self.call.plan;
        let node = &plan.nodes[node_index];
        let mut parent = Map::new();
        for bind in node.binds.values() {
            if let Bind::Parent(name) = bind {
                let source = parent_row.or(self
                    .call
                    .continuation
                    .filter(|verified| verified.node == node_index)
                    .and_then(|verified| verified.parent.as_ref()));
                let value = source.and_then(|row| row.get(name)).ok_or_else(|| {
                    Diag::new(
                        "INVALID",
                        "/cursor",
                        "The parent tuple does not match the binds",
                    )
                })?;
                parent.insert(name.clone(), value.clone());
            }
        }
        let mut after = Map::new();
        for name in &node.after {
            after.insert(name.clone(), last[name].clone());
        }
        let mut payload = Map::new();
        payload.insert("contract".into(), cursor::CONTRACT.into());
        payload.insert("module".into(), plan.module.clone().into());
        payload.insert("readSet".into(), plan.id.clone().into());
        payload.insert("path".into(), node.path.clone().into());
        payload.insert(
            "parent".into(),
            if parent.is_empty() {
                Value::Null
            } else {
                Value::Object(parent)
            },
        );
        payload.insert("inputs".into(), self.input_digest.clone().into());
        payload.insert("page".into(), node.page.into());
        for name in cursor::BINDING {
            payload.insert((*name).into(), self.call.binding[*name].clone());
        }
        payload.insert("after".into(), Value::Object(after));
        cursor::mint(self.call.secret, &Value::Object(payload)).map_err(|mut diag| {
            diag.path = out_path.to_owned();
            diag
        })
    }
}

pub fn check_binding(binding: &Value) -> Result<&Map<String, Value>, Vec<Diag>> {
    let Some(map) = binding.as_object() else {
        return Err(vec![Diag::new(
            "INVALID",
            "/binding",
            "binding is an object",
        )]);
    };
    let mut diags = Vec::new();
    for name in cursor::BINDING {
        if !map
            .get(*name)
            .and_then(Value::as_str)
            .is_some_and(|text| !text.is_empty())
        {
            diags.push(Diag::new(
                "INVALID",
                pointer("/binding", name),
                "A binding digest or identity is a nonempty string",
            ));
        }
    }
    if map.len() != cursor::BINDING.len() {
        diags.push(Diag::new(
            "INVALID",
            "/binding",
            "binding has exactly its seven members",
        ));
    }
    if diags.is_empty() {
        Ok(map)
    } else {
        Err(diags)
    }
}

fn carrier_object(value: &Value) -> bool {
    value.as_object().is_some_and(|map| map.len() == 1)
}

pub fn verify(
    plan: &Plan,
    inputs: &Value,
    binding: &Map<String, Value>,
    secret: &[u8],
    token: &str,
    path: Option<&str>,
) -> Result<Verified, Diag> {
    let invalid = || {
        Diag::new(
            "INVALID_CURSOR",
            "/cursor",
            "The cursor is not valid for this call",
        )
    };
    let payload = cursor::open(secret, token)?;
    let map = payload.as_object().ok_or_else(invalid)?;
    let same = |name: &str, want: &Value| map.get(name) == Some(want);
    let node = map
        .get("path")
        .and_then(Value::as_str)
        .and_then(|found| plan.node_at(found))
        .ok_or_else(invalid)?;
    let spec = &plan.nodes[node];
    let parent_names: std::collections::BTreeSet<&String> = spec
        .binds
        .values()
        .filter_map(|bind| match bind {
            Bind::Parent(name) => Some(name),
            _ => None,
        })
        .collect();
    let parent = match map.get("parent") {
        Some(Value::Object(found)) => Some(found.clone()),
        Some(Value::Null) => None,
        _ => return Err(invalid()),
    };
    let parent_ok = match &parent {
        None => parent_names.is_empty(),
        Some(found) => {
            found.len() == parent_names.len()
                && parent_names.iter().all(|name| found.contains_key(*name))
                && found.values().all(carrier_object)
        }
    };
    let after = map
        .get("after")
        .and_then(Value::as_object)
        .cloned()
        .ok_or_else(invalid)?;
    let after_ok = after.len() == spec.after.len()
        && spec.after.iter().all(|name| after.contains_key(name))
        && after.values().all(carrier_object);
    let bound = cursor::BINDING
        .iter()
        .all(|name| same(name, &binding[*name]));
    if !(spec.result.is_collection()
        && spec.cursor
        && same("module", &plan.module.clone().into())
        && same("readSet", &plan.id.clone().into())
        && same("inputs", &digest_of(inputs).into())
        && same("page", &spec.page.into())
        && path.is_none_or(|found| found == spec.path)
        && parent_ok
        && after_ok
        && bound)
    {
        return Err(invalid());
    }
    Ok(Verified {
        node,
        parent,
        after,
    })
}

pub fn decode(call: &Call<'_>) -> Result<Value, Diag> {
    let plan = call.plan;
    let mut state = State {
        call,
        input_digest: digest_of(call.inputs),
        octets: 0,
    };
    let mut response = Map::new();
    response.insert("schema".into(), call.binding["source"].clone());
    response.insert("readSet".into(), plan.id.clone().into());
    let mut data = Map::new();
    match call.continuation {
        None => {
            let roots = plan.roots();
            let Some(map) = call.raw.as_object() else {
                return Err(result_error("/raw", "A result is an object"));
            };
            if map.len() != roots.len()
                || !roots
                    .iter()
                    .all(|root| map.contains_key(&plan.nodes[*root].name))
            {
                return Err(result_error("/raw", "A result has exactly the root nodes"));
            }
            for root in roots {
                let name = plan.nodes[root].name.clone();
                let value = state.node_value(
                    root,
                    &map[&name],
                    None,
                    &pointer("/raw", &name),
                    &pointer("", &name),
                )?;
                data.insert(name, value);
            }
            response.insert("consistency".into(), "snapshot".into());
        }
        Some(verified) => {
            let node = &plan.nodes[verified.node];
            let value = state.node_value(
                verified.node,
                call.raw,
                None,
                "/raw",
                &pointer("", &node.name),
            )?;
            data.insert(node.name.clone(), value);
            response.insert("consistency".into(), "continuation".into());
            response.insert("path".into(), node.path.clone().into());
        }
    }
    let data = Value::Object(data);
    response.insert("etag".into(), digest_of(&data).into());
    response.insert("data".into(), data);
    let response = Value::Object(response);
    if canonical(&response).len() > FRAME_LIMIT {
        return Err(Diag::new(
            "LIMIT_EXCEEDED",
            "",
            "The serialized response exceeds 8388608 bytes",
        ));
    }
    Ok(response)
}
