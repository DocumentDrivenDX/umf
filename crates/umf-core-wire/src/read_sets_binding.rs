// SPDX-License-Identifier: MIT OR Apache-2.0
//! Thin wire form of CONTRACT-090's pure functions and ADR-010's classifier.
//! Each operation takes one JSON request and returns one JSON result; refusals
//! are `diagnostics` entries with a code and a path, not transport errors.
use serde_json::{Map, Value as Json};
use umf_core::{
    read_sets::{
        admit::{self, Installed},
        cursor, decode, Diag,
    },
    serialization::{read_json_value, stringify_compact, Format},
    Context, EngineError, Value,
};

use crate::{encode, fail};

pub const OPERATIONS: &[&str] = &[
    "readSets/admit",
    "readSets/decode",
    "readSets/encodeCursor",
    "readSets/decodeCursor",
    "failures/classify",
];

fn to_json(value: &Value) -> Result<Json, EngineError> {
    let text = stringify_compact(value)?
        .to_utf8()
        .map_err(|_| fail("REQUEST", "Request text is not valid Unicode"))?;
    serde_json::from_str(&text).map_err(|_| fail("REQUEST", "Request is not JSON"))
}

fn from_json(value: &Json, ctx: &mut Context<'_>) -> Result<Value, EngineError> {
    let text = value.to_string();
    read_json_value(&text.encode_utf16().collect::<Vec<_>>(), Format::Json, ctx)
}

fn diagnostics(diags: &[Diag]) -> Json {
    let mut map = Map::new();
    map.insert(
        "diagnostics".into(),
        Json::Array(diags.iter().map(Diag::to_json).collect()),
    );
    Json::Object(map)
}

fn result(name: &str, value: Json) -> Json {
    let mut map = Map::new();
    map.insert(name.into(), value);
    Json::Object(map)
}

fn installed(request: &Json) -> Result<Vec<Installed>, EngineError> {
    let Some(items) = request.get("installed") else {
        return Ok(Vec::new());
    };
    let bad = || {
        fail(
            "REQUEST",
            "installed is a list of module, id, version and digest",
        )
    };
    items
        .as_array()
        .ok_or_else(bad)?
        .iter()
        .map(|item| {
            Ok(Installed {
                module: item
                    .get("module")
                    .and_then(Json::as_str)
                    .ok_or_else(bad)?
                    .into(),
                id: item
                    .get("id")
                    .and_then(Json::as_str)
                    .ok_or_else(bad)?
                    .into(),
                version: item.get("version").and_then(Json::as_u64).ok_or_else(bad)?,
                digest: item
                    .get("digest")
                    .and_then(Json::as_str)
                    .ok_or_else(bad)?
                    .into(),
            })
        })
        .collect()
}

fn named<'a>(plans: &'a [admit::Plan], request: &Json) -> Result<&'a admit::Plan, Vec<Diag>> {
    let module = request.get("module").and_then(Json::as_str);
    let id = request.get("readSet").and_then(Json::as_str);
    let version = request.get("version").and_then(Json::as_u64);
    plans
        .iter()
        .find(|plan| {
            Some(plan.module.as_str()) == module
                && Some(plan.id.as_str()) == id
                && Some(plan.version) == version
        })
        .ok_or_else(|| {
            vec![Diag::new(
                "SCHEMA_MISMATCH",
                "/version",
                "The installation has no such admitted read set and version",
            )]
        })
}

fn run(operation: &str, request: &Json) -> Result<Json, EngineError> {
    let source = || {
        request
            .get("source")
            .filter(|source| source.is_object())
            .ok_or_else(|| fail("REQUEST", "source is required"))
    };
    match operation {
        "readSets/admit" => {
            let (mut diags, plans) = admit::admit(source()?, &installed(request)?);
            if let Some(call) = request.get("call") {
                match named(&plans, call) {
                    Err(found) => diags.extend(found),
                    Ok(plan) => diags.extend(admit::validate_inputs(
                        plan,
                        call.get("inputs").unwrap_or(&Json::Null),
                    )),
                }
            }
            let mut map = Map::new();
            map.insert(
                "diagnostics".into(),
                diagnostics(&diags)["diagnostics"].clone(),
            );
            map.insert(
                "readSets".into(),
                Json::Array(plans.iter().map(admit::Plan::summary).collect()),
            );
            Ok(Json::Object(map))
        }
        "readSets/decode" => {
            let (diags, plans) = admit::admit(source()?, &[]);
            let plan = match named(&plans, request) {
                Ok(plan) => plan,
                Err(found) => return Ok(diagnostics(&[diags, found].concat())),
            };
            let inputs = request.get("inputs").unwrap_or(&Json::Null);
            let invalid = admit::validate_inputs(plan, inputs);
            if !invalid.is_empty() {
                return Ok(diagnostics(&invalid));
            }
            let binding = match decode::check_binding(request.get("binding").unwrap_or(&Json::Null))
            {
                Ok(binding) => binding,
                Err(found) => return Ok(diagnostics(&found)),
            };
            let secret = match cursor::parse_secret(request.get("secret")) {
                Ok(secret) => secret,
                Err(found) => return Ok(diagnostics(&[found])),
            };
            let path = request.get("path").and_then(Json::as_str);
            let parent = request.get("parent").and_then(Json::as_object);
            let call = decode::Call {
                plan,
                inputs,
                raw: request.get("raw").unwrap_or(&Json::Null),
                path,
                parent,
                binding,
                secret: &secret,
            };
            Ok(match decode::decode(&call) {
                Ok(response) => result("response", response),
                Err(found) => diagnostics(&[found]),
            })
        }
        "readSets/encodeCursor" => {
            let secret = match cursor::parse_secret(request.get("secret")) {
                Ok(secret) => secret,
                Err(found) => return Ok(diagnostics(&[found])),
            };
            let payload = request.get("payload").unwrap_or(&Json::Null);
            Ok(match cursor::mint(&secret, payload) {
                Ok(token) => result("cursor", Json::String(token)),
                Err(found) => diagnostics(&[found]),
            })
        }
        "readSets/decodeCursor" => {
            let secret = match cursor::parse_secret(request.get("secret")) {
                Ok(secret) => secret,
                Err(found) => return Ok(diagnostics(&[found])),
            };
            let token = request
                .get("cursor")
                .and_then(Json::as_str)
                .unwrap_or_default();
            let expect = request.get("expect").and_then(Json::as_object);
            let outcome = cursor::open(&secret, token).and_then(|payload| match expect {
                Some(expect) if cursor::matches(&payload, expect) => Ok(payload),
                _ => Err(Diag::new(
                    "INVALID_CURSOR",
                    "/cursor",
                    "The cursor is not valid for this call",
                )),
            });
            Ok(match outcome {
                Ok(payload) => result("payload", payload),
                Err(found) => diagnostics(&[found]),
            })
        }
        "failures/classify" => {
            let sqlstate = request
                .get("sqlstate")
                .and_then(Json::as_str)
                .unwrap_or_default();
            if !umf_core::native_failure::valid_sqlstate(sqlstate) {
                return Ok(diagnostics(&[Diag::new(
                    "INVALID",
                    "/sqlstate",
                    "A SQLSTATE is five digits or uppercase letters",
                )]));
            }
            let node = request.get("node").and_then(Json::as_str);
            Ok(result(
                "failure",
                umf_core::native_failure::to_json(sqlstate, node),
            ))
        }
        _ => Err(fail("REQUEST", "Unknown read-set operation")),
    }
}

pub(crate) fn execute(
    operation: &str,
    request: &Value,
    ctx: &mut Context<'_>,
) -> Result<String, EngineError> {
    let request = to_json(request)?;
    let output = run(operation, &request)?;
    let value = from_json(&output, ctx)?;
    encode(&value, ctx)
}
