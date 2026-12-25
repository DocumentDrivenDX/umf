// SPDX-License-Identifier: MIT OR Apache-2.0
//! The JSON face of the dispatch: plain JSON in, a `umf.core-json/1` envelope out.
//! It serves the C ABI. ADR-010 decision 3; SD-039 section 3.2.
use std::{collections::HashSet, fmt};

use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use umf_core::{EngineError, Utf16, Value};

use crate::{field, fail, as_utf16};

pub const JSON_PROFILE: &str = "umf.core-json/1";
pub const HELLO_OPERATION: &str = "core/hello";

/// The largest request the JSON face reads.
pub const MAX_REQUEST_BYTES: usize = 64 * 1024 * 1024;

/// The status the C ABI returns; it always agrees with the envelope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Status {
    Ok = 0,
    Refused = 1,
    BadCall = 2,
    Internal = 3,
}

/// The result of `core/hello`: the release version and the profiles served.
pub fn hello_value() -> Value {
    let text = Value::string_utf8;
    Value::Object(vec![
        (Utf16::from("version"), text(env!("CARGO_PKG_VERSION"))),
        (
            Utf16::from("profiles"),
            Value::Array(vec![text("umf.core-wire/1"), text(JSON_PROFILE)]),
        ),
    ])
}

struct Strict;

impl<'de> DeserializeSeed<'de> for Strict {
    type Value = Value;
    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Strict {
    type Value = Value;
    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }
    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Number(value as f64))
    }
    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::Number(value as f64))
    }
    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(Value::Number(value))
    }
    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(Value::string_utf8(value))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(Strict)? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut members: Vec<(Utf16, Value)> = Vec::new();
        let mut seen: HashSet<Vec<u16>> = HashSet::new();
        while let Some(key) = map.next_key::<String>()? {
            let key = Utf16::from_utf8(&key);
            if !seen.insert(key.units().to_vec()) {
                return Err(de::Error::custom("duplicate object key"));
            }
            members.push((key, map.next_value_seed(Strict)?));
        }
        Ok(Value::Object(members))
    }
}

fn read(request: &str) -> Result<Value, serde_json::Error> {
    let mut deserializer = serde_json::Deserializer::from_str(request);
    let value = Strict.deserialize(&mut deserializer)?;
    deserializer.end()?;
    Ok(value)
}

fn write(value: &Value, out: &mut String, path: &mut Vec<String>) -> Result<(), EngineError> {
    let lone = |path: &[String]| {
        EngineError::new(
            "JSON_LONE_SURROGATE",
            Utf16::from_utf8(&path.iter().map(|s| format!("/{s}")).collect::<String>()),
            "A string holds a lone surrogate, which JSON cannot carry",
        )
    };
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => out.push_str(
            &serde_json::Number::from_f64(*number)
                .ok_or_else(|| fail("JSON_NUMBER", "A non-finite number cannot be written"))?
                .to_string(),
        ),
        Value::String(text) => {
            let text = text.to_utf8().map_err(|_| lone(path))?;
            out.push_str(&serde_json::to_string(&text).expect("string serialization is infallible"));
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                path.push(index.to_string());
                write(item, out, path)?;
                path.pop();
            }
            out.push(']');
        }
        Value::Object(members) => {
            out.push('{');
            for (index, (key, item)) in members.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                let name = key.to_utf8().map_err(|_| lone(path))?;
                out.push_str(&serde_json::to_string(&name).expect("string serialization is infallible"));
                out.push(':');
                path.push(name.replace('~', "~0").replace('/', "~1"));
                write(item, out, path)?;
                path.pop();
            }
            out.push('}');
        }
    }
    Ok(())
}

/// Placeholder: serves `core/hello` only and refuses every other operation. The split
/// into one dispatch shared with the tagged face is slice 3's first item (SD-039 3.2).
fn dispatch(request: &Value) -> Result<Value, EngineError> {
    let op = field(request, "op")
        .and_then(as_utf16)
        .and_then(|name| name.to_utf8().ok())
        .ok_or_else(|| fail("REQUEST", "Request op is required"))?;
    match op.as_str() {
        HELLO_OPERATION => Ok(hello_value()),
        _ => Err(EngineError::new(
            "OPERATION_NOT_ON_JSON_FACE",
            Utf16::from("/op"),
            format!("Operation {op} is not served on the JSON face yet"),
        )),
    }
}

fn error_envelope(code: &str, path: &Utf16, message: &str) -> String {
    serde_json::json!({
        "profile": JSON_PROFILE,
        "status": "error",
        "code": code,
        "path": path.to_utf8().unwrap_or_default(),
        "message": message,
    })
    .to_string()
}

fn bad_call(message: &str) -> (Status, String) {
    (Status::BadCall, error_envelope("ABI_REQUEST", &Utf16::default(), message))
}

/// Runs one request given as UTF-8 JSON and returns the status and the envelope.
pub fn execute_json(request: &str) -> (Status, String) {
    if request.len() > MAX_REQUEST_BYTES {
        return bad_call("Request is over the transport limit");
    }
    let request = match read(request) {
        Ok(value) => value,
        Err(error) => return bad_call(&format!("Request is not admissible JSON: {error}")),
    };
    let refused = |error: EngineError| {
        let message = error.message.to_utf8().unwrap_or_default();
        (Status::Refused, error_envelope(&error.code, &error.path, &message))
    };
    let result = match dispatch(&request) {
        Ok(value) => value,
        Err(error) => return refused(error),
    };
    let mut text = format!("{{\"profile\":\"{JSON_PROFILE}\",\"status\":\"ok\",\"result\":");
    if let Err(error) = write(&result, &mut text, &mut Vec::new()) {
        return refused(error);
    }
    text.push('}');
    (Status::Ok, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hello_is_served() {
        let (status, text) = execute_json(r#"{"op":"core/hello"}"#);
        assert_eq!(status, Status::Ok);
        let envelope: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(envelope["profile"], JSON_PROFILE);
        assert_eq!(envelope["result"]["version"], env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn unknown_operation_is_refused() {
        let (status, text) = execute_json(r#"{"op":"nope"}"#);
        assert_eq!(status, Status::Refused);
        assert!(text.contains("\"status\":\"error\""));
    }

    #[test]
    fn missing_op_is_a_request_error() {
        let (status, text) = execute_json("{}");
        assert_eq!(status, Status::Refused);
        assert!(text.contains("\"REQUEST\""));
    }

    #[test]
    fn duplicate_keys_and_non_json_are_bad_calls() {
        assert_eq!(execute_json(r#"{"op":"core/hello","op":"x"}"#).0, Status::BadCall);
        assert_eq!(execute_json("not json").0, Status::BadCall);
        assert_eq!(execute_json(r#"{"op":"core/hello"} x"#).0, Status::BadCall);
    }
}
