// SPDX-License-Identifier: MIT OR Apache-2.0
//! Thin wire form of CONTRACT-090's pure functions and ADR-010's classifier.
//! Each operation takes one JSON request and returns one JSON result; refusals
//! are `diagnostics` entries with a code and a path, not transport errors.
use serde_json::{Map, Value as Json};
use umf_core::{
    read_sets::{admit, cursor, decode, Diag},
    serialization::{read_json_value, stringify_compact, Format},
    Context, EngineError, Value,
};

use crate::{encode, fail};

pub const OPERATIONS: &[&str] = &[
    "readSets/admit",
    "readSets/decode",
    "readSets/decodeCursor",
    "readSets/encodeCursor",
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

#[cfg(feature = "codegen")]
fn table_errors(source: &Value, ctx: &mut Context<'_>) -> Result<Vec<String>, EngineError> {
    let handle = crate::CodegenResourcesHandle::from_installed_with_context(ctx)?;
    let inspection =
        umf_codegen::CodegenEngine::new(handle.resources()).inspect_table_lifecycle(source, ctx)?;
    let mut paths = Vec::new();
    if let Some(Value::Array(items)) = crate::field(&inspection, "diagnostics") {
        for item in items {
            let error = matches!(
                crate::field(item, "severity"),
                Some(Value::String(severity)) if severity == &umf_core::Utf16::from("error")
            );
            if let (true, Some(Value::String(path))) = (error, crate::field(item, "path")) {
                paths.push(path.to_utf8().unwrap_or_default());
            }
        }
    }
    Ok(paths)
}

#[cfg(not(feature = "codegen"))]
fn table_errors(_: &Value, _: &mut Context<'_>) -> Result<Vec<String>, EngineError> {
    Err(fail(
        "REQUEST",
        "readSets/admit requires the codegen feature",
    ))
}

fn named<'a>(plans: &'a [admit::Plan], request: &Json) -> Result<&'a admit::Plan, Vec<Diag>> {
    let module = request.get("module").and_then(Json::as_str);
    let id = request.get("readSet").and_then(Json::as_str);
    plans
        .iter()
        .find(|plan| Some(plan.module.as_str()) == module && Some(plan.id.as_str()) == id)
        .ok_or_else(|| {
            vec![Diag::new(
                "SCHEMA_MISMATCH",
                "/readSet",
                "The installation has no such admitted read set",
            )]
        })
}

struct Call<'a> {
    plan: &'a admit::Plan,
    inputs: &'a Json,
    binding: &'a Map<String, Json>,
    secret: Vec<u8>,
}

fn call<'a>(plans: &'a [admit::Plan], request: &'a Json) -> Result<Call<'a>, Vec<Diag>> {
    let plan = named(plans, request)?;
    let inputs = request.get("inputs").unwrap_or(&Json::Null);
    let invalid = admit::validate_inputs(plan, inputs);
    if !invalid.is_empty() {
        return Err(invalid);
    }
    let binding = decode::check_binding(request.get("binding").unwrap_or(&Json::Null))?;
    let secret = cursor::parse_secret(request.get("secret")).map_err(|found| vec![found])?;
    Ok(Call {
        plan,
        inputs,
        binding,
        secret,
    })
}

fn run(
    operation: &str,
    source: &Value,
    request: &Json,
    ctx: &mut Context<'_>,
) -> Result<Json, EngineError> {
    let document = || {
        request
            .get("source")
            .filter(|document| document.is_object())
            .ok_or_else(|| fail("REQUEST", "source is required"))
    };
    match operation {
        "readSets/admit" => {
            let errors = table_errors(source_value(source)?, ctx)?;
            let (mut diags, plans) = admit::admit(document()?, &errors);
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
        "readSets/decode" | "readSets/decodeCursor" => {
            let errors = table_errors(source_value(source)?, ctx)?;
            let (_, plans) = admit::admit(document()?, &errors);
            let call = match call(&plans, request) {
                Ok(call) => call,
                Err(found) => return Ok(diagnostics(&found)),
            };
            let token = request.get("cursor").and_then(Json::as_str);
            let verified = match token {
                None => None,
                Some(token) => match decode::verify(
                    call.plan,
                    call.inputs,
                    call.binding,
                    &call.secret,
                    token,
                    request.get("path").and_then(Json::as_str),
                ) {
                    Ok(verified) => Some(verified),
                    Err(found) => return Ok(diagnostics(&[found])),
                },
            };
            if operation == "readSets/decodeCursor" {
                return Ok(match (token, verified) {
                    (Some(token), Some(_)) => {
                        let payload =
                            cursor::open(&call.secret, token).expect("a verified token opens");
                        result("payload", payload)
                    }
                    _ => diagnostics(&[Diag::new(
                        "INVALID_CURSOR",
                        "/cursor",
                        "A cursor is required",
                    )]),
                });
            }
            let decoded = decode::decode(&decode::Call {
                plan: call.plan,
                inputs: call.inputs,
                raw: request.get("raw").unwrap_or(&Json::Null),
                continuation: verified.as_ref(),
                binding: call.binding,
                secret: &call.secret,
            });
            Ok(match decoded {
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
            let path = request
                .get("table")
                .and_then(Json::as_str)
                .and_then(|table| request.get("tableMap")?.get(table)?.as_str());
            let refusals = match request.get("refusals") {
                None | Some(Json::Null) => Vec::new(),
                Some(table) => match umf_core::native_failure::parse_refusals(table) {
                    Some(parsed) => parsed,
                    None => {
                        return Ok(diagnostics(&[Diag::new(
                            "INVALID",
                            "/refusals",
                            "Each refusal is a constraint name with a code and a message",
                        )]))
                    }
                },
            };
            let constraint = request.get("constraint").and_then(Json::as_str);
            let refusal = constraint.and_then(|name| {
                refusals
                    .iter()
                    .find(|(declared, _)| *declared == name)
                    .map(|(_, found)| found)
            });
            Ok(result(
                "failure",
                umf_core::native_failure::to_json(sqlstate, path, refusal),
            ))
        }
        _ => Err(fail("REQUEST", "Unknown read-set operation")),
    }
}

fn source_value(source: &Value) -> Result<&Value, EngineError> {
    crate::field(source, "source").ok_or_else(|| fail("REQUEST", "source is required"))
}

pub(crate) fn execute(
    operation: &str,
    request: &Value,
    ctx: &mut Context<'_>,
) -> Result<String, EngineError> {
    let json = to_json(request)?;
    let output = run(operation, request, &json, ctx)?;
    let value = from_json(&output, ctx)?;
    encode(&value, ctx)
}
