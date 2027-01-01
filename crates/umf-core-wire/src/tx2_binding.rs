// SPDX-License-Identifier: MIT OR Apache-2.0
//! Thin wire form of SD-911's `tx/2` decision functions: one JSON request in, one JSON result
//! out. Refusals are `diagnostics` entries with a code and a path, not transport errors.
use umf_core::{tx2, Context, EngineError, Value};

use crate::fail;
use crate::read_sets_binding::{from_json, to_json};

pub const OPERATIONS: &[&str] = &[
    "actions/tx2/admit",
    "actions/tx2/bind",
    "actions/tx2/checkHorizon",
    "actions/tx2/decideReceipt",
    "actions/tx2/interpret",
];

pub(crate) fn execute(
    operation: &str,
    request: &Value,
    ctx: &mut Context<'_>,
) -> Result<Value, EngineError> {
    let mut json = to_json(request)?;
    if let Some(members) = json.as_object_mut() {
        members.remove("op");
    }
    let output = match operation {
        "actions/tx2/admit" => tx2::admit::admit(&json),
        "actions/tx2/bind" => tx2::bind::bind(&json),
        "actions/tx2/checkHorizon" => tx2::time::check_horizon_request(&json),
        "actions/tx2/decideReceipt" => tx2::receipt::decide(&json),
        "actions/tx2/interpret" => tx2::interpret::interpret(&json),
        _ => return Err(fail("REQUEST", "Unknown tx2 operation")),
    };
    from_json(&output, ctx)
}
