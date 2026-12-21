// SPDX-License-Identifier: MIT OR Apache-2.0
//! Regression guard: identical trusted resources must be admitted once per
//! process instead of rebuilding the engine on every call. This test target
//! runs in its own process, so the cache counter deltas below are exact.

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
    let (hits0, misses0, published0, _) = process_engine_cache::counts();
    let first = call(Value::string_utf8("0.10.0"));
    let (hits1, misses1, published1, _) = process_engine_cache::counts();
    assert!(matches!(first, Value::Array(_)));
    assert_eq!(misses1 - misses0, 1, "first call admits the resources");
    assert_eq!(published1 - published0, 1, "first call publishes one engine");
    assert_eq!(hits1 - hits0, 0);

    let second = call(Value::string_utf8("0.10.0"));
    let (hits2, misses2, published2, _) = process_engine_cache::counts();
    assert_eq!(second, first);
    // Fails if the engine is rebuilt per call: a rebuild records another miss
    // and publication instead of exactly one warm hit.
    assert_eq!(hits2 - hits1, 1, "second call reuses the cached engine");
    assert_eq!(misses2 - misses1, 0, "second call must not rebuild");
    assert_eq!(published2 - published1, 0, "second call must not republish");
}