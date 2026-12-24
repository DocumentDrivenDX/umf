// SPDX-License-Identifier: MIT OR Apache-2.0
//! `umf.read-set-cursor/0.1`: a closed payload under HMAC-SHA256.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use super::{canonical, is_hex, Diag};

pub const CONTRACT: &str = "umf.read-set-cursor/0.1";
pub const MAX_TOKEN: usize = 16_384;

const MEMBERS: &[&str] = &[
    "contract",
    "module",
    "readSet",
    "version",
    "path",
    "parent",
    "inputs",
    "page",
    "source",
    "configuration",
    "bundle",
    "head",
    "reference",
    "principal",
    "policyScope",
    "after",
];

pub const BINDING: &[&str] = &[
    "source",
    "configuration",
    "bundle",
    "head",
    "reference",
    "principal",
    "policyScope",
];

pub fn parse_secret(value: Option<&Value>) -> Result<Vec<u8>, Diag> {
    let invalid = || {
        Diag::new(
            "INVALID",
            "/secret",
            "secret is at least 32 bytes as lowercase hex",
        )
    };
    let text = value.and_then(Value::as_str).ok_or_else(invalid)?;
    if text.len() < 64 || text.len() % 2 != 0 || !is_hex(text) {
        return Err(invalid());
    }
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).map_err(|_| invalid()))
        .collect()
}

fn hmac(secret: &[u8], message: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 64];
    if secret.len() > 64 {
        key[..32].copy_from_slice(&Sha256::digest(secret));
    } else {
        key[..secret.len()].copy_from_slice(secret);
    }
    let inner_pad: Vec<u8> = key.iter().map(|byte| byte ^ 0x36).collect();
    let outer_pad: Vec<u8> = key.iter().map(|byte| byte ^ 0x5c).collect();
    let inner = Sha256::new()
        .chain_update(&inner_pad)
        .chain_update(message)
        .finalize();
    Sha256::new()
        .chain_update(&outer_pad)
        .chain_update(inner)
        .finalize()
        .into()
}

fn closed_payload(payload: &Value) -> Result<&Map<String, Value>, Diag> {
    let invalid = |message: &str| Diag::new("INVALID", "/payload", message.to_owned());
    let map = payload
        .as_object()
        .ok_or_else(|| invalid("The payload is an object"))?;
    if map.len() != MEMBERS.len() || !MEMBERS.iter().all(|name| map.contains_key(*name)) {
        return Err(invalid("The payload has exactly the closed member set"));
    }
    let text_ok = |name: &str| map[name].as_str().is_some_and(|text| !text.is_empty());
    let object_ok = |name: &str| map[name].as_object().is_some_and(|inner| !inner.is_empty());
    let ok = map["contract"] == CONTRACT
        && ["module", "readSet", "path", "inputs"]
            .iter()
            .chain(BINDING.iter())
            .all(|name| text_ok(name))
        && map["version"].as_u64().is_some_and(|version| version > 0)
        && map["page"].as_u64().is_some_and(|page| page > 0)
        && (map["parent"].is_null() || object_ok("parent"))
        && object_ok("after");
    if ok {
        Ok(map)
    } else {
        Err(invalid("A payload member has the wrong type"))
    }
}

pub fn mint(secret: &[u8], payload: &Value) -> Result<String, Diag> {
    closed_payload(payload)?;
    let body = canonical(payload);
    let token = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(body.as_bytes()),
        URL_SAFE_NO_PAD.encode(hmac(secret, body.as_bytes()))
    );
    if token.len() > MAX_TOKEN {
        return Err(Diag::new(
            "LIMIT_EXCEEDED",
            "/payload",
            "A cursor token is at most 16384 characters",
        ));
    }
    Ok(token)
}

pub fn open(secret: &[u8], token: &str) -> Result<Value, Diag> {
    let invalid = || {
        Diag::new(
            "INVALID_CURSOR",
            "/cursor",
            "The cursor is not valid for this call",
        )
    };
    if token.len() > MAX_TOKEN {
        return Err(invalid());
    }
    let (body, mac) = token.split_once('.').ok_or_else(invalid)?;
    let body = URL_SAFE_NO_PAD.decode(body).map_err(|_| invalid())?;
    let mac = URL_SAFE_NO_PAD.decode(mac).map_err(|_| invalid())?;
    if !bool::from(hmac(secret, &body).as_slice().ct_eq(mac.as_slice())) {
        return Err(invalid());
    }
    let payload: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
    if closed_payload(&payload).is_err() || canonical(&payload).as_bytes() != body.as_slice() {
        return Err(invalid());
    }
    Ok(payload)
}

pub fn matches(payload: &Value, expect: &Map<String, Value>) -> bool {
    let Some(map) = payload.as_object() else {
        return false;
    };
    expect.len() == MEMBERS.len() - 1
        && MEMBERS
            .iter()
            .filter(|name| **name != "after")
            .all(|name| expect.get(*name) == map.get(*name))
}
