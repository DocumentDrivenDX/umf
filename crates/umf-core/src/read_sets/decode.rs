// SPDX-License-Identifier: MIT OR Apache-2.0
//! CONTRACT-090 result decoding: one raw statement result in, one response out.
use serde_json::{Map, Value};

use super::admit::{Bind, FieldOut, Plan, ResultKind};
use super::cursor;
use super::{canonical, digest_of, is_hex, pointer, Diag};

const FRAME_LIMIT: usize = 8_388_608;

pub struct Call<'a> {
    pub plan: &'a Plan,
    pub inputs: &'a Value,
    pub raw: &'a Value,
    pub path: Option<&'a str>,
    pub parent: Option<&'a Map<String, Value>>,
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

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn integer_token(text: &str) -> bool {
    let body = text.strip_prefix('-').unwrap_or(text);
    digits(body) && (body == "0" || !body.starts_with('0'))
}

fn decimal_token(text: &str) -> bool {
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(index) => (&text[..index], Some(&text[index + 1..])),
        None => (text, None),
    };
    let body = mantissa.strip_prefix('-').unwrap_or(mantissa);
    let (whole, fraction) = match body.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (body, None),
    };
    integer_token(whole)
        && fraction.is_none_or(digits)
        && exponent
            .is_none_or(|exponent| digits(exponent.strip_prefix(['+', '-']).unwrap_or(exponent)))
}

fn float_token(text: &str) -> bool {
    let body = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (mantissa, exponent) = match body.find(['e', 'E']) {
        Some(index) => (&body[..index], Some(&body[index + 1..])),
        None => (body, None),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (mantissa, None),
    };
    let mantissa_ok = match (whole.is_empty(), fraction) {
        (true, Some(fraction)) => digits(fraction),
        (false, Some(fraction)) => digits(whole) && (fraction.is_empty() || digits(fraction)),
        (false, None) => digits(whole),
        (true, None) => false,
    };
    mantissa_ok
        && exponent
            .is_none_or(|exponent| digits(exponent.strip_prefix(['+', '-']).unwrap_or(exponent)))
}

fn uuid_text(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&parts)
            .all(|(length, part)| part.len() == *length && is_hex(part))
}

fn date_text(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

fn carrier(field: &FieldOut, raw: &Value) -> Result<(Value, u64), &'static str> {
    if raw.is_null() {
        return if field.nullable {
            Ok((Value::Null, 0))
        } else {
            Err("A required Field is null")
        };
    }
    let (tag, text) = match (field.scalar.as_str(), raw) {
        ("boolean", Value::Bool(flag)) => {
            let mut map = Map::new();
            map.insert("boolean".into(), Value::Bool(*flag));
            return Ok((Value::Object(map), if *flag { 4 } else { 5 }));
        }
        ("string", Value::String(text)) => ("string", text),
        ("integer", Value::String(text)) if integer_token(text) => ("integerToken", text),
        ("decimal", Value::String(text)) if decimal_token(text) => ("decimalToken", text),
        ("float", Value::String(text)) if float_token(text) => ("floatToken", text),
        ("date", Value::String(text)) if date_text(text) => ("date", text),
        ("timestamp", Value::String(text)) if !text.is_empty() => ("timestamp", text),
        ("uuid", Value::String(text)) if uuid_text(text) => ("uuid", text),
        ("bits128", Value::String(text)) if text.len() == 32 && is_hex(text) => {
            ("bits128Hex", text)
        }
        ("binary", Value::String(text)) if text.len() % 2 == 0 && is_hex(text) => {
            ("binaryHex", text)
        }
        _ => return Err("The value does not match its Field's carrier"),
    };
    let mut map = Map::new();
    map.insert(tag.into(), Value::String(text.clone()));
    Ok((Value::Object(map), text.len() as u64))
}

fn rows_of<'a>(raw: &'a Value, path: &str) -> Result<&'a Vec<Value>, Diag> {
    raw.as_object()
        .and_then(|map| map.get("rows"))
        .and_then(Value::as_array)
        .ok_or_else(|| result_error(path, "A node result is an object with a rows array"))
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
            1
        };
        if rows.len() > limit {
            return Err(result_error(
                &pointer(raw_path, "rows"),
                "The statement returned more rows than page + 1",
            ));
        }
        match node.result {
            ResultKind::One if rows.len() != 1 => {
                return Err(result_error(
                    &pointer(raw_path, "rows"),
                    "A one read returned no row",
                ))
            }
            _ => {}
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
        if self.octets > plan.bytes {
            return Err(Diag::new(
                "LIMIT_EXCEEDED",
                out_path,
                "The response crossed limits.bytes",
            ));
        }
        for child in &node.children {
            let child_node = &plan.nodes[*child];
            let child_raw = &map[&child_node.name];
            let value = self.node_value(
                *child,
                child_raw,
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
            if let (Bind::Parent(name), Some(row)) = (bind, parent_row) {
                let value = row.get(name).ok_or_else(|| {
                    Diag::new(
                        "INVALID",
                        "/parent",
                        "The parent tuple does not match the node's binds",
                    )
                })?;
                parent.insert(name.clone(), value.clone());
            }
        }
        let mut after = Map::new();
        for name in &node.key {
            after.insert(name.clone(), last[name].clone());
        }
        let mut payload = Map::new();
        payload.insert("contract".into(), cursor::CONTRACT.into());
        payload.insert("module".into(), plan.module.clone().into());
        payload.insert("readSet".into(), plan.id.clone().into());
        payload.insert("version".into(), plan.version.into());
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
    response.insert("version".into(), plan.version.into());
    let mut data = Map::new();
    match call.path {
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
        Some(path) => {
            let Some(index) = plan.node_at(path) else {
                return Err(Diag::new("INVALID", "/path", "The path names no node"));
            };
            let node = &plan.nodes[index];
            if !node.result.is_collection() {
                return Err(Diag::new("INVALID", "/path", "Only a collection continues"));
            }
            let visible = call
                .raw
                .get("parentVisible")
                .and_then(Value::as_bool)
                .unwrap_or(node.parent.is_none());
            if !visible {
                return Err(Diag::new(
                    "INVALID_CURSOR",
                    "/path",
                    "The parent row is no longer visible",
                ));
            }
            let value = state.node_value(
                index,
                call.raw,
                call.parent,
                "/raw",
                &pointer("", &node.name),
            )?;
            data.insert(node.name.clone(), value);
            response.insert("consistency".into(), "continuation".into());
            response.insert("path".into(), path.into());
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
