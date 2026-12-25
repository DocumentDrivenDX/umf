// SPDX-License-Identifier: MIT OR Apache-2.0
//! The JSON face of the dispatch: plain JSON in, a `umf.core-json/1` envelope out.
//! It serves the C ABI. ADR-010 decision 3; SD-039 section 3.2.
use umf_core::{Capabilities, Context, Diagnostic, EngineError, SemanticContext, Utf16, Value};
use umf_tagged_wire::{decode_json, encode_json, transport_context};

use crate::dispatch;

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

/// serde_json hands a number to a visitor as a one-member map under this key when the
/// workspace enables `arbitrary_precision`, which another dependency does.
const NUMBER_TOKEN: &str = "$serde_json::private::Number";

/// What the JSON face offers an operation that needs a host callback: nothing.
struct NoCapabilities;

impl Capabilities for NoCapabilities {
    fn validate_extension(
        &mut self,
        _: u64,
        _: &Value,
        _: &SemanticContext,
    ) -> Result<Vec<Diagnostic>, Utf16> {
        Err("No compiler extension callback is registered".into())
    }
}

/// Reads one request: refuses lone surrogates, rejects duplicate keys, and admits the
/// tree under the tagged transport limit.
pub fn read_value(source: &str) -> Result<Value, EngineError> {
    admit(source, &mut Context::ordinary_construction())
}

fn admit(source: &str, context: &mut Context<'_>) -> Result<Value, EngineError> {
    context.with_tagged_transport_limit(|ctx| decode_json(source, ctx))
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
    let refused = |error: EngineError| {
        let message = error.message.to_utf8().unwrap_or_default();
        (Status::Refused, error_envelope(&error.code, &error.path, &message))
    };
    let mut admission = Context::ordinary_construction();
    let request = match admit(request, &mut admission) {
        Ok(value) => value,
        Err(error) if error.code == "WIRE_FORMAT" => {
            return bad_call(&format!("Request is not admissible JSON: {}", error.message.to_utf8().unwrap_or_default()));
        }
        Err(error) => return refused(error),
    };
    let carried = (admission.charged_work(), admission.constraint_steps());
    let mut no_control = |_amount: usize| Ok(());
    let result = match dispatch(request, None, carried, &mut NoCapabilities, &mut no_control, None, None, false) {
        Ok(value) => value,
        Err(error) => return refused(error),
    };
    match encode_json(&result, &mut transport_context()) {
        Ok(text) => (Status::Ok, format!("{{\"profile\":\"{JSON_PROFILE}\",\"status\":\"ok\",\"result\":{text}}}")),
        Err(error) => refused(error),
    }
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
        let (status, text) = execute_json(r#"{"op":"nope","resources":{}}"#);
        assert_eq!(status, Status::Refused);
        assert!(text.contains("\"status\":\"error\""));
    }

    #[test]
    fn lone_surrogates_are_refused_with_their_path() {
        let (status, text) = execute_json(r#"{"op":"core/hello","a":["x",{"k":"\ud800"}]}"#);
        assert_eq!(status, Status::Refused);
        assert!(text.contains("JSON_LONE_SURROGATE") && text.contains("/a/1/k"), "{text}");
        let (status, text) = execute_json(r#"{"op":"core/hello","a":"\\ud800 \ud83d\ude00"}"#);
        assert_eq!((status, text.contains("ok")), (Status::Ok, true), "{text}");
        assert_eq!(execute_json(r#"{"op":"core/hello","a":"\udc00"}"#).0, Status::Refused);
    }

    #[test]
    fn a_lone_surrogate_in_a_result_is_refused_with_its_path() {
        let lone = Value::String(Utf16::new(vec![0xD800]));
        let value = Value::Object(vec![(Utf16::from("a"), Value::Array(vec![lone]))]);
        let error = encode_json(&value, &mut transport_context()).unwrap_err();
        assert_eq!(error.code, "JSON_LONE_SURROGATE");
        assert_eq!(error.path.to_utf8().unwrap(), "/a/0");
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
