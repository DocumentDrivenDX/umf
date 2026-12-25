// SPDX-License-Identifier: MIT OR Apache-2.0
//! The `truss/` operations of the shared request dispatch, backed by `umf-truss-storage`.
use umf_core::{Context, EngineError, Utf16, Value};

use crate::{encode, fail, has_exact_members};

const CONTRACT_VERSIONS: &str = "contractVersions";

pub(crate) fn execute(operation: &str, request: &Value, ctx: &mut Context<'_>) -> Result<String, EngineError> {
    match operation {
        CONTRACT_VERSIONS => {
            if !has_exact_members(request, &["op"]) {
                return Err(fail("REQUEST", "truss/contractVersions takes no members besides op"));
            }
            let members = umf_truss_storage::CONTRACT_VERSIONS
                .iter()
                .map(|(name, version)| (Utf16::from(*name), Value::string_utf8(version)))
                .collect();
            encode(&Value::Object(members), ctx)
        }
        _ => Err(fail("REQUEST", format!("Unknown truss operation {operation}"))),
    }
}
