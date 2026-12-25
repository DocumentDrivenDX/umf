// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure functions of CONTRACT-090: admission, result decoding and cursors.
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

pub mod admit;
pub mod cursor;
pub mod decode;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    pub code: &'static str,
    pub path: String,
    pub message: String,
}

impl Diag {
    pub fn new(code: &'static str, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code,
            path: path.into(),
            message: message.into(),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("code".into(), self.code.into());
        map.insert("path".into(), self.path.clone().into());
        Value::Object(map)
    }
}

pub fn pointer(base: &str, segment: &str) -> String {
    format!("{base}/{}", segment.replace('~', "~0").replace('/', "~1"))
}

pub fn canonical(value: &Value) -> String {
    let mut out = String::new();
    write_canonical(value, &mut out);
    out
}

fn write_canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(key.clone()).to_string());
                out.push(':');
                write_canonical(&map[key], out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn digest_of(value: &Value) -> String {
    sha256_hex(canonical(value).as_bytes())
}

pub(crate) fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

pub(crate) fn reference(value: &Value) -> Option<(String, String)> {
    let map = value.as_object()?;
    if map.len() != 2 {
        return None;
    }
    Some((
        map.get("module")?.as_str()?.to_owned(),
        map.get("element")?.as_str()?.to_owned(),
    ))
}

pub(crate) fn is_hex(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn integer_text(text: &str) -> bool {
    let body = text.strip_prefix('-').unwrap_or(text);
    digits(body) && (body == "0" || !body.starts_with('0'))
}

fn decimal_text(text: &str) -> bool {
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(index) => (&text[..index], Some(&text[index + 1..])),
        None => (text, None),
    };
    let body = mantissa.strip_prefix('-').unwrap_or(mantissa);
    let (whole, fraction) = match body.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (body, None),
    };
    integer_text(whole)
        && fraction.is_none_or(digits)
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

pub(crate) fn valid_text(scalar: &str, text: &str) -> bool {
    match scalar {
        "string" => true,
        "integer" => integer_text(text),
        "decimal" | "float" => decimal_text(text),
        "date" => date_text(text),
        "timestamp" => !text.is_empty(),
        "uuid" => uuid_text(text),
        "bits128" => text.len() == 32 && is_hex(text),
        "binary" => text.len() % 2 == 0 && is_hex(text),
        _ => false,
    }
}
