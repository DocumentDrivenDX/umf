// SPDX-License-Identifier: MIT OR Apache-2.0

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
fn the_cached_engine_survives_a_panic_that_holds_it() {
    let first = call(Value::string_utf8("0.10.0"));
    assert_eq!(process_engine_cache::admitted(), 1);

    let raised = std::panic::catch_unwind(|| process_engine_cache::raise_test_panic());
    assert!(raised.is_err());

    assert_eq!(call(Value::string_utf8("0.10.0")), first);
    assert_eq!(process_engine_cache::admitted(), 1, "the cached engine is reused, not rebuilt");
}
