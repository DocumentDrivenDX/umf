// SPDX-License-Identifier: MIT OR Apache-2.0
//! Thin wire form of the `umf-app` functions: one JSON request in, one JSON result out.
use umf_core::{Context, EngineError, Value};

use crate::fail;
use crate::read_sets_binding::{from_json, to_json};

pub(crate) fn execute(
    operation: &str,
    request: &Value,
    ctx: &mut Context<'_>,
) -> Result<Value, EngineError> {
    match operation {
        "evaluate" => {
            let mut json = to_json(request)?;
            let members = json
                .as_object_mut()
                .ok_or_else(|| fail("REQUEST", "Request is not an object"))?;
            members.remove("op");
            if let Some(unknown) = members
                .keys()
                .find(|name| !["rule", "scope", "data", "clock"].contains(&name.as_str()))
            {
                return Err(fail(
                    "REQUEST",
                    format!("app/evaluate does not take {unknown}"),
                ));
            }
            from_json(&umf_app::evaluate(&json), ctx)
        }
        "validate" => {
            let mut json = to_json(request)?;
            let members = json
                .as_object_mut()
                .ok_or_else(|| fail("REQUEST", "Request is not an object"))?;
            members.remove("op");
            if members.len() != 1 || !members.contains_key("document") {
                return Err(fail("REQUEST", "app/validate takes document"));
            }
            from_json(&umf_app::validate(&members["document"]), ctx)
        }
        "derive" => {
            let mut json = to_json(request)?;
            let members = json
                .as_object_mut()
                .ok_or_else(|| fail("REQUEST", "Request is not an object"))?;
            members.remove("op");
            if let Some(unknown) = members.keys().find(|name| {
                !["document", "identity", "response", "nodes", "clock"].contains(&name.as_str())
            }) {
                return Err(fail(
                    "REQUEST",
                    format!("app/derive does not take {unknown}"),
                ));
            }
            from_json(&umf_app::derive(&json), ctx)
        }
        "lower" => {
            let mut json = to_json(request)?;
            let members = json
                .as_object_mut()
                .ok_or_else(|| fail("REQUEST", "Request is not an object"))?;
            members.remove("op");
            if members.len() != 1 || !members.contains_key("document") {
                return Err(fail("REQUEST", "app/lower takes document"));
            }
            from_json(&umf_app::lower(&json), ctx)
        }
        "bind" => {
            let mut json = to_json(request)?;
            let members = json
                .as_object_mut()
                .ok_or_else(|| fail("REQUEST", "Request is not an object"))?;
            members.remove("op");
            if let Some(unknown) = members.keys().find(|name| {
                ![
                    "document",
                    "action",
                    "identity",
                    "params",
                    "keys",
                    "issued_at",
                    "store_now",
                ]
                .contains(&name.as_str())
            }) {
                return Err(fail("REQUEST", format!("app/bind does not take {unknown}")));
            }
            from_json(&umf_app::bind(&json), ctx)
        }
        "samples" | "checks" => {
            let mut json = to_json(request)?;
            let members = json
                .as_object_mut()
                .ok_or_else(|| fail("REQUEST", "Request is not an object"))?;
            members.remove("op");
            if members.len() != 1 || !members.contains_key("document") {
                return Err(fail("REQUEST", format!("app/{operation} takes document")));
            }
            from_json(
                &if operation == "samples" {
                    umf_app::samples(&json)
                } else {
                    umf_app::checks(&json)
                },
                ctx,
            )
        }
        "interpret" => {
            let mut json = to_json(request)?;
            let members = json
                .as_object_mut()
                .ok_or_else(|| fail("REQUEST", "Request is not an object"))?;
            members.remove("op");
            if let Some(unknown) = members.keys().find(|name| {
                !["document", "action", "inputs", "omitted", "outcome"].contains(&name.as_str())
            }) {
                return Err(fail(
                    "REQUEST",
                    format!("app/interpret does not take {unknown}"),
                ));
            }
            from_json(&umf_app::interpret(&json), ctx)
        }
        "preview" => {
            let mut json = to_json(request)?;
            let members = json
                .as_object_mut()
                .ok_or_else(|| fail("REQUEST", "Request is not an object"))?;
            members.remove("op");
            if let Some(unknown) = members.keys().find(|name| {
                !["document", "lowered", "identity", "read", "invoke", "rows", "clock"]
                    .contains(&name.as_str())
            }) {
                return Err(fail(
                    "REQUEST",
                    format!("app/preview does not take {unknown}"),
                ));
            }
            from_json(&umf_app::preview(&json), ctx)
        }
        _ => Err(fail(
            "REQUEST",
            format!("Unknown app operation {operation}"),
        )),
    }
}
