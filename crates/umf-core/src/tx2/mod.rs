// SPDX-License-Identifier: MIT OR Apache-2.0
//! `umf.actions.tx/2` decisions as pure functions (SD-911, ADR-010): data in, data out.
//! No clock, connection or state between calls; the host owns the transaction,
//! the statement order and the receipt store.
use serde_json::{Map, Value};

use crate::read_sets::Diag;

pub mod admit;
pub mod bind;
pub mod interpret;
pub mod receipt;
pub mod time;

pub const RECEIPT_PROFILE: &str = "umf.actions.tx2-receipt/1";

pub(crate) fn diagnostics(diags: &[Diag]) -> Value {
    let mut map = Map::new();
    map.insert(
        "diagnostics".into(),
        Value::Array(diags.iter().map(Diag::to_json).collect()),
    );
    Value::Object(map)
}

pub(crate) fn invalid(path: &str, message: &str) -> Value {
    diagnostics(&[Diag::new("INVALID", path, message)])
}

pub(crate) fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}
