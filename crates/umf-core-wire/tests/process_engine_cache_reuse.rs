// SPDX-License-Identifier: MIT OR Apache-2.0
//! Regression guard: identical trusted resources must be admitted once per
//! process instead of rebuilding the engine on every call. This test target
//! runs in its own process and thread, so the admission counter deltas below
//! are exact.

use umf_core::{Capabilities, Context, Diagnostic, ResourceProfile, SemanticContext, Utf16, Value};
use umf_core_wire::{decode, encode, execute_request, transport_context, process_engine_cache};

struct NoCapabilities;
impl Capabilities for NoCapabilities {
    fn validate_extension(
        &mut self,
        _: u64,
        _: &Value,
        _: &SemanticContext,
    ) -> Result<Vec<Diagnostic>, Utf16> {
        Ok(Vec::new())
    }
}

fn parse(source: &str) -> Value {
    umf_core::serialization::read_json_value(
        &source.encode_utf16().collect::<Vec<_>>(),
        umf_core::serialization::Format::Json,
        &mut Context::ordinary(),
    )
    .unwrap()
}

fn resources() -> Value {
    Value::Object(vec![
        (
            "coreSchema".into(),
            parse(include_str!("../../../spec/core/schema.json")),
        ),
        (
            "referenceSchema".into(),
            parse(include_str!(
                "../../../spec/core/semantic-type-reference.schema.json"
            )),
        ),
        (
            "packageSchema".into(),
            parse(include_str!("../../../spec/core/extension-package.schema.json")),
        ),
        (
            "constraints".into(),
            parse(include_str!(
                "../../../spec/metamodel/generated/core-constraints.json"
            )),
        ),
        (
            "domainPolicy".into(),
            parse(include_str!("../../../spec/metamodel/generated/domain-policy.json")),
        ),
    ])
}

fn call(version: Value) -> Value {
    // A fresh encoding each call: only structural equality may hit the cache.
    let request = Value::Object(vec![
        (
            "op".into(),
            Value::string_utf8("model/scalarTypesForVersion"),
        ),
        ("resources".into(), resources()),
        ("registry".into(), Value::Array(Vec::new())),
        ("version".into(), version),
    ]);
    let wire = encode(&request, &mut Context::ordinary()).unwrap();
    let envelope: serde_json::Value = serde_json::from_str(&execute_request(
        &wire,
        ResourceProfile::Cooperative,
        &mut NoCapabilities,
    ))
    .unwrap();
    assert_eq!(envelope["status"], "ok", "{envelope}");
    decode(envelope["wire"].as_str().unwrap(), &mut transport_context()).unwrap()
}

#[test]
fn identical_resources_build_the_process_engine_once() {
    let first = call(Value::string_utf8("0.10.0"));
    assert!(matches!(first, Value::Array(_)));
    assert_eq!(process_engine_cache::admitted(), 1, "first call admits the engine");

    let second = call(Value::string_utf8("0.10.0"));
    assert_eq!(second, first);
    // Fails if the engine is rebuilt per call: a rebuild admits another engine
    // instead of reusing the shared one.
    assert_eq!(process_engine_cache::admitted(), 1, "second call must not rebuild");
}