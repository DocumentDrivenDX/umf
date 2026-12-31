// SPDX-License-Identifier: MIT OR Apache-2.0
//! The values of CONTRACT-091 "Values and types", and their JSON forms.
use std::collections::BTreeMap;

use serde_json::Value as Json;

use crate::dates::{Date, Instant};
use crate::decimal::Decimal;

#[derive(Clone, Debug)]
pub enum Value {
    Null,
    Bool(bool),
    Number(Decimal),
    Text(String),
    Date(Date),
    Instant(Instant),
    List(Vec<Value>),
    Row(BTreeMap<String, Value>),
}

impl Value {
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    pub fn to_json(&self) -> Json {
        match self {
            Value::Null => Json::Null,
            Value::Bool(flag) => Json::Bool(*flag),
            Value::Number(number) => {
                serde_json::from_str(&number.to_string()).unwrap_or(Json::Null)
            }
            Value::Text(text) => Json::String(text.clone()),
            Value::Date(date) => Json::String(date.to_string()),
            Value::Instant(instant) => Json::String(instant.text.clone()),
            Value::List(items) => Json::Array(items.iter().map(Value::to_json).collect()),
            Value::Row(fields) => Json::Object(
                fields
                    .iter()
                    .map(|(name, value)| (name.clone(), value.to_json()))
                    .collect(),
            ),
        }
    }

    pub fn canonical(&self) -> String {
        match self {
            Value::Null => "null".to_string(),
            Value::Bool(flag) => flag.to_string(),
            Value::Number(number) => format!("n:{number}"),
            Value::Text(text) => format!("t:{}", Json::String(text.clone())),
            Value::Date(date) => format!("d:{date}"),
            Value::Instant(instant) => format!("i:{}.{}", instant.seconds, instant.fraction),
            Value::List(items) => {
                format!(
                    "[{}]",
                    items
                        .iter()
                        .map(Value::canonical)
                        .collect::<Vec<_>>()
                        .join(",")
                )
            }
            Value::Row(fields) => format!(
                "{{{}}}",
                fields
                    .iter()
                    .map(|(name, value)| format!(
                        "{}:{}",
                        Json::String(name.clone()),
                        value.canonical()
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        }
    }
}

pub fn from_json(
    json: &Json,
    types: &dyn Fn(&str) -> Option<BTreeMap<String, String>>,
) -> Result<Value, String> {
    Ok(match json {
        Json::Null => Value::Null,
        Json::Bool(flag) => Value::Bool(*flag),
        Json::Number(number) => Value::Number(
            Decimal::parse(&number.to_string())
                .filter(Decimal::within_limit)
                .ok_or("A number has at most 38 significant digits")?,
        ),
        Json::String(text) => Value::Text(text.clone()),
        Json::Array(items) => Value::List(
            items
                .iter()
                .map(|item| from_json(item, types))
                .collect::<Result<_, _>>()?,
        ),
        Json::Object(members) => {
            let declared = members
                .get("$record")
                .and_then(Json::as_str)
                .and_then(types);
            let mut fields = BTreeMap::new();
            for (name, member) in members {
                let value = from_json(member, types)?;
                let value = match declared.as_ref().and_then(|declared| declared.get(name)) {
                    Some(declared_type) => typed(value, declared_type, name)?,
                    None => value,
                };
                fields.insert(name.clone(), value);
            }
            Value::Row(fields)
        }
    })
}

fn typed(value: Value, declared: &str, field: &str) -> Result<Value, String> {
    match (declared, value) {
        (_, Value::Null) => Ok(Value::Null),
        ("float", _) => Err(format!(
            "Field {field} is a float, which this version refuses"
        )),
        ("date", Value::Text(text)) => Date::parse(&text)
            .map(Value::Date)
            .ok_or_else(|| format!("Field {field} is not a date")),
        ("timestamp", Value::Text(text)) => Instant::parse(&text)
            .map(Value::Instant)
            .ok_or_else(|| format!("Field {field} is not an RFC 3339 instant")),
        (_, value) => Ok(value),
    }
}
