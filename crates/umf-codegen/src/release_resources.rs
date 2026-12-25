// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::resources::CodegenResources;
use sha2::{Digest, Sha256};
use umf_core::{serialization::Format, Context, EngineError, ResourceSet, Utf16, Value};

pub const RESOURCE_PROFILE: &str = "umf.codegen-resources/1";

#[derive(Clone, Copy, Debug)]
pub struct ReleaseResource {
    pub name: &'static str,
    pub source_path: &'static str,
    pub bytes: &'static [u8],
}

impl ReleaseResource {
    pub fn sha256(&self) -> String {
        sha256_hex(self.bytes)
    }
}

const fn resource(
    name: &'static str,
    source_path: &'static str,
    bytes: &'static [u8],
) -> ReleaseResource {
    ReleaseResource { name, source_path, bytes }
}

static RESOURCES: [ReleaseResource; 10] = [
    resource(
        "actions.package.json",
        "spec/extensions/actions/package.json",
        include_bytes!("../../../spec/extensions/actions/package.json"),
    ),
    resource(
        "binding.package.json",
        "spec/extensions/binding/package.json",
        include_bytes!("../../../spec/extensions/binding/package.json"),
    ),
    resource(
        "core.constraints.json",
        "spec/metamodel/generated/core-constraints.json",
        include_bytes!("../../../spec/metamodel/generated/core-constraints.json"),
    ),
    resource(
        "core.domain-policy.json",
        "spec/metamodel/generated/domain-policy.json",
        include_bytes!("../../../spec/metamodel/generated/domain-policy.json"),
    ),
    resource(
        "core.package-schema.json",
        "spec/core/extension-package.schema.json",
        include_bytes!("../../../spec/core/extension-package.schema.json"),
    ),
    resource(
        "core.reference-schema.json",
        "spec/core/semantic-type-reference.schema.json",
        include_bytes!("../../../spec/core/semantic-type-reference.schema.json"),
    ),
    resource(
        "core.schema.json",
        "spec/core/schema.json",
        include_bytes!("../../../spec/core/schema.json"),
    ),
    resource(
        "saga.package.json",
        "spec/extensions/saga/package.json",
        include_bytes!("../../../spec/extensions/saga/package.json"),
    ),
    resource(
        "stable-binding.package.json",
        "spec/extensions/binding-stable/package.json",
        include_bytes!("../../../spec/extensions/binding-stable/package.json"),
    ),
    resource(
        "tables.package.json",
        "spec/extensions/tables/package.json",
        include_bytes!("../../../spec/extensions/tables/package.json"),
    ),
];

pub fn release_resources() -> &'static [ReleaseResource] {
    &RESOURCES
}

pub fn release_resource(name: &str) -> Option<&'static ReleaseResource> {
    RESOURCES.iter().find(|resource| resource.name == name)
}

pub fn release_resource_digests() -> Vec<(&'static str, String)> {
    RESOURCES.iter().map(|r| (r.name, r.sha256())).collect()
}

pub fn release_manifest_json() -> String {
    let mut text = String::from("{\"files\":{");
    for (index, resource) in RESOURCES.iter().enumerate() {
        if index > 0 {
            text.push(',');
        }
        text.push('"');
        text.push_str(resource.name);
        text.push_str("\":\"");
        text.push_str(&resource.sha256());
        text.push('"');
    }
    text.push_str("},\"profile\":\"");
    text.push_str(RESOURCE_PROFILE);
    text.push_str("\"}\n");
    text
}

pub fn release_manifest_sha256() -> String {
    sha256_hex(release_manifest_json().as_bytes())
}

fn sha256_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 15) as usize] as char);
    }
    out
}

fn invalid_resource() -> EngineError {
    EngineError::new(
        "CODEGEN_RESOURCE_INVALID",
        Utf16::default(),
        "Embedded codegen resource is invalid",
    )
}

fn parse(name: &str, ctx: &mut Context<'_>) -> Result<Value, EngineError> {
    let resource = release_resource(name).ok_or_else(invalid_resource)?;
    let text = std::str::from_utf8(resource.bytes).map_err(|_| invalid_resource())?;
    umf_core::serialization::read_json_value(
        &text.encode_utf16().collect::<Vec<_>>(),
        Format::Json,
        ctx,
    )
}

fn schema_of(package: &Value) -> Result<Value, EngineError> {
    crate::value::member(package, "schema")
        .cloned()
        .ok_or_else(invalid_resource)
}

impl CodegenResources {
    pub fn release(ctx: &mut Context<'_>) -> Result<Self, EngineError> {
        let tables = parse("tables.package.json", ctx)?;
        let actions = parse("actions.package.json", ctx)?;
        let binding = parse("binding.package.json", ctx)?;
        let stable_binding = parse("stable-binding.package.json", ctx)?;
        let tables_schema = schema_of(&tables)?;
        let actions_schema = schema_of(&actions)?;
        let core = ResourceSet::new(
            parse("core.schema.json", ctx)?,
            parse("core.reference-schema.json", ctx)?,
            parse("core.package-schema.json", ctx)?,
            parse("core.constraints.json", ctx)?,
            parse("core.domain-policy.json", ctx)?,
        );
        Self::new(
            core,
            tables,
            tables_schema,
            actions,
            actions_schema,
            binding,
            stable_binding,
            ctx,
        )
    }

    pub fn release_with_sagas(ctx: &mut Context<'_>) -> Result<Self, EngineError> {
        let resources = Self::release(ctx)?;
        let saga = parse("saga.package.json", ctx)?;
        let saga_schema = schema_of(&saga)?;
        resources.with_sagas(saga, saga_schema, ctx)
    }
}
