// SPDX-License-Identifier: MIT OR Apache-2.0
//! Private `umf.core-wire/1` transport shared by native language bindings.
use std::{collections::{BTreeSet, HashMap}, sync::{Arc, Mutex}};
mod fixed_resources;
#[doc(hidden)]
pub mod process_engine_cache;
pub mod access_rrf_binding;
pub mod access_temporal_binding;
#[cfg(feature = "embedded-adapters")]
pub mod action_plan_binding;
pub mod bulk_actions_binding;
#[cfg(feature = "embedded-adapters")]
pub mod arrow_flatbuffer_model_binding;
#[cfg(feature = "embedded-adapters")]
pub mod arrow_spark_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod avro_binding;
#[cfg(feature = "embedded-adapters")]
pub mod avro_classification_binding;
#[cfg(feature = "embedded-adapters")]
pub mod avro_json_schema_projection_binding;
pub mod avro_relationship_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod avro_tablespec_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod binding_delta_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod binding_iceberg_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod binding_indexes_binding;
#[cfg(feature = "embedded-adapters")]
pub mod binding_parquet_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod binding_public_binding;
#[cfg(feature = "embedded-adapters")]
pub mod binding_sqlserver_physical_binding;
#[cfg(feature = "embedded-adapters")]
pub mod binding_sqlserver_planned_indexes_binding;
#[cfg(feature = "embedded-adapters")]
pub mod binding_sqlserver_tables_binding;
#[cfg(feature = "embedded-adapters")]
pub mod dashboard_binding;
#[cfg(feature = "embedded-adapters")]
pub mod dbt_binding;
#[cfg(feature = "embedded-adapters")]
pub mod ddd_json_schema_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod facets_avro_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod facets_sqlserver_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod graphql_binding;
#[cfg(feature = "embedded-adapters")]
pub mod iceberg_table_binding;
#[cfg(feature = "embedded-adapters")]
pub mod json_schema_protobuf_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod jsonld_binding;
#[cfg(feature = "embedded-adapters")]
pub mod key_avro_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod key_sqlserver_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod medical_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod native_contract_binding;
#[cfg(feature = "embedded-adapters")]
pub mod native_family_binding;
pub mod registry_policy_binding;
#[cfg(feature = "embedded-adapters")]
pub mod lakeview_legacy_projection_binding;
#[cfg(feature = "codegen")]
pub mod pack_tools_binding;
#[cfg(feature = "embedded-adapters")]
pub mod nullability_avro_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod nullability_sqlserver_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod openapi_binding;
#[cfg(feature = "embedded-adapters")]
pub mod openapi_json_schema_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod parquet_avro_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod parquet_field_record_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod postgresql_avro_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod postgresql_catalog_binding;
#[cfg(feature = "embedded-adapters")]
pub mod postgresql_json_schema_projection_binding;
#[cfg(feature = "native-postgresql")]
pub mod postgresql_native_binding;
#[cfg(feature = "embedded-adapters")]
pub mod postgresql_parser_binding;
#[cfg(feature = "embedded-adapters")]
pub mod postgresql_sql_binding;
#[cfg(feature = "embedded-adapters")]
pub mod rdf_binding;
#[cfg(feature = "embedded-adapters")]
pub mod relationship_extra_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod relationship_parquet_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod relationship_postgresql_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod relationship_sqlserver_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod relationship_tablespec_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod shacl_owl_binding;
#[cfg(feature = "embedded-adapters")]
pub mod smithy_binding;
#[cfg(feature = "embedded-adapters")]
pub mod spark_binding;
#[cfg(feature = "embedded-adapters")]
pub mod sqlserver_avro_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod sqlserver_binding;
#[cfg(feature = "embedded-adapters")]
pub mod sqlserver_ddl_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod tablespec_binding;
#[cfg(feature = "embedded-adapters")]
pub mod tablespec_via_avro_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod typespec_binding;
#[cfg(feature = "embedded-adapters")]
pub mod typespec_smithy_jsonschema_projection_binding;
pub mod arrow_ipc_capture_binding {
    //! Explicit tagged-wire owner for exact IPC byte capture operations.
    use umf_core::{
        arrow_ipc_capture::{
            capture_arrow_ipc, export_arrow_ipc_capture, inspect_arrow_ipc_capture,
            ArrowIpcResources,
        },
        Context, EngineError, Utf16, Value,
    };

    use crate::{decode, encode, field, result_envelope, text_field};

    fn err(message: &'static str) -> EngineError {
        EngineError::new("REQUEST", Utf16::default(), message)
    }

    fn unhex(source: &str) -> Result<Vec<u8>, EngineError> {
        if source.len() > 2_000_000 {
            return Err(EngineError::new(
                "ARROW_IPC_LIMIT",
                Utf16::default(),
                "Expected at most 1000000 source bytes",
            ));
        }
        if source.len() % 2 != 0
            || !source
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(err("bytes must be bounded lowercase hexadecimal"));
        }
        source
            .as_bytes()
            .chunks_exact(2)
            .map(|pair| {
                let nibble = |b: u8| {
                    if b <= b'9' {
                        b - b'0'
                    } else {
                        b - b'a' + 10
                    }
                };
                Ok((nibble(pair[0]) << 4) | nibble(pair[1]))
            })
            .collect()
    }

    fn hex(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        bytes
            .iter()
            .flat_map(|byte| {
                [
                    HEX[(byte >> 4) as usize] as char,
                    HEX[(byte & 15) as usize] as char,
                ]
            })
            .collect()
    }

    pub fn execute_wire(wire: &str) -> String {
        execute_wire_context(wire, &mut Context::ordinary_construction())
    }

    pub fn execute_wire_with_control(
        wire: &str,
        control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
    ) -> String {
        execute_wire_context(wire, &mut Context::ordinary().with_host_control(control))
    }
    fn execute_wire_context(wire: &str, ctx: &mut Context<'_>) -> String {
        let result = (|| {
            let request = ctx.with_tagged_transport_limit(|ctx| decode(wire, ctx))?;
            let operation = text_field(&request, "op").ok_or_else(|| err("op is required"))?;
            let resources = ArrowIpcResources::prepared(ctx)?;
            let result = match operation.as_str() {
                "arrow.ipc.capture" => {
                    let bytes = unhex(
                        &text_field(&request, "bytes").ok_or_else(|| err("bytes is required"))?,
                    )?;
                    let id = match field(&request, "id") {
                        Some(Value::String(value)) => value.clone(),
                        _ => return Err(err("id is required")),
                    };
                    capture_arrow_ipc(&bytes, &id, &resources, ctx)?
                }
                "arrow.ipc.export" => {
                    let document =
                        field(&request, "document").ok_or_else(|| err("document is required"))?;
                    Value::string_utf8(hex(&export_arrow_ipc_capture(
                        document, &resources, ctx,
                    )?))
                }
                "arrow.ipc.inspect" => {
                    let document =
                        field(&request, "document").ok_or_else(|| err("document is required"))?;
                    inspect_arrow_ipc_capture(document, &resources, ctx)?
                }
                "arrow.ipc.prepareObserve" => {
                    let document =
                        field(&request, "document").ok_or_else(|| err("document is required"))?;
                    umf_core::arrow_ipc_capture::prepare_arrow_ipc_observation(
                        document, &resources, ctx,
                    )?
                }
                "arrow.ipc.completeObserve" => {
                    let prepared =
                        field(&request, "prepared").ok_or_else(|| err("prepared is required"))?;
                    let outcome =
                        field(&request, "outcome").ok_or_else(|| err("outcome is required"))?;
                    umf_core::arrow_ipc_capture::complete_arrow_ipc_observation(
                        prepared, outcome, &resources, ctx,
                    )?
                }
                #[cfg(feature = "embedded-adapters")]
                "arrow.ipc.layout" => {
                    let document =
                        field(&request, "document").ok_or_else(|| err("document is required"))?;
                    umf_core::arrow_ipc_inspection::inspect_arrow_ipc_layout(
                        document, &resources, ctx,
                    )?
                }
                #[cfg(feature = "embedded-adapters")]
                "arrow.ipc.consistency" => {
                    let document =
                        field(&request, "document").ok_or_else(|| err("document is required"))?;
                    umf_core::arrow_ipc_inspection::inspect_arrow_ipc_consistency(
                        document, &resources, ctx,
                    )?
                }
                #[cfg(feature = "embedded-adapters")]
                "arrow.ipc.prepareSchemaExport" => {
                    let document =
                        field(&request, "document").ok_or_else(|| err("document is required"))?;
                    umf_core::arrow_ipc_inspection::prepare_arrow_schema_ipc(document, ctx)?
                }
                #[cfg(feature = "embedded-adapters")]
                "arrow.ipc.completeSchemaExport" => {
                    let document =
                        field(&request, "document").ok_or_else(|| err("document is required"))?;
                    let before = match field(&request, "beforeJson") {
                        Some(Value::String(value)) => value,
                        _ => return Err(err("beforeJson is required")),
                    };
                    let after = match field(&request, "afterJson") {
                        Some(Value::String(value)) => value,
                        _ => return Err(err("afterJson is required")),
                    };
                    let bytes = match field(&request, "bytesHex") {
                        Some(Value::String(value)) => value,
                        _ => return Err(err("bytesHex is required")),
                    };
                    umf_core::arrow_ipc_inspection::complete_arrow_schema_ipc(
                        document, before, after, bytes, ctx,
                    )?
                }
                #[cfg(feature = "embedded-adapters")]
                "arrow.ipc.exportSchemaNative" => {
                    let document =
                        field(&request, "document").ok_or_else(|| err("document is required"))?;
                    Value::string_utf8(hex(
                        &umf_core::arrow_ipc_inspection::encode_arrow_schema_ipc_native(
                            document, &resources, ctx,
                        )?,
                    ))
                }
                #[cfg(feature = "embedded-adapters")]
                "arrow.ipc.prepareRename" => {
                    let document =
                        field(&request, "document").ok_or_else(|| err("document is required"))?;
                    let policy =
                        field(&request, "request").ok_or_else(|| err("request is required"))?;
                    umf_core::arrow_ipc_inspection::prepare_arrow_ipc_rename(
                        document, policy, &resources, ctx,
                    )?
                }
                #[cfg(feature = "embedded-adapters")]
                "arrow.ipc.prepareRenameFooter" => {
                    let document =
                        field(&request, "document").ok_or_else(|| err("document is required"))?;
                    let policy =
                        field(&request, "request").ok_or_else(|| err("request is required"))?;
                    let schema_hex = match field(&request, "schemaHex") {
                        Some(Value::String(value)) => value,
                        _ => return Err(err("schemaHex is required")),
                    };
                    umf_core::arrow_ipc_inspection::prepare_arrow_ipc_rename_footer(
                        document, policy, schema_hex, &resources, ctx,
                    )?
                }
                #[cfg(feature = "embedded-adapters")]
                "arrow.ipc.completeRename" => {
                    let document =
                        field(&request, "document").ok_or_else(|| err("document is required"))?;
                    let policy =
                        field(&request, "request").ok_or_else(|| err("request is required"))?;
                    let schema_hex = match field(&request, "schemaHex") {
                        Some(Value::String(value)) => value,
                        _ => return Err(err("schemaHex is required")),
                    };
                    let footer_hex =
                        field(&request, "footerHex").ok_or_else(|| err("footerHex is required"))?;
                    umf_core::arrow_ipc_inspection::complete_arrow_ipc_rename(
                        document, policy, schema_hex, footer_hex, &resources, ctx,
                    )?
                }
                #[cfg(feature = "embedded-adapters")]
                "arrow.ipc.renameNative" => {
                    let document =
                        field(&request, "document").ok_or_else(|| err("document is required"))?;
                    let policy =
                        field(&request, "request").ok_or_else(|| err("request is required"))?;
                    umf_core::arrow_ipc_inspection::rename_arrow_ipc_field_native(
                        document, policy, &resources, ctx,
                    )?
                }
                _ => return Err(err("Unknown Arrow IPC capture operation")),
            };
            encode(&result, ctx)
        })();
        result_envelope(result)
    }
}
pub const ARROW_IPC_PROFILE: &str = "umf-r8-arrow-ipc/0.1.0";
pub use arrow_ipc_capture_binding::{
    execute_wire as execute_arrow_ipc_wire,
    execute_wire_with_control as execute_arrow_ipc_wire_with_control,
};
pub mod artifact_references_binding;
#[cfg(feature = "codegen")]
mod codegen;
pub mod core_key_tuple_binding;
mod fixtures_binding;
mod read_sets_binding;
pub mod core_key_verification_binding;
pub mod core_record_type_verification_binding;
#[cfg(feature = "embedded-adapters")]
pub mod delta_ddl_binding;
pub mod delta_log_binding;
pub mod delta_schema_table;
pub mod delta_spark_hash;
pub mod host_response_frames;
pub mod javascript_numeric_runtime;
pub mod json_number_binding;
#[cfg(feature = "embedded-adapters")]
pub mod json_schema_import_session_binding;
pub mod parquet_capture_binding;
pub mod parquet_record_type_binding;
pub const PARQUET_CAPTURE_PROFILE: &str = parquet_capture_binding::PROFILE;
pub use parquet_capture_binding::{
    execute_wire as execute_parquet_capture_wire,
    execute_wire_with_control as execute_parquet_capture_wire_with_control,
};
pub mod avro_cardinality_binding;
#[cfg(feature = "embedded-adapters")]
pub mod avro_field_record_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod cardinality_sqlserver_projection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod protobuf_document;
#[cfg(feature = "embedded-adapters")]
pub mod protobuf_source;
pub mod record_members_inspection_binding;
#[cfg(feature = "embedded-adapters")]
pub mod record_type_binding;
pub mod rfc3339_exact_instant_binding;
pub mod workflow_binding;
pub mod security_authority_guard_binding;
pub mod security_disclosure_literal_binding;
pub mod security_domains_binding;
pub mod security_functions_binding;
pub mod security_logic_binding;
pub mod security_candidate_condition_binding;
pub mod security_parameters_binding;
pub mod security_policy_source_binding;
pub mod security_protection_source_binding;
pub mod security_queries_binding;
pub mod security_read_registration_binding;
pub mod semantic_value;
#[cfg(feature = "embedded-adapters")]
pub mod sqlserver_field_record_projection_binding;
#[cfg(feature = "codegen")]
pub use umf_codegen::generation::PythonClientHostReadV3;

/// Opt-in owner for compiled codegen resources. Construction and each call
/// receive separate host-control contexts; this handle contains no callbacks.
#[cfg(feature = "codegen")]
#[derive(Clone, Copy)]
enum CodegenResourceOrigin { Ordinary, InstalledCanonical }

#[cfg(feature = "codegen")]
pub struct CodegenResourcesHandle {
    resources: umf_codegen::CodegenResources,
    origin: CodegenResourceOrigin,
}

// Read-only cfg-only stage observations, not admission or authority flags.
#[cfg(all(test, feature = "codegen"))]
#[derive(Debug)]
enum InstalledFactoryStage<'a> {
    AdmissionStart(&'a Utf16),
    AdmissionComplete(&'a Utf16),
    CompilationStart,
    CompilationComplete,
    OriginPublicationAttempt,
}

#[cfg(feature = "codegen")]
impl CodegenResourcesHandle {
    pub(crate) fn resources(&self) -> &umf_codegen::CodegenResources {
        &self.resources
    }

    pub const RESOURCE_NAMES: &'static [&'static str] = &[
            "coreSchema",
            "referenceSchema",
            "packageSchema",
            "constraints",
            "domainPolicy",
            "tablesPackage",
            "actionsPackage",
            "bindingPackage",
            "stableBindingPackage",
            "sagaPackage",
    ];

    pub fn new_with_control(
        wire_json: &str,
        control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
    ) -> Result<Self, EngineError> {
        let mut ctx = Context::ordinary().with_host_control(control);
        let mut value = decode(wire_json, &mut ctx)?;
        if text_field(&value, "op").as_deref() != Some("codegen/createResources") {
            return Err(fail(
                "REQUEST",
                "codegen/createResources operation is required",
            ));
        }
        let mut resources = take_field(&mut value, "resources")
            .ok_or_else(|| fail("REQUEST", "Explicit codegen resources are required"))?;
        let compiled = codegen::build_resources(&mut resources, &mut ctx)?;
        ctx.charge_work(1, Utf16::default())?;
        Ok(Self {
            resources: compiled,
            origin: CodegenResourceOrigin::Ordinary,
        })
    }

    /// Construct from owner-admitted values without a tagged JSON resource
    /// re-encoding. The caller keeps conversion and compilation in one Context.
    pub fn from_resources_with_context(
        mut raw: Value,
        ctx: &mut Context<'_>,
    ) -> Result<Self, EngineError> {
        let Value::Object(fields) = &raw else {
            return Err(fail(
                "REQUEST",
                "Explicit codegen resources must be an object",
            ));
        };
        Self::check_resource_names(fields.iter().map(|(key,_)|key),ctx)?;
        let resources = ctx.with_codegen_construction(|ctx| codegen::build_resources(&mut raw, ctx))?;
        if !matches!(&raw, Value::Object(fields) if fields.is_empty()) {
            return Err(fail("REQUEST", "Duplicate explicit codegen resource"));
        }
        ctx.charge_work(1, Utf16::default())?;
        ctx.charge_work(0, Utf16::default())?;
        Ok(Self { resources, origin: CodegenResourceOrigin::Ordinary })
    }

    fn check_resource_names<'k>(keys:impl IntoIterator<Item=&'k Utf16>,ctx:&mut Context<'_>)->Result<(),EngineError>{
        for key in keys {
            let mut known = false;
            for name in Self::RESOURCE_NAMES {
                ctx.charge_work(1, Utf16::default())?;
                // Fixed ASCII names compare in place; no uncharged temporary
                // UTF-16 name copies are constructed during admission.
                if key.len() == name.len() {
                    ctx.charge_work(key.len(), Utf16::default())?;
                    if key.units().iter().copied().eq(name.encode_utf16()) {
                        known = true;
                        break;
                    }
                }
            }
            if !known {
                return Err(fail("REQUEST", "Unknown explicit codegen resource"));
            }
        }
        Ok(())
    }
    #[doc(hidden)]
    pub fn from_owned_resources_with_context(mut fields:Vec<(Utf16,umf_core::value::OwnedCoreJson)>,operation:&umf_core::value::OwnedCoreOperation,ctx:&mut Context<'_>)->Result<Self,EngineError>{
        Self::check_resource_names(fields.iter().map(|(key,_)|key),ctx)?;
        let resources=ctx.with_codegen_construction(|ctx|codegen::build_owned_resources(&mut fields,operation,ctx))?;
        if !fields.is_empty(){return Err(fail("REQUEST","Duplicate explicit codegen resource"));}
        ctx.charge_work(1,Utf16::default())?;
        ctx.charge_work(0,Utf16::default())?;
        Ok(Self{resources,origin:CodegenResourceOrigin::Ordinary})
    }

    /// Distinct closed installed input. DATA is never admission proof.
    /// Schedule: all9 materialize -> all9 full admission -> shared compilation.
    /// The supplied Context owns every phase; no counter reset or CLI defaults.
    pub fn from_installed_with_context(ctx: &mut Context<'_>) -> Result<Self, EngineError> {
        Self::from_installed_impl(ctx, #[cfg(test)] None)
    }

    // The fixed DATA source and sole installed-origin write remain here, outside
    // the shared admission/compile body and every authored-fixture entry.
    fn from_installed_impl(ctx: &mut Context<'_>, #[cfg(test)] mut observe: Option<&mut dyn FnMut(InstalledFactoryStage<'_>)>) -> Result<Self, EngineError> {
        ctx.with_catalog_value_limit(|ctx| {
            umf_core::value::OwnedCoreOperation::with_context(ctx, |ctx, operation| {
                let raw = ctx.with_work_phase("native-installed-materialization", |ctx| {
                    umf_core::canonical_codegen_resources::materialize_installed_codegen_resources(ctx)
                })?;
                let mut handle = Self::admit_and_compile_installed_bundle(raw, operation, ctx,
                    #[cfg(test)] &mut observe)?;
                // Only this closed factory may mark completed installed origin.
                // Initial ordinary construction and this real write are both paid.
                ctx.charge_work(1, Utf16::default())?;
                #[cfg(test)]
                if let Some(observer) = observe.as_deref_mut() { observer(InstalledFactoryStage::OriginPublicationAttempt); }
                handle.origin = CodegenResourceOrigin::InstalledCanonical;
                Ok(handle)
            })
        })
    }

    // Unadmitted Value input, complete original ordered admission and compilation.
    // Successful completion is still Ordinary; this helper cannot set origin.
    fn admit_and_compile_installed_bundle(raw: Value, operation: &umf_core::value::OwnedCoreOperation, ctx: &mut Context<'_>, #[cfg(test)] observe: &mut Option<&mut dyn FnMut(InstalledFactoryStage<'_>)>) -> Result<Self, EngineError> {
        ctx.charge_work(std::mem::size_of::<Value>().div_ceil(std::mem::size_of::<usize>()).saturating_add(1), Utf16::default())?;
        let Value::Object(raw) = raw else {
            return Err(fail("REQUEST", "Installed canonical resource bundle is invalid"));
        };
        let count = raw.len();
        let pair_words = std::mem::size_of::<(Utf16, umf_core::value::OwnedCoreJson)>().div_ceil(std::mem::size_of::<usize>());
        let raw_pair_words = std::mem::size_of::<(Utf16, Value)>().div_ceil(std::mem::size_of::<usize>());
        // Reserve storage, iterator state and all raw-pair moves before
        // the iterator consumes its first item. Real publication writes
        // below are separately paid; generated values mint nothing.
        ctx.charge_work(count.saturating_mul(pair_words.saturating_add(raw_pair_words)).saturating_add(6), Utf16::default())?;
        let mut admitted = Vec::new();
        admitted.try_reserve_exact(count).map_err(|_| fail("LIMIT", "Installed admitted resource storage unavailable"))?;
        ctx.with_work_phase("native-installed-full-admission", |ctx| {
            for (key, value) in raw {
                #[cfg(test)]
                if let Some(observer) = observe.as_deref_mut() { observer(InstalledFactoryStage::AdmissionStart(&key)); }
                let value = umf_core::value::OwnedCoreJson::admit_factory_resource(value, &key, operation, ctx)?;
                #[cfg(test)]
                if let Some(observer) = observe.as_deref_mut() { observer(InstalledFactoryStage::AdmissionComplete(&key)); }
                ctx.charge_work(pair_words.saturating_add(1), Utf16::default())?;
                admitted.push((key, value));
            }
            Ok::<(), EngineError>(())
        })?;
        #[cfg(test)]
        if let Some(observer) = observe.as_deref_mut() { observer(InstalledFactoryStage::CompilationStart); }
        let handle = ctx.with_work_phase("native-resource-compilation", |ctx| {
            Self::from_owned_resources_with_context(admitted, operation, ctx)
        })?;
        #[cfg(test)]
        if let Some(observer) = observe.as_deref_mut() { observer(InstalledFactoryStage::CompilationComplete); }
        Ok(handle)
    }

    #[cfg(test)]
    fn from_installed_with_stage_events(ctx: &mut Context<'_>, observer: &mut dyn FnMut(InstalledFactoryStage<'_>)) -> Result<Self, EngineError> {
        Self::from_installed_impl(ctx, Some(observer))
    }

    // Authored test fixtures can reach only the same paid ordinary completion.
    // There is no public resource selector, generated DATA override or origin flag.
    #[cfg(test)]
    fn from_installed_fixture_with_stage_events(raw: Value, ctx: &mut Context<'_>, observer: &mut dyn FnMut(InstalledFactoryStage<'_>)) -> Result<Self, EngineError> {
        let mut observe = Some(observer);
        ctx.with_catalog_value_limit(|ctx| {
            umf_core::value::OwnedCoreOperation::with_context(ctx, |ctx, operation| {
                Self::admit_and_compile_installed_bundle(raw, operation, ctx, &mut observe)
            })
        })
    }

    /// Provenance must belong to this actual completed handle. A Python mode
    /// string, supplied manifest or ordinary custom-resource handle cannot mint it.
    pub fn resource_source_manifest_with_context(&self, ctx: &mut Context<'_>) -> Result<Value, EngineError> {
        ctx.charge_work(1, Utf16::default())?;
        if !matches!(self.origin, CodegenResourceOrigin::InstalledCanonical) {
            return Err(fail("REQUEST", "Installed canonical source manifest is unavailable on this handle"));
        }
        umf_core::canonical_codegen_resources::installed_resource_source_manifest(ctx)
    }

    pub fn execute_with_control(
        &self,
        wire_json: &str,
        control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
    ) -> String {
        let result = (|| {
            let mut ctx = Context::ordinary().with_host_control(control);
            let request = decode(wire_json, &mut ctx)?;
            self.execute_request_with_context(request, &mut ctx)
        })();
        result_envelope(result)
    }

    /// Execute an owner-decoded request with its existing cumulative Context.
    /// Transport adapters own only conversion; the shared dispatcher owns semantics.
    pub fn execute_request_with_context(
        &self,
        mut request: Value,
        ctx: &mut Context<'_>,
    ) -> Result<String, EngineError> {
        let operation = text_field(&request, "op")
            .and_then(|op| op.strip_prefix("codegen/").map(str::to_owned))
            .ok_or_else(|| fail("REQUEST", "Codegen operation is required"))?;
        if operation == "createResources" || operation == "generatePythonClientHostV3" {
            return Err(fail("REQUEST", "Operation is not available on this handle"));
        }
        codegen::execute_with_resources(&operation, &mut request, &self.resources, ctx)
    }

    pub fn execute_host_read_v3_with_control(
        &self,
        wire_json: &str,
        host_read: &mut dyn umf_codegen::generation::PythonClientHostReadV3,
        control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
    ) -> String {
        let result = (|| {
            let mut ctx = Context::ordinary().with_host_control(control);
            let mut request = decode(wire_json, &mut ctx)?;
            if text_field(&request, "op").as_deref() != Some("codegen/generatePythonClientHostV3") {
                return Err(fail("REQUEST", "Unknown codegen host-read operation"));
            }
            codegen::execute_host_read_with_resources(
                &mut request,
                host_read,
                &self.resources,
                &mut ctx,
            )
        })();
        result_envelope(result)
    }
}

use umf_core::{
    copy_json, engine::WireRegistry, schema::SchemaResources, serialization::Format, Capabilities,
    Context, Diagnostic, Engine, EngineError, Registry, ResourceProfile, ResourceSet, Severity,
    Utf16, Value,
};
pub use umf_tagged_wire::{decode, encode, transport_context};
use umf_tagged_wire::{
    decode_with_member_bytes, encode_owned, units_wire_size, wire_size, write_units, write_wire,
};

const HOST_CALLBACK_WIRE_LIMIT: usize = 32 * 1024 * 1024;

/// Encode a callback value under ordinary semantic limits, with an independent
/// bound on the larger tagged-wire representation.
pub fn encode_host_callback_value(
    value: &Value,
    ctx: &mut Context<'_>,
) -> Result<String, EngineError> {
    let value = copy_json(value, ctx)?;
    let size = wire_size(&value, ctx)?;
    if size > HOST_CALLBACK_WIRE_LIMIT {
        return Err(EngineError::new(
            "RESOURCE_LIMIT",
            Utf16::default(),
            "GraphQL callback wire exceeds the transport limit",
        ));
    }
    ctx.charge_work(size, Utf16::default())?;
    let mut output = String::with_capacity(size);
    write_wire(&value, &mut output);
    debug_assert_eq!(output.len(), size);
    Ok(output)
}

/// Bound and meter a host callback's tagged value before parsing it in the
/// same operation Context's independent transport scope.
pub fn decode_host_callback_value(wire: &str, ctx: &mut Context<'_>) -> Result<Value, EngineError> {
    let size = wire.encode_utf16().count();
    if size > HOST_CALLBACK_WIRE_LIMIT {
        return Err(EngineError::new(
            "RESOURCE_LIMIT",
            Utf16::default(),
            "GraphQL callback wire exceeds the transport limit",
        ));
    }
    ctx.charge_work(size, Utf16::default())?;
    ctx.with_tagged_transport_limit(|ctx| decode(wire, ctx))
}

pub fn encode_callback_request(
    payload: &Value,
    document: &Value,
    path: &Utf16,
    scope: &str,
    ctx: &mut Context<'_>,
) -> Result<String, EngineError> {
    let payload = copy_json(payload, ctx)?;
    let document = copy_json(document, ctx)?;
    ctx.charge_work(path.len(), Utf16::default())?;
    ctx.charge_work(scope.encode_utf16().count(), Utf16::default())?;
    ctx.charge_work(4, Utf16::default())?;
    let request = Value::Object(vec![
        (Utf16::from("payload"), payload),
        (Utf16::from("document"), document),
        (Utf16::from("path"), Value::String(path.clone())),
        (Utf16::from("scope"), Value::string_utf8(scope.to_owned())),
    ]);
    // Payload and document were each admitted before their source snapshots;
    // this private request wrapper must not reapply semantic depth/count limits.
    encode_owned(&request, ctx)
}

/// Encode the semantic validator's two borrowed, already-admitted snapshots
/// without making another deep copy in the host bridge.
pub fn encode_semantic_validator_request(
    value: &Value,
    definition: &Value,
    ctx: &mut Context<'_>,
) -> Result<String, EngineError> {
    let value_key = Utf16::from("value");
    let definition_key = Utf16::from("definition");
    let prefix = r#"{"kind":"object","members":[{"key":"#;
    let middle = r#","value":"#;
    let between = r#"},{"key":"#;
    let suffix = r#","value":"#;
    ctx.charge_work(3, Utf16::default())?;
    let value_key_size = units_wire_size(value_key.units(), ctx)?;
    let definition_key_size = units_wire_size(definition_key.units(), ctx)?;
    let value_size = wire_size(value, ctx)?;
    let definition_size = wire_size(definition, ctx)?;
    let size = prefix.len()
        + value_key_size
        + middle.len()
        + value_size
        + between.len()
        + definition_key_size
        + suffix.len()
        + definition_size
        + 3; // }]
    ctx.charge_work(size, Utf16::default())?;
    let mut output = String::with_capacity(size);
    output.push_str(prefix);
    write_units(value_key.units(), &mut output);
    output.push_str(middle);
    write_wire(value, &mut output);
    output.push_str(between);
    write_units(definition_key.units(), &mut output);
    output.push_str(suffix);
    write_wire(definition, &mut output);
    output.push('}');
    output.push_str("]}");
    debug_assert_eq!(output.len(), size);
    Ok(output)
}

pub fn copy_wire(wire_json: &str, catalog: bool) -> Result<String, EngineError> {
    // Tagged UTF-16 unit arrays inflate the token count, but copy_json's
    // ordinary contract has no aggregate copied-text ceiling. Decode and
    // transport under the separate envelope limits, then let Rust re-admit
    // the semantic tree under structural limits; `catalog` raises only the
    // finite value budget, mirroring the read path.
    let mut transport = transport_context();
    let value = decode(wire_json, &mut transport)?;
    let mut context = if catalog { Context::catalog() } else { Context::ordinary() };
    let value = copy_json(&value, &mut context)?;
    encode(&value, &mut transport)
}

pub mod controlled_envelope;
pub use controlled_envelope::result_envelope_with_context;

/// Serialize a closed host-independent result envelope. Error path/message are
/// UTF-16 code units so lone surrogates survive every binding boundary.
pub fn result_envelope(result: Result<String, EngineError>) -> String {
    let envelope = match result {
        Ok(wire) => serde_json::json!({
            "profile": "umf.core-wire/1",
            "status": "ok",
            "wire": wire,
        }),
        Err(error) => serde_json::json!({
            "profile": "umf.core-wire/1",
            "status": "error",
            "code": error.code,
            "pathUnits": error.path.units(),
            "messageUnits": error.message.units(),
        }),
    };
    // Serialize directly into serde_json's byte buffer. Display routes every
    // escaped fragment through a formatting adapter for large nested wires.
    serde_json::to_string(&envelope).expect("JSON value serialization is infallible")
}

pub fn copy_wire_envelope(wire_json: &str, catalog: bool) -> String {
    result_envelope(copy_wire(wire_json, catalog))
}

/// Read an arbitrary JSON/YAML value through the core serializer, preserving
/// its ordinary per-value structural and source-text limits.
pub fn read_value_wire(wire_json: &str, format: &str) -> String {
    run_value_wire(wire_json, format, false, None)
}

pub fn read_value_wire_with_control(
    wire_json: &str,
    format: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    run_value_wire(wire_json, format, false, Some(control))
}

/// Read the TypeScript `readJsonValue` profile through an explicit opt-in
/// operation. Generic `readValueWire` keeps its Rust YAML/JSON semantics.
/// `catalog` selects the explicitly larger finite value budget that mirrors
/// the host `withCatalogResourceProfile` scope; every other limit stays as
/// ordinary.
pub fn read_typescript_json_value_wire(wire_json: &str, format: &str, catalog: bool) -> String {
    run_typescript_json_value_wire(wire_json, format, catalog, None)
}

pub fn read_typescript_json_value_wire_with_control(
    wire_json: &str,
    format: &str,
    catalog: bool,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    run_typescript_json_value_wire(wire_json, format, catalog, Some(control))
}

pub fn write_typescript_json_value_wire(wire_json: &str, format: &str, catalog: bool) -> String {
    run_typescript_json_value_writer_wire(wire_json, format, None, catalog)
}

pub fn write_typescript_json_value_wire_with_control(
    wire_json: &str,
    format: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
    catalog: bool,
) -> String {
    run_typescript_json_value_writer_wire(wire_json, format, Some(control), catalog)
}

fn run_typescript_json_value_wire(
    wire_json: &str,
    format: &str,
    catalog: bool,
    control: Option<&mut dyn FnMut(usize) -> Result<(), EngineError>>,
) -> String {
    let result = (|| {
        let format = match format {
            "json" => Some(Format::Json),
            "yaml" => Some(Format::Yaml),
            _ => return Err(fail("FORMAT", "Format must be json or yaml")),
        };
        let ctx = if catalog { Context::catalog() } else { Context::ordinary() };
        let mut ctx = if let Some(control) = control {
            ctx.with_host_control(control)
        } else {
            ctx
        };
        let value = decode(wire_json, &mut ctx)?;
        let Value::String(source) = value else {
            return Err(fail("SOURCE", "Source text must be a string"));
        };
        let result =
            umf_core::serialization::read_typescript_json_value(source.units(), format, &mut ctx)?;
        encode(&result, &mut ctx)
    })();
    result_envelope(result)
}

fn run_typescript_json_value_writer_wire(
    wire_json: &str,
    format: &str,
    control: Option<&mut dyn FnMut(usize) -> Result<(), EngineError>>,
    catalog: bool,
) -> String {
    let result = (|| {
        let format = match format {
            "json" => Some(Format::Json),
            "yaml" => Some(Format::Yaml),
            _ => return Err(fail("FORMAT", "Format must be json or yaml")),
        };
        let ctx = if catalog { Context::catalog() } else { Context::ordinary() };
        let mut ctx = if let Some(control) = control {
            ctx.with_host_control(control)
        } else {
            ctx
        };
        let value = decode(wire_json, &mut ctx)?;
        let source =
            umf_core::serialization::write_typescript_json_value(&value, format, &mut ctx)?;
        encode(&Value::String(source), &mut ctx)
    })();
    result_envelope(result)
}

/// Write an arbitrary admitted core value as JSON/YAML using Rust's writer.
pub fn write_value_wire(wire_json: &str, format: &str) -> String {
    run_value_wire(wire_json, format, true, None)
}

pub fn write_value_wire_with_control(
    wire_json: &str,
    format: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    run_value_wire(wire_json, format, true, Some(control))
}

/// Execute one `umf-128/1` codec operation. Tagged admission, the codec, and
/// tagged result encoding share this invocation context and host controls.
pub fn execute_bit128_wire(wire_json: &str) -> String {
    run_bit128_wire(wire_json, Context::ordinary())
}

pub fn execute_bit128_wire_with_control(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    run_bit128_wire(wire_json, Context::ordinary().with_host_control(control))
}

fn run_bit128_wire(wire_json: &str, mut ctx: Context<'_>) -> String {
    let result = (|| {
        let request = decode(wire_json, &mut ctx)?;
        if text_field(&request, "profile").as_deref() != Some("umf-128/1") {
            return Err(fail("REQUEST", "umf-128/1 profile is required"));
        }
        let op = text_field(&request, "op")
            .ok_or_else(|| fail("REQUEST", "Codec operation is required"))?;
        let args = field(&request, "args")
            .ok_or_else(|| fail("REQUEST", "Codec arguments are required"))?;
        let value = |name: &str| {
            field(args, name).ok_or_else(|| fail("REQUEST", &format!("{name} is required")))
        };
        let result = match op.as_str() {
            "parseBits128" => umf_core::bit128::parse_bits128(value("text")?, &mut ctx)?,
            "parseUuid" => umf_core::bit128::parse_uuid(value("text")?, &mut ctx)?,
            "bits128FromBytes" => umf_core::bit128::bits128_from_bytes(value("bytes")?, &mut ctx)?,
            "bits128ToBytes" => umf_core::bit128::bits128_to_bytes(value("value")?, &mut ctx)?,
            "uuidFromBits128" => umf_core::bit128::uuid_from_bits128(value("value")?, &mut ctx)?,
            "uuidToBits128" => umf_core::bit128::uuid_to_bits128(value("value")?, &mut ctx)?,
            "compareBits128" => {
                umf_core::bit128::compare_bits128(value("left")?, value("right")?, &mut ctx)?
            }
            "bits128ToWords" => {
                umf_core::bit128::bits128_to_words(value("value")?, value("signed")?, &mut ctx)?
            }
            "bits128FromWords" => {
                umf_core::bit128::bits128_from_words(value("words")?, value("signed")?, &mut ctx)?
            }
            "bits128ToInteger" => {
                umf_core::bit128::bits128_to_integer(value("value")?, value("signed")?, &mut ctx)?
            }
            "bits128FromInteger" => umf_core::bit128::bits128_from_integer(
                value("literal")?,
                value("signed")?,
                &mut ctx,
            )?,
            "classifyNativeType" => {
                umf_core::bit128::classify_native_type(value("input")?, &mut ctx)?
            }
            "inspectBit128Binding" => {
                validation_value(umf_core::bit128_binding::inspect_bit128_binding(
                    value("binding")?,
                    value("logical")?,
                    &mut ctx,
                )?)
            }
            "encodeBit128CarrierValue" => umf_core::bit128_binding::encode_carrier_value(
                value("binding")?,
                value("logical")?,
                value("identity")?,
                value("literal")?,
                &mut ctx,
            )?,
            "decodeBit128CarrierValue" => umf_core::bit128_binding::decode_carrier_value(
                value("binding")?,
                value("logical")?,
                value("identity")?,
                value("slots")?,
                &mut ctx,
            )?,
            "encodeBit128Record" => umf_core::bit128_binding::encode_record(
                value("binding")?,
                value("logical")?,
                value("identity")?,
                value("values")?,
                &mut ctx,
            )?,
            "decodeBit128Record" => umf_core::bit128_binding::decode_record(
                value("binding")?,
                value("logical")?,
                value("identity")?,
                value("slots")?,
                &mut ctx,
            )?,
            "projectBit128Model" => umf_core::bit128_binding::project_model(
                value("binding")?,
                value("logical")?,
                value("lossPolicy")?,
                &mut ctx,
            )?,
            "recoverBit128ModelProjection" => {
                umf_core::bit128_binding::recover_model(value("report")?, value("text")?, &mut ctx)?
            }
            "encodeBit128FileRecord" => umf_core::bit128_binding::encode_file_record(
                value("binding")?,
                value("logical")?,
                value("identity")?,
                value("values")?,
                &mut ctx,
            )?,
            "decodeBit128FileRecord" => umf_core::bit128_binding::decode_file_record(
                value("binding")?,
                value("logical")?,
                value("identity")?,
                value("datum")?,
                &mut ctx,
            )?,
            "projectBit128CarrierSchema" => umf_core::bit128_binding::project_carrier_schema(
                value("binding")?,
                value("logical")?,
                value("identity")?,
                value("policy")?,
                &mut ctx,
            )?,
            "recoverBit128CarrierProjection" => {
                umf_core::bit128_binding::recover_carrier_projection(
                    value("report")?,
                    value("text")?,
                    &mut ctx,
                )?
            }
            _ => return Err(fail("REQUEST", "Unknown umf-128/1 operation")),
        };
        encode(&result, &mut ctx)
    })();
    result_envelope(result)
}

fn run_value_wire(
    wire_json: &str,
    format: &str,
    write: bool,
    control: Option<&mut dyn FnMut(usize) -> Result<(), EngineError>>,
) -> String {
    let result = (|| {
        let format = match format {
            "json" => Format::Json,
            "yaml" => Format::Yaml,
            _ => return Err(fail("FORMAT", "Format must be json or yaml")),
        };
        let ctx = Context::ordinary();
        let mut ctx = if let Some(control) = control {
            ctx.with_host_control(control)
        } else {
            ctx
        };
        let value = decode(wire_json, &mut ctx)?;
        let result = if write {
            Value::String(umf_core::serialization::write_json_value(
                &value, format, &mut ctx,
            )?)
        } else {
            let Value::String(source) = value else {
                return Err(fail("SOURCE", "Source text must be a string"));
            };
            umf_core::serialization::read_json_value(source.units(), format, &mut ctx)?
        };
        encode(&result, &mut ctx)
    })();
    result_envelope(result)
}

pub fn error_envelope(error: EngineError) -> String {
    result_envelope(Err(error))
}

/// Versioned resource-free profile for the generated-reference structural diff.
pub const DOCUMENT_COMPARISON_PROFILE: &str = "umf.schema-comparison/1";

pub fn execute_document_comparison_wire(wire_json: &str) -> String {
    let mut no_control = |_amount: usize| Ok(());
    execute_document_comparison_wire_with_control(wire_json, &mut no_control)
}

/// Decode ordered core values, compare them in one controlled invocation, and
/// encode the exact change list without constructing an Engine or resources.
pub fn execute_document_comparison_wire_with_control(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let result = (|| {
        let mut ctx = Context::ordinary().with_host_control(control);
        let request = decode(wire_json, &mut ctx)?;
        if text_field(&request, "profile").as_deref() != Some(DOCUMENT_COMPARISON_PROFILE) {
            return Err(fail(
                "REQUEST",
                "umf.schema-comparison/1 profile is required",
            ));
        }
        let before =
            field(&request, "before").ok_or_else(|| fail("REQUEST", "Before value is required"))?;
        let after =
            field(&request, "after").ok_or_else(|| fail("REQUEST", "After value is required"))?;
        let result = umf_core::structural_diff::compare_documents(before, after, &mut ctx)?;
        encode(&result, &mut ctx)
    })();
    result_envelope(result)
}

/// Versioned opt-in dispatcher for preservation, inspection, parsing, and
/// transactional node editing in CONTRACT-002. `resources` is an ordered array of `{uri,
/// source}` entries; it performs no I/O and is charged by the same invocation
/// Context as request decoding, the operation, and result encoding.
pub const JSON_SCHEMA_PROFILE: &str = "umf-r5-json-schema/0.1.0";

#[cfg(feature = "embedded-adapters")]
fn check_validator_schema_id(id: &Value) -> Result<(), EngineError> {
    if matches!(id, Value::String(value) if value == &Utf16::from("https://json-schema.org/draft/2020-12/schema")) {
        return Err(fail("SCHEMA_ID", "The JSON Schema metaschema identity is reserved"));
    }
    Ok(())
}

/// Retained immutable resources for a prepared JSON Schema binding. The inner
/// runtime is private so callers cannot replace pinned schemas or registries.
#[cfg(feature = "embedded-adapters")]
pub struct PreparedJsonSchemaRuntime {
    runtime: umf_core::json_schema_adapter::JsonSchemaRuntime,
    validators: Mutex<HashMap<String, Arc<umf_core::schema::CompiledSchema>>>,
}

#[cfg(feature = "embedded-adapters")]
pub fn prepare_json_schema_runtime() -> Result<PreparedJsonSchemaRuntime, EngineError> {
    let mut setup = Context::ordinary();
    Ok(PreparedJsonSchemaRuntime {
        runtime: umf_core::json_schema_adapter::JsonSchemaRuntime::new(&mut setup)?,
        validators: Mutex::new(HashMap::new()),
    })
}

#[cfg(feature = "embedded-adapters")]
pub fn prepare_json_schema_runtime_with_control(
    setup_control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> Result<PreparedJsonSchemaRuntime, EngineError> {
    let mut setup = Context::ordinary().with_host_control(setup_control);
    Ok(PreparedJsonSchemaRuntime {
        runtime: umf_core::json_schema_adapter::JsonSchemaRuntime::new(&mut setup)?,
        validators: Mutex::new(HashMap::new()),
    })
}

#[cfg(feature = "embedded-adapters")]
pub fn execute_json_schema_wire(wire_json: &str) -> String {
    let mut no_control = |_amount: usize| Ok(());
    execute_json_schema_wire_with_control(wire_json, &mut no_control)
}

#[cfg(feature = "embedded-adapters")]
pub fn execute_json_schema_wire_with_control(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    execute_json_schema_wire_inner(wire_json, control, None, None)
}

/// Execute through a factory-prepared immutable runtime. One new Context
/// spans this call's transport, operation, and result encoding.
#[cfg(feature = "embedded-adapters")]
pub fn execute_prepared_json_schema_wire_with_control(
    runtime: &PreparedJsonSchemaRuntime,
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    execute_json_schema_wire_inner(wire_json, control, Some(&runtime.runtime), Some(&runtime.validators))
}

#[cfg(feature = "embedded-adapters")]
pub fn execute_prepared_json_schema_wire(
    runtime: &PreparedJsonSchemaRuntime,
    wire_json: &str,
) -> String {
    let mut no_control = |_amount: usize| Ok(());
    execute_prepared_json_schema_wire_with_control(runtime, wire_json, &mut no_control)
}

#[cfg(feature = "embedded-adapters")]
fn execute_json_schema_wire_inner(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
    runtime: Option<&umf_core::json_schema_adapter::JsonSchemaRuntime>,
    validator_cache: Option<&Mutex<HashMap<String, Arc<umf_core::schema::CompiledSchema>>>>,
) -> String {
    use umf_core::json_schema_adapter as schema;
    let result = (|| {
        let mut ctx = Context::ordinary().with_host_control(control);
        let request = decode(wire_json, &mut ctx)?;
        if text_field(&request, "profile").as_deref() != Some(JSON_SCHEMA_PROFILE) {
            return Err(fail(
                "REQUEST",
                "umf-r5-json-schema/0.1.0 profile is required",
            ));
        }
        let op = text_field(&request, "op")
            .ok_or_else(|| fail("REQUEST", "JSON Schema operation is required"))?;
        let document = || {
            field(&request, "document")
                .ok_or_else(|| fail("REQUEST", "JSON Schema document is required"))
        };
        let value = match op.as_str() {
            "validatorRegisterSchema" => {
                if let Some(Value::Array(identities)) = field(&request, "identities") {
                    for id in identities {
                        check_validator_schema_id(id)?;
                    }
                }
                let schema = field(&request, "schema").ok_or_else(|| fail("REQUEST", "Validator schema is required"))?;
                if let Some(id) = field(schema, "$id") {
                    check_validator_schema_id(id)?;
                }
                umf_core::schema::CompiledSchema::validate_consumer_metaschema_only(schema, &mut ctx)?;
                Value::Bool(true)
            }
            "validatorSchemaEqual" => {
                let left = field(&request, "left").ok_or_else(|| fail("REQUEST", "Left schema is required"))?;
                let right = field(&request, "right").ok_or_else(|| fail("REQUEST", "Right schema is required"))?;
                Value::Bool(umf_core::python_value::instances_equal(left, right, &mut ctx)?)
            }
            "validatorCompile" => {
                let key = string_field(&request, "key")?;
                let schema_value = field(&request, "schema")
                    .ok_or_else(|| fail("REQUEST", "Validator schema is required"))?;
                if let Some(id) = field(schema_value, "$id") {
                    check_validator_schema_id(id)?;
                }
                let strict = match field(&request, "strict") { Some(Value::Bool(value)) => *value, _ => true };
                let mut resources = umf_core::schema::SchemaResources::default();
                if let Some(Value::Array(items)) = field(&request, "resources") {
                    for item in items {
                        let uri = field(item, "uri").and_then(as_utf16)
                            .ok_or_else(|| fail("REQUEST", "Validator resource URI is required"))?;
                        let schema = field(item, "schema")
                            .ok_or_else(|| fail("REQUEST", "Validator resource schema is required"))?;
                        resources.entries.push((uri.clone(), schema.clone()));
                    }
                }
                let compiled = umf_core::schema::CompiledSchema::compile_consumer(
                    schema_value, &resources, strict, &mut ctx,
                )?;
                let mut cache = validator_cache.ok_or_else(|| fail("RUNTIME", "Prepared validator runtime is required"))?
                    .lock().map_err(|_| fail("RUNTIME", "Validator cache is unavailable"))?;
                if !cache.contains_key(&key) && cache.len() >= 4096 {
                    return Err(fail("SCHEMA_CACHE_LIMIT", "Prepared validator cache reached its 4096-schema limit"));
                }
                cache.insert(key, Arc::new(compiled));
                Value::Bool(true)
            }
            "validatorValidate" => {
                let key = string_field(&request, "key")?;
                let compiled = validator_cache.ok_or_else(|| fail("RUNTIME", "Prepared validator runtime is required"))?
                    .lock().map_err(|_| fail("RUNTIME", "Validator cache is unavailable"))?
                    .get(&key).cloned().ok_or_else(|| fail("SCHEMA_NOT_FOUND", "Compiled validator is not registered"))?;
                let data = field(&request, "data").ok_or_else(|| fail("REQUEST", "Validator data is required"))?;
                let errors = compiled.validate(data, &mut ctx)?;
                Value::Array(errors.into_iter().map(|error| object(vec![
                    ("instancePath", Value::String(error.instance_path)),
                    ("schemaPath", Value::String(error.schema_path)),
                    ("keyword", Value::String(error.keyword.into())),
                    ("params", error.params),
                    ("message", Value::String(error.message)),
                ])).collect())
            }
            "importJsonSchema" => {
                let items = match field(&request, "resources") {
                    Some(Value::Array(items)) => items,
                    _ => {
                        return Err(fail(
                            "REQUEST",
                            "JSON Schema resources must be an explicit ordered array",
                        ));
                    }
                };
                ctx.charge_work(items.len(), Utf16::default())?;
                let mut resources = Vec::with_capacity(items.len());
                for item in items {
                    let uri = field(item, "uri")
                        .and_then(as_utf16)
                        .ok_or_else(|| fail("REQUEST", "JSON Schema resource URI is required"))?;
                    let resource_source =
                        field(item, "source").and_then(as_utf16).ok_or_else(|| {
                            fail("REQUEST", "JSON Schema resource source is required")
                        })?;
                    ctx.charge_work(
                        uri.len()
                            .saturating_add(resource_source.len())
                            .saturating_add(1),
                        Utf16::default(),
                    )?;
                    resources.push((uri.clone(), resource_source.units().to_vec()));
                }
                let source = field(&request, "source")
                    .and_then(as_utf16)
                    .ok_or_else(|| fail("REQUEST", "JSON Schema source is required"))?;
                let id = field(&request, "id")
                    .and_then(as_utf16)
                    .ok_or_else(|| fail("REQUEST", "JSON Schema id is required"))?;
                let base = field(&request, "baseUri")
                    .and_then(as_utf16)
                    .ok_or_else(|| fail("REQUEST", "JSON Schema base URI is required"))?;
                match runtime {
                    Some(runtime) => schema::import_json_schema_with_runtime(
                        source.units(),
                        id,
                        base,
                        &resources,
                        runtime,
                        &mut ctx,
                    )?,
                    None => {
                        schema::import_json_schema(source.units(), id, base, &resources, &mut ctx)?
                    }
                }
            }
            "inspectJsonSchemaPayload" => {
                let payload = field(&request, "payload")
                    .ok_or_else(|| fail("REQUEST", "JSON Schema payload is required"))?;
                let path = field(&request, "path")
                    .and_then(as_utf16)
                    .ok_or_else(|| fail("REQUEST", "JSON Schema payload path is required"))?;
                Value::Array(
                    schema::inspect_registered_payload(payload, path, &mut ctx)?
                        .into_iter()
                        .map(diagnostic_value)
                        .collect(),
                )
            }
            "inspectJsonSchema" => {
                let validation = match runtime {
                    Some(runtime) => {
                        schema::inspect_json_schema_with_runtime(document()?, runtime, &mut ctx)?
                    }
                    None => schema::inspect_json_schema(document()?, &mut ctx)?,
                };
                validation_value(validation)
            }
            "exportJsonSchema" => {
                let exported = match runtime {
                    Some(runtime) => {
                        schema::export_json_schema_with_runtime(document()?, runtime, &mut ctx)?
                    }
                    None => schema::export_json_schema(document()?, &mut ctx)?,
                };
                Value::String(exported)
            }
            "exportJsonSchemaResources" => Value::Array(
                match runtime {
                    Some(runtime) => schema::export_json_schema_resources_with_runtime(
                        document()?,
                        runtime,
                        &mut ctx,
                    )?,
                    None => schema::export_json_schema_resources(document()?, &mut ctx)?,
                }
                .into_iter()
                .map(|(uri, source)| {
                    object(vec![
                        ("uri", Value::String(uri)),
                        ("source", Value::String(source)),
                    ])
                })
                .collect(),
            ),
            "exportJsonSchemaBundle" => {
                let bundle = match runtime {
                    Some(runtime) => schema::export_json_schema_bundle_with_runtime(
                        document()?,
                        runtime,
                        &mut ctx,
                    )?,
                    None => schema::export_json_schema_bundle(document()?, &mut ctx)?,
                };
                object(vec![
                    ("root", Value::String(bundle.root_json)),
                    (
                        "resources",
                        Value::Array(
                            bundle
                                .resources_json
                                .into_iter()
                                .map(|(uri, source)| {
                                    object(vec![
                                        ("uri", Value::String(uri)),
                                        ("source", Value::String(source)),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                    ("source", bundle.source),
                    (
                        "diagnostics",
                        Value::Array(
                            bundle
                                .diagnostics
                                .into_iter()
                                .map(diagnostic_value)
                                .collect(),
                        ),
                    ),
                ])
            }
            "validateJsonSchemaDocumentForGet" => {
                match runtime {
                    Some(runtime) => {
                        schema::payload_from_document_with_runtime(document()?, runtime, &mut ctx)?;
                    }
                    None => {
                        schema::payload_from_document(document()?, &mut ctx)?;
                    }
                }
                Value::Bool(true)
            }
            "getJsonSchemaNode" => {
                let pointer = field(&request, "pointer")
                    .and_then(as_utf16)
                    .ok_or_else(|| fail("REQUEST", "JSON Schema pointer is required"))?;
                let node = match runtime {
                    Some(runtime) => schema::get_json_schema_node_with_runtime(
                        document()?,
                        pointer,
                        runtime,
                        &mut ctx,
                    )?,
                    None => schema::get_json_schema_node(document()?, pointer, &mut ctx)?,
                };
                node.tagged_value_preserving_extras(&mut ctx)?
            }
            "walkJsonSchema" => {
                let positions = match runtime {
                    Some(runtime) => {
                        schema::walk_json_schema_with_runtime(document()?, runtime, &mut ctx)?
                    }
                    None => schema::walk_json_schema(document()?, &mut ctx)?,
                };
                let mut output = Vec::with_capacity(positions.len());
                for position in positions {
                    output.push(object(vec![
                        ("pointer", Value::String(position.pointer)),
                        (
                            "node",
                            position.node.tagged_value_preserving_extras(&mut ctx)?,
                        ),
                    ]));
                }
                Value::Array(output)
            }
            "parseNativeJson" => {
                let source = field(&request, "source")
                    .and_then(as_utf16)
                    .ok_or_else(|| fail("REQUEST", "Native JSON source is required"))?;
                umf_core::native_json::NativeJsonTree::parse_json(source.units(), &mut ctx)?
                    .tagged_value_preserving_extras(&mut ctx)?
            }
            "parseNativeYaml" => {
                let source = field(&request, "source")
                    .and_then(as_utf16)
                    .ok_or_else(|| fail("REQUEST", "Native YAML source is required"))?;
                let option_text = |name: &str| {
                    field(&request, name)
                        .and_then(as_utf16)
                        .map(|value| value.to_utf8().unwrap_or_default())
                };
                let version = field(&request, "version").map(|value| {
                    as_utf16(value)
                        .and_then(|text| text.to_utf8().ok())
                        .unwrap_or_default()
                });
                let date_only = option_text("dateOnly");
                let boolean_lexicon = option_text("booleanLexicon");
                umf_core::native_json::NativeJsonTree::parse_yaml_with_options(
                    source.units(),
                    version.as_deref(),
                    date_only.as_deref(),
                    boolean_lexicon.as_deref(),
                    &mut ctx,
                )?
                .tagged_value_preserving_extras(&mut ctx)?
            }
            "editJsonSchemaNode" => {
                let pointer = field(&request, "pointer")
                    .and_then(as_utf16)
                    .ok_or_else(|| fail("REQUEST", "JSON Schema pointer is required"))?;
                let replacement = field(&request, "replacement")
                    .and_then(as_utf16)
                    .ok_or_else(|| fail("REQUEST", "JSON Schema replacement is required"))?;
                match runtime {
                    Some(runtime) => {
                        runtime.edit_node(document()?, pointer, replacement.units(), &mut ctx)?
                    }
                    None => schema::edit_node_with_embedded_registry(
                        document()?,
                        pointer,
                        replacement.units(),
                        &mut ctx,
                    )?,
                }
            }
            _ => return Err(fail("REQUEST", "Unknown JSON Schema operation")),
        };
        encode(&value, &mut ctx)
    })();
    result_envelope(result)
}

/// Exact opt-in capability identity shared by CLI, Node/Bun, WASM and Python.
pub const ICEBERG_SCHEMA_PROFILE: &str = "umf-r5-iceberg-schema/0.1.0";

#[cfg(feature = "embedded-adapters")]
fn shared_iceberg_schema_resources(
    ctx: &mut Context<'_>,
) -> Result<std::sync::Arc<umf_core::iceberg_schema::IcebergSchemaResources>, EngineError> {
    use std::sync::{Arc, OnceLock};
    use umf_core::iceberg_schema::IcebergSchemaResources;

    static RESOURCES: OnceLock<Arc<IcebergSchemaResources>> = OnceLock::new();
    // A warm immutable resource lookup still participates in this operation's
    // control budget. The cache never retains callbacks or user input.
    ctx.charge_work(1, Utf16::default())?;
    let ordinary = ctx.profile() == umf_core::context::ResourceProfile::Cooperative
        && ctx.limits() == umf_core::context::Limits::ordinary();
    if ordinary {
        if let Some(resources) = RESOURCES.get() {
            return Ok(Arc::clone(resources));
        }
    }
    // Do not invoke host controls from inside OnceLock initialization: a
    // callback may reenter the binding while resource construction is active.
    let resources = Arc::new(IcebergSchemaResources::new(ctx)?);
    if ordinary {
        return Ok(umf_core::resource_cache::publish_completed(&RESOURCES, resources));
    }
    Ok(resources)
}

/// Execute the standalone Iceberg 1.11 schema subset through pinned Rust
/// resources. The tagged wire carries UTF-16 strings and lossless document
/// values; host bindings never parse the native schema or replacement JSON.
#[cfg(feature = "embedded-adapters")]
pub fn execute_iceberg_wire(wire_json: &str) -> String {
    let mut no_control = |_amount: usize| Ok(());
    execute_iceberg_wire_with_control(wire_json, &mut no_control)
}

/// The caller's work hook covers wire admission, resource lookup or
/// construction, the selected operation, and result encoding under one fresh
/// ordinary Context.
#[cfg(feature = "embedded-adapters")]
pub fn execute_iceberg_wire_with_control(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let result = (|| {
        use umf_core::iceberg_schema::{
            export_iceberg_schema, get_iceberg_node, import_iceberg_schema, inspect_iceberg,
            inspect_iceberg_payload, propose_iceberg_node_edit,
        };

        let mut ctx = Context::ordinary().with_host_control(control);
        let request = decode(wire_json, &mut ctx)?;
        let op = field(&request, "op")
            .and_then(as_utf16)
            .and_then(|value| value.to_utf8().ok())
            .ok_or_else(|| fail("REQUEST", "Iceberg operation is required"))?;
        if !matches!(
            op.as_str(),
            "iceberg.schema.import"
                | "iceberg.schema.export"
                | "iceberg.schema.inspect"
                | "iceberg.schema.getNode"
                | "iceberg.schema.proposeNodeEdit"
                | "iceberg.schema.inspectPayload"
        ) {
            return Err(fail("REQUEST", "Unknown Iceberg schema operation"));
        }
        let resources = shared_iceberg_schema_resources(&mut ctx)?;
        let text = |name: &str| {
            field(&request, name)
                .and_then(as_utf16)
                .ok_or_else(|| fail("REQUEST", &format!("Iceberg {name} string is required")))
        };
        let document = || {
            field(&request, "document")
                .ok_or_else(|| fail("REQUEST", "Iceberg document is required"))
        };
        let payload = || {
            field(&request, "payload").ok_or_else(|| fail("REQUEST", "Iceberg payload is required"))
        };
        let value = match op.as_str() {
            "iceberg.schema.import" => {
                import_iceberg_schema(text("source")?.units(), text("id")?, &resources, &mut ctx)?
            }
            "iceberg.schema.export" => {
                Value::String(export_iceberg_schema(document()?, &resources, &mut ctx)?)
            }
            "iceberg.schema.inspect" => {
                iceberg_validation_value(inspect_iceberg(document()?, &resources, &mut ctx)?)
            }
            "iceberg.schema.inspectPayload" => Value::Array(
                inspect_iceberg_payload(payload()?, &resources, &mut ctx)?
                    .into_iter()
                    .map(iceberg_diagnostic_value)
                    .collect(),
            ),
            "iceberg.schema.getNode" => {
                get_iceberg_node(document()?, text("pointer")?, &resources, &mut ctx)?
                    .tagged_value_preserving_extras(&mut ctx)?
            }
            "iceberg.schema.proposeNodeEdit" => {
                let (candidate, validation) = propose_iceberg_node_edit(
                    document()?,
                    text("pointer")?,
                    text("replacement")?.units(),
                    &resources,
                    &mut ctx,
                )?;
                object(vec![
                    ("document", candidate),
                    ("validation", iceberg_validation_value(validation)),
                ])
            }
            _ => unreachable!("Iceberg operation was checked above"),
        };
        encode(&value, &mut ctx)
    })();
    result_envelope(result)
}

/// Exact opt-in identity for Arrow integration-schema JSON preservation.
pub const ARROW_SCHEMA_PROFILE: &str = "umf-r8-arrow-schema/0.1.0";

/// Opt-in owner for one prepared Arrow schema grammar/resources set.
/// Construction and each operation use independent caller-provided controls.
#[cfg(feature = "embedded-adapters")]
pub struct ArrowSchemaResourcesHandle {
    resources: umf_core::arrow_schema::ArrowSchemaResources,
}

#[cfg(feature = "embedded-adapters")]
impl ArrowSchemaResourcesHandle {
    pub fn new_with_control(
        setup_wire: &str,
        control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
    ) -> Result<Self, EngineError> {
        let mut ctx = Context::ordinary().with_host_control(control);
        let request = decode(setup_wire, &mut ctx)?;
        if text_field(&request, "op").as_deref() != Some("arrow.schema.createResources") {
            return Err(fail(
                "REQUEST",
                "arrow.schema.createResources operation is required",
            ));
        }
        let resources = umf_core::arrow_schema::ArrowSchemaResources::new(&mut ctx)?;
        Ok(Self { resources })
    }

    pub fn execute_with_control(
        &self,
        wire_json: &str,
        control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
    ) -> String {
        let result = (|| {
            let mut ctx = Context::ordinary().with_host_control(control);
            let request = decode(wire_json, &mut ctx)?;
            let value = execute_arrow_schema_request(request, &self.resources, &mut ctx)?;
            encode(&value, &mut ctx)
        })();
        result_envelope(result)
    }
}

/// Execute Arrow schema JSON operations over the tagged UTF-16 transport.
/// This profile covers schema JSON preservation only; it does not validate
/// IPC, record batches, dictionary data, or native Arrow runtime behavior.
#[cfg(feature = "embedded-adapters")]
pub fn execute_arrow_schema_wire(wire_json: &str) -> String {
    let mut no_control = |_amount: usize| Ok(());
    execute_arrow_schema_wire_with_control(wire_json, &mut no_control)
}

#[cfg(feature = "embedded-adapters")]
pub fn execute_arrow_schema_wire_with_control(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let result = (|| {
        let mut ctx = Context::ordinary().with_host_control(control);
        let request = decode(wire_json, &mut ctx)?;
        let op = field(&request, "op")
            .and_then(as_utf16)
            .and_then(|value| value.to_utf8().ok())
            .ok_or_else(|| fail("REQUEST", "Arrow schema operation is required"))?;
        if !matches!(
            op.as_str(),
            "arrow.schema.import"
                | "arrow.schema.export"
                | "arrow.schema.inspect"
                | "arrow.schema.getNode"
                | "arrow.schema.proposeNodeEdit"
                | "arrow.schema.validatePayload"
        ) {
            return Err(fail("REQUEST", "Unknown Arrow schema operation"));
        }
        let resources = umf_core::arrow_schema::ArrowSchemaResources::new(&mut ctx)?;
        let value = execute_arrow_schema_request(request, &resources, &mut ctx)?;
        encode(&value, &mut ctx)
    })();
    result_envelope(result)
}

#[cfg(feature = "embedded-adapters")]
fn execute_arrow_schema_request(
    request: Value,
    resources: &umf_core::arrow_schema::ArrowSchemaResources,
    ctx: &mut Context<'_>,
) -> Result<Value, EngineError> {
    use umf_core::arrow_schema::{
        export_arrow_schema, get_arrow_node, import_arrow_schema, inspect_arrow,
        propose_arrow_node_edit,
    };
    let op = field(&request, "op")
        .and_then(as_utf16)
        .and_then(|value| value.to_utf8().ok())
        .ok_or_else(|| fail("REQUEST", "Arrow schema operation is required"))?;
    if !matches!(
        op.as_str(),
        "arrow.schema.import"
            | "arrow.schema.export"
            | "arrow.schema.inspect"
            | "arrow.schema.getNode"
            | "arrow.schema.proposeNodeEdit"
            | "arrow.schema.validatePayload"
    ) {
        return Err(fail("REQUEST", "Unknown Arrow schema operation"));
    }
    let text = |name: &str| {
        field(&request, name)
            .and_then(as_utf16)
            .ok_or_else(|| fail("REQUEST", &format!("Arrow {name} string is required")))
    };
    let document =
        || field(&request, "document").ok_or_else(|| fail("REQUEST", "Arrow document is required"));
    match op.as_str() {
        "arrow.schema.import" => {
            import_arrow_schema(text("source")?.units(), text("id")?, resources, ctx)
        }
        "arrow.schema.export" => Ok(Value::String(export_arrow_schema(
            document()?,
            resources,
            ctx,
        )?)),
        "arrow.schema.inspect" => Ok(arrow_validation_value(inspect_arrow(
            document()?,
            resources,
            ctx,
        )?)),
        "arrow.schema.validatePayload" => {
            let payload = field(&request, "payload")
                .ok_or_else(|| fail("REQUEST", "Arrow payload is required"))?;
            let scope = text("scope")?
                .to_utf8()
                .map_err(|_| fail("REQUEST", "Arrow scope must be UTF-8"))?;
            let diagnostics = umf_core::arrow_schema::validate_arrow_extension_payload(
                payload,
                document()?,
                text("path")?,
                &scope,
                resources,
                ctx,
            )?;
            Ok(Value::Array(
                diagnostics.into_iter().map(diagnostic_value).collect(),
            ))
        }
        "arrow.schema.getNode" => {
            Ok(
                get_arrow_node(document()?, text("pointer")?, resources, ctx)?
                    .tagged_value_preserving_extras(ctx)?,
            )
        }
        "arrow.schema.proposeNodeEdit" => {
            let (candidate, validation) = propose_arrow_node_edit(
                document()?,
                text("pointer")?,
                text("replacement")?.units(),
                resources,
                ctx,
            )?;
            Ok(object(vec![
                ("document", candidate),
                ("validation", arrow_validation_value(validation)),
            ]))
        }
        _ => unreachable!("Arrow schema operation was checked above"),
    }
}

#[cfg(feature = "embedded-adapters")]
fn arrow_validation_value(validation: umf_core::Validation) -> Value {
    Value::Object(vec![
        (Utf16::from("valid"), Value::Bool(validation.valid)),
        (Utf16::from("complete"), Value::Bool(validation.complete)),
        (
            Utf16::from("diagnostics"),
            Value::Array(
                validation
                    .diagnostics
                    .into_iter()
                    .enumerate()
                    .map(|(index, item)| {
                        let code = Value::String(item.code.clone());
                        let path = Value::String(item.path.clone());
                        let message = Value::String(item.message.clone());
                        let severity = Value::string_utf8(if item.severity == Severity::Warning {
                            "warning"
                        } else {
                            "error"
                        });
                        let fields =
                            if index == 0 && item.code == Utf16::from("ARROW_NATIVE_UNVERIFIED") {
                                vec![
                                    (Utf16::from("code"), code),
                                    (Utf16::from("path"), path),
                                    (Utf16::from("severity"), severity),
                                    (Utf16::from("message"), message),
                                ]
                            } else {
                                vec![
                                    (Utf16::from("code"), code),
                                    (Utf16::from("path"), path),
                                    (Utf16::from("message"), message),
                                    (Utf16::from("severity"), severity),
                                ]
                            };
                        Value::Object(fields)
                    })
                    .collect(),
            ),
        ),
    ])
}

/// Exact opt-in identity for the bounded Protobuf descriptor inspector.
pub const PROTOBUF_INSPECT_PROFILE: &str = "umf-r5-protobuf-inspect/0.1.0";

/// Versioned opt-in Avro field metadata projection. This operation does not
/// parse Avro source text or activate the default Avro adapter.
pub const AVRO_FIELDS_PROFILE: &str = "umf-r5-avro-fields/0.1.0";

/// Versioned opt-in structural Avro schema inspection. This profile reports
/// only its explicit structural subset and never certifies Avro validity.
pub const AVRO_INSPECT_PROFILE: &str = "umf-r5-avro-inspect/0.1.0";

/// Versioned opt-in UMF document admission plus native Avro inspection.
pub const AVRO_DOCUMENT_INSPECT_PROFILE: &str = "umf-r5-avro-document-inspect/0.1.0";

/// Versioned opt-in Avro candidate-edit operation. This does not activate the
/// default Avro adapter or claim native Avro validity.
#[cfg(feature = "embedded-adapters")]
pub const AVRO_CANDIDATE_PROFILE: &str = "umf-r5-avro-candidate/0.1.0";

pub fn execute_avro_fields_wire(wire_json: &str) -> String {
    let mut no_control = |_amount: usize| Ok(());
    execute_avro_fields_wire_with_control(wire_json, &mut no_control)
}

pub fn execute_avro_fields_wire_with_control(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let result = (|| {
        use umf_core::{
            avro_fields::{derive_avro_fields, AvroDependency},
            native_json::NativeJsonTree,
        };
        let mut ctx = Context::ordinary().with_host_control(control);
        let request = decode(wire_json, &mut ctx)?;
        if text_field(&request, "op").as_deref() != Some("avro.fields.derive") {
            return Err(fail("REQUEST", "Unknown Avro fields operation"));
        }
        let root = NativeJsonTree::from_tagged_value(
            field(&request, "root").ok_or_else(|| fail("REQUEST", "Avro root is required"))?,
            &mut ctx,
        )?;
        let items = match field(&request, "dependencies") {
            None => &[][..],
            Some(Value::Array(items)) => items.as_slice(),
            _ => return Err(fail("REQUEST", "Avro dependencies must be an array")),
        };
        let mut owned = Vec::with_capacity(items.len());
        for item in items {
            let id = field(item, "id")
                .and_then(as_utf16)
                .cloned()
                .ok_or_else(|| fail("REQUEST", "Dependency id is required"))?;
            let tree = NativeJsonTree::from_tagged_value(
                field(item, "root")
                    .ok_or_else(|| fail("REQUEST", "Dependency root is required"))?,
                &mut ctx,
            )?;
            owned.push((id, tree));
        }
        let dependencies = owned
            .iter()
            .map(|(id, tree)| AvroDependency { id, root: tree })
            .collect::<Vec<_>>();
        let fields = derive_avro_fields(&root, &dependencies, &mut ctx)?;
        let mut output = Vec::with_capacity(fields.len());
        for field in fields {
            let native_field = field
                .native_field
                .tagged_value_preserving_extras(&mut ctx)?;
            let mut element = vec![
                ("id", Value::String(field.element_id)),
                ("name", Value::String(field.name)),
            ];
            if let Some(description) = field.description {
                element.push(("description", Value::String(description)));
            }
            if let Some(scalar) = field.scalar_type {
                element.push(("scalarType", Value::string_utf8(scalar.as_str())));
            }
            element.push(("extensions", Value::Object(Vec::new())));
            let mut item = vec![
                ("path", Value::String(field.path)),
                ("record", Value::String(field.record)),
                ("nativeField", native_field),
                (
                    "element",
                    Value::Object(
                        element
                            .into_iter()
                            .map(|(key, value)| (Utf16::from(key), value))
                            .collect(),
                    ),
                ),
            ];
            if let Some(id) = field.dependency_id {
                item.push(("dependencyId", Value::String(id)));
            }
            output.push(Value::Object(
                item.into_iter()
                    .map(|(key, value)| (Utf16::from(key), value))
                    .collect(),
            ));
        }
        encode(&Value::Array(output), &mut ctx)
    })();
    result_envelope(result)
}

/// Test-only tagged transport candidate for R8 Avro Record Type resolution.
/// This does not implement either TypeScript classification or recovery and
/// must not be treated as raw host read-order evidence.
pub fn execute_avro_record_type_candidate_wire(wire_json: &str) -> String {
    let mut no_control = |_amount: usize| Ok(());
    execute_avro_record_type_candidate_wire_with_control(wire_json, &mut no_control)
}

pub fn execute_avro_record_type_candidate_wire_with_control(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let result = (|| {
        use umf_core::{
            avro_fields::AvroDependency,
            avro_record_type_candidate::{resolve_candidate, Resolution},
            native_json::NativeJsonTree,
        };
        let mut ctx = Context::ordinary().with_host_control(control);
        let request = decode(wire_json, &mut ctx)?;
        if text_field(&request, "op").as_deref() != Some("avro.recordType.resolveCandidate") {
            return Err(fail(
                "REQUEST",
                "Unknown Avro Record Type candidate operation",
            ));
        }
        let root = NativeJsonTree::from_tagged_value(
            field(&request, "root").ok_or_else(|| fail("REQUEST", "Avro root is required"))?,
            &mut ctx,
        )?;
        let rows = match field(&request, "dependencies") {
            None => &[][..],
            Some(Value::Array(rows)) => rows.as_slice(),
            _ => return Err(fail("REQUEST", "Dependencies must be an array")),
        };
        let mut owned = Vec::with_capacity(rows.len());
        for row in rows {
            let id = field(row, "id")
                .and_then(as_utf16)
                .cloned()
                .ok_or_else(|| fail("REQUEST", "Dependency id is required"))?;
            let root = NativeJsonTree::from_tagged_value(
                field(row, "root").ok_or_else(|| fail("REQUEST", "Dependency root is required"))?,
                &mut ctx,
            )?;
            owned.push((id, root));
        }
        let dependencies = owned
            .iter()
            .map(|(id, root)| AvroDependency { id, root })
            .collect::<Vec<_>>();
        let column = field(&request, "column")
            .and_then(as_utf16)
            .cloned()
            .ok_or_else(|| fail("REQUEST", "Column identity is required"))?;
        let candidate = resolve_candidate(&root, &dependencies, &column, &mut ctx)?;
        let resolution = match candidate.resolution {
            Resolution::Direct {
                fullname,
                path,
                dependency_id,
            } => vec![
                ("kind", Value::string_utf8("direct")),
                ("fullname", Value::String(fullname)),
                ("path", Value::String(path)),
                (
                    "dependencyId",
                    dependency_id.map_or(Value::Null, Value::String),
                ),
            ],
            Resolution::Qualified {
                fullname,
                path,
                dependency_id,
            } => vec![
                ("kind", Value::string_utf8("qualified")),
                ("fullname", Value::String(fullname)),
                ("path", Value::String(path)),
                (
                    "dependencyId",
                    dependency_id.map_or(Value::Null, Value::String),
                ),
            ],
            Resolution::Unsupported { reason } => vec![
                ("kind", Value::string_utf8("unsupported")),
                ("reason", Value::string_utf8(reason)),
            ],
            Resolution::Unresolved { fullname } => vec![
                ("kind", Value::string_utf8("unresolved")),
                ("fullname", Value::String(fullname)),
            ],
            Resolution::Ambiguous { fullname } => vec![
                ("kind", Value::string_utf8("ambiguous")),
                ("fullname", Value::String(fullname)),
            ],
        };
        let output = Value::Object(vec![
            (
                Utf16::from("profile"),
                Value::string_utf8("umf-r8-avro-record-type-candidate/0.1.0"),
            ),
            (
                Utf16::from("field"),
                Value::String(candidate.field.element_id),
            ),
            (Utf16::from("record"), Value::String(candidate.field.record)),
            (
                Utf16::from("resolution"),
                Value::Object(
                    resolution
                        .into_iter()
                        .map(|(k, v)| (Utf16::from(k), v))
                        .collect(),
                ),
            ),
            (Utf16::from("complete"), Value::Bool(false)),
        ]);
        encode(&output, &mut ctx)
    })();
    result_envelope(result)
}

/// Inspect tagged Avro schema trees through the bounded structural profile.
/// Dependencies are caller-supplied and ordered; no I/O or parser is invoked.
pub fn execute_avro_inspect_wire(wire_json: &str) -> String {
    let mut no_control = |_amount: usize| Ok(());
    execute_avro_inspect_wire_with_control(wire_json, &mut no_control)
}

pub fn execute_avro_inspect_wire_with_control(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let result = (|| {
        use umf_core::{
            avro_semantics::{inspect_schema, Dependency},
            native_json::NativeJsonTree,
        };
        let mut ctx = Context::ordinary().with_host_control(control);
        let request = decode(wire_json, &mut ctx)?;
        if text_field(&request, "op").as_deref() != Some("avro.schema.inspect") {
            return Err(fail("REQUEST", "Unknown Avro inspection operation"));
        }
        let root = NativeJsonTree::from_tagged_value(
            field(&request, "root").ok_or_else(|| fail("REQUEST", "Avro root is required"))?,
            &mut ctx,
        )?;
        let items = match field(&request, "dependencies") {
            None => &[][..],
            Some(Value::Array(items)) => items.as_slice(),
            _ => return Err(fail("REQUEST", "Avro dependencies must be an array")),
        };
        ctx.charge_work(items.len().saturating_add(1), Utf16::default())?;
        let mut owned = Vec::with_capacity(items.len());
        let mut seen_ids = std::collections::HashSet::<Vec<u16>>::new();
        for item in items {
            let id_ref = field(item, "id")
                .and_then(as_utf16)
                .ok_or_else(|| fail("REQUEST", "Dependency id is required"))?;
            ctx.charge_work(
                id_ref.len().saturating_mul(2).saturating_add(1),
                Utf16::default(),
            )?;
            if !seen_ids.insert(id_ref.units().to_vec()) {
                return Err(fail("AVRO_DEPENDENCY_ID", "Dependency IDs must be unique"));
            }
            let id = id_ref.clone();
            let tree = NativeJsonTree::from_tagged_value(
                field(item, "root")
                    .ok_or_else(|| fail("REQUEST", "Dependency root is required"))?,
                &mut ctx,
            )?;
            owned.push((id, tree));
        }
        let dependencies = owned
            .iter()
            .map(|(id, tree)| Dependency { id, tree })
            .collect::<Vec<_>>();
        let validation = inspect_schema(&root, &dependencies, &mut ctx)?;
        encode(&validation_value(validation), &mut ctx)
    })();
    result_envelope(result)
}

/// Inspect a tagged UMF document, reporting generic admission separately from
/// native Avro structure inspection. This operation never mutates the source.
#[cfg(feature = "embedded-adapters")]
pub fn execute_avro_document_inspect_wire(wire_json: &str) -> String {
    let mut no_control = |_amount: usize| Ok(());
    execute_avro_document_inspect_wire_with_control(wire_json, &mut no_control)
}

#[cfg(feature = "embedded-adapters")]
pub fn execute_avro_document_inspect_wire_with_control(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let result = (|| {
        let mut ctx = Context::ordinary().with_host_control(control);
        let request = decode(wire_json, &mut ctx)?;
        if text_field(&request, "op").as_deref() != Some("avro.document.inspect") {
            return Err(fail(
                "REQUEST",
                "Unknown Avro document inspection operation",
            ));
        }
        let document = field(&request, "document")
            .ok_or_else(|| fail("REQUEST", "UMF document is required"))?;
        let inspection = umf_core::avro_document::inspect_avro_document(document, &mut ctx)?;
        let native = match inspection.native_inspection {
            Some(report) => {
                let Value::Object(mut fields) = validation_value(report) else {
                    unreachable!("validation_value returns an object")
                };
                fields.insert(0, (Utf16::from("status"), Value::string_utf8("inspected")));
                Value::Object(fields)
            }
            None => object(vec![("status", Value::string_utf8("not-run"))]),
        };
        let mut output = vec![
            ("profile", Value::string_utf8(AVRO_DOCUMENT_INSPECT_PROFILE)),
            ("admission", validation_value(inspection.admission)),
            ("nativeInspection", native),
        ];
        if let Some(path) = inspection.payload_path {
            output.push(("payloadPath", Value::String(path)));
        }
        encode(&object(output), &mut ctx)
    })();
    result_envelope(result)
}

/// Propose a lossless node edit to an admitted Avro document through the
/// opt-in candidate profile. `replacementJson` remains source text until the
/// core parses it, preserving integer tokens beyond binary64 precision.
#[cfg(feature = "embedded-adapters")]
pub fn execute_avro_candidate_wire(wire_json: &str) -> String {
    let mut no_control = |_amount: usize| Ok(());
    execute_avro_candidate_wire_with_control(wire_json, &mut no_control)
}

#[cfg(feature = "embedded-adapters")]
pub fn execute_avro_candidate_wire_with_control(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let result = (|| {
        let mut ctx = Context::ordinary().with_host_control(control);
        let request = decode(wire_json, &mut ctx)?;
        if text_field(&request, "op").as_deref() != Some("avro.schema.proposeNodeEdit") {
            return Err(fail("REQUEST", "Unknown Avro candidate operation"));
        }
        let document = field(&request, "document")
            .ok_or_else(|| fail("REQUEST", "Avro document is required"))?;
        let path = field(&request, "path")
            .and_then(as_utf16)
            .ok_or_else(|| fail("REQUEST", "Avro candidate path is required"))?;
        let replacement = field(&request, "replacementJson")
            .and_then(as_utf16)
            .ok_or_else(|| fail("REQUEST", "Avro replacement JSON text is required"))?;
        let dependency_id = match field(&request, "dependencyId") {
            None => None,
            Some(Value::String(value)) => Some(value),
            Some(_) => return Err(fail("REQUEST", "Avro dependencyId must be text")),
        };
        let report = umf_core::avro_document::propose_avro_node_edit(
            document,
            path,
            replacement.units(),
            dependency_id,
            &mut ctx,
        )?;
        encode(&report, &mut ctx)
    })();
    result_envelope(result)
}

/// Inspect a UMF document through the Rust core and return its diagnostics in
/// the ordinary `umf.core-wire/1` result envelope. Admission, inspection, and
/// result encoding share one fresh cooperative context and caller control.
#[cfg(feature = "embedded-adapters")]
pub fn execute_protobuf_inspect_wire(wire_json: &str) -> String {
    let mut no_control = |_amount: usize| Ok(());
    execute_protobuf_inspect_wire_with_control(wire_json, &mut no_control)
}

#[cfg(feature = "embedded-adapters")]
pub fn execute_protobuf_inspect_wire_with_control(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let result = (|| {
        let mut ctx = Context::ordinary().with_host_control(control);
        let request = decode(wire_json, &mut ctx)?;
        let op = text_field(&request, "op")
            .ok_or_else(|| fail("REQUEST", "Protobuf inspect operation is required"))?;
        if op != "protobuf.descriptor.inspect" {
            return Err(fail("REQUEST", "Unknown Protobuf inspect operation"));
        }
        let document = field(&request, "document")
            .ok_or_else(|| fail("REQUEST", "Protobuf document is required"))?;
        let validation = umf_core::protobuf_inspect::inspect_protobuf_document(document, &mut ctx)?;
        encode(&validation_value(validation), &mut ctx)
    })();
    result_envelope(result)
}

/// Execute one opt-in CONTRACT-049 numeric operation through the Rust core.
/// This separate profile does not change the R3 codegen protocol or ordinary
/// JSON number admission. A supplied context requires explicit core resources
/// and is validated against the current document and selected Field.
pub fn execute_javascript_numeric_wire(wire_json: &str) -> String {
    let mut no_control = |_amount: usize| Ok(());
    execute_javascript_numeric_wire_with_control(wire_json, &mut no_control)
}

pub fn execute_javascript_numeric_wire_with_control(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let result = (|| {
        let request = {
            let mut transport = transport_context().with_host_control(control);
            decode(wire_json, &mut transport)?
        };
        if text_field(&request, "profile").as_deref() != Some("umf.javascript-numeric/1.0.0") {
            return Err(fail("REQUEST", "JavaScript numeric profile is required"));
        }
        let operation = text_field(&request, "op")
            .ok_or_else(|| fail("REQUEST", "JavaScript numeric operation is required"))?;
        let (literal, output) = {
            let mut operation_context = Context::ordinary().with_host_control(control);
            match operation.as_str() {
                "exactDecimal" => {
                    let token = string_field(&request, "token")?;
                    let token = umf_core::javascript_numeric::exact_decimal(
                        &token,
                        &mut operation_context,
                    )?;
                    let literal = numeric_carrier("decimalToken", &token);
                    (literal.clone(), literal)
                }
                "integerFromBigInt" => {
                    let token = string_field(&request, "token")?;
                    let token = umf_core::javascript_numeric::integer_from_bigint(
                        &token,
                        &mut operation_context,
                    )?;
                    let literal = numeric_carrier("integerToken", &token);
                    (literal.clone(), literal)
                }
                "integerToBigInt" => {
                    let token = carrier_field(&request, "integerToken")?;
                    let integer = umf_core::javascript_numeric::integer_to_bigint(
                        &token,
                        &mut operation_context,
                    )?;
                    (
                        numeric_carrier("integerToken", &token),
                        Value::String(Utf16::from(integer)),
                    )
                }
                "admitJavascriptNumber" => {
                    let bits = string_field(&request, "numberBits")?;
                    if bits.len() != 16 || !bits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                        return Err(fail("JAVASCRIPT_NUMERIC", "Expected binary64 bit pattern"));
                    }
                    let bits = u64::from_str_radix(&bits, 16)
                        .map_err(|_| fail("JAVASCRIPT_NUMERIC", "Expected binary64 bit pattern"))?;
                    let number = f64::from_bits(bits);
                    let scalar_type = string_field(&request, "scalarType")?;
                    let token = umf_core::javascript_numeric::admit_javascript_number(
                        number,
                        &scalar_type,
                        &mut operation_context,
                    )?;
                    let carrier = if scalar_type == "integer" {
                        "integerToken"
                    } else {
                        "decimalToken"
                    };
                    let literal = numeric_carrier(carrier, &token);
                    (literal.clone(), literal)
                }
                "numericToNumberLossless" => {
                    let (carrier, token) = numeric_literal_field(&request)?;
                    let number = umf_core::javascript_numeric::numeric_to_number_lossless(
                        &token,
                        carrier == "integerToken",
                        &mut operation_context,
                    )?;
                    (numeric_carrier(carrier, &token), Value::Number(number))
                }
                _ => return Err(fail("REQUEST", "Unknown JavaScript numeric operation")),
            }
        };

        if let Some(context) = field(&request, "context") {
            let resources = field(&request, "resources").ok_or_else(|| {
                fail(
                    "REQUEST",
                    "Explicit resources are required for Field context",
                )
            })?;
            let engine = {
                let mut catalog = Context::catalog().with_host_control(control);
                Engine::new(
                    ResourceSet::new(
                        required_field(resources, "coreSchema")?,
                        required_field(resources, "referenceSchema")?,
                        required_field(resources, "packageSchema")?,
                        required_field(resources, "constraints")?,
                        required_field(resources, "domainPolicy")?,
                    ),
                    &mut catalog,
                )?
            };
            let document = required_field(context, "document")?;
            let field_context = required_field(context, "field")?;
            let module_id = string_field(&field_context, "module")?;
            let element_id = string_field(&field_context, "element")?;
            let registry = Registry::new();
            let mut capabilities = NumericNoCapabilities;
            let validation = {
                let mut operation_context = Context::ordinary().with_host_control(control);
                engine.validate_core_field_value(
                    &document,
                    &module_id,
                    &element_id,
                    &literal,
                    &registry,
                    &mut capabilities,
                    &mut operation_context,
                )?
            };
            let validation = validation_value(validation);
            let mut operation_context = Context::ordinary().with_host_control(control);
            return encode(
                &object(vec![("result", output), ("validation", validation)]),
                &mut operation_context,
            );
        }
        let mut operation_context = Context::ordinary().with_host_control(control);
        encode(&output, &mut operation_context)
    })();
    result_envelope(result)
}

struct NumericNoCapabilities;
impl Capabilities for NumericNoCapabilities {
    fn validate_extension(
        &mut self,
        _token: u64,
        _payload: &Value,
        _context: &umf_core::SemanticContext,
    ) -> Result<Vec<Diagnostic>, Utf16> {
        Err(Utf16::from(
            "No extension callback is installed for numeric context validation",
        ))
    }
}

fn text_field(value: &Value, name: &str) -> Option<String> {
    field(value, name)
        .and_then(as_utf16)
        .and_then(|value| value.to_utf8().ok())
}

fn string_field(value: &Value, name: &str) -> Result<String, EngineError> {
    let value = field(value, name)
        .and_then(as_utf16)
        .ok_or_else(|| fail("REQUEST", "Required text value is missing"))?;
    value
        .to_utf8()
        .map_err(|_| fail("REQUEST", "Text must contain well-formed UTF-16"))
}

fn required_field(value: &Value, name: &str) -> Result<Value, EngineError> {
    field(value, name)
        .cloned()
        .ok_or_else(|| fail("REQUEST", "Explicit resource or context member is required"))
}

fn numeric_carrier(name: &str, token: &str) -> Value {
    object(vec![(name, Value::String(Utf16::from(token)))])
}

fn carrier_field(request: &Value, carrier: &str) -> Result<String, EngineError> {
    let literal = field(request, "literal")
        .ok_or_else(|| fail("JAVASCRIPT_NUMERIC", "Expected one numeric carrier"))?;
    let Value::Object(members) = literal else {
        return Err(fail("JAVASCRIPT_NUMERIC", "Expected one numeric carrier"));
    };
    if members.len() != 1 || members[0].0 != Utf16::from(carrier) {
        return Err(fail("JAVASCRIPT_NUMERIC", "Expected one numeric carrier"));
    }
    let Value::String(token) = &members[0].1 else {
        return Err(fail("JAVASCRIPT_NUMERIC", "Expected numeric token text"));
    };
    token
        .to_utf8()
        .map_err(|_| fail("JAVASCRIPT_NUMERIC", "Expected numeric token text"))
}

fn numeric_literal_field(request: &Value) -> Result<(&'static str, String), EngineError> {
    let literal = field(request, "literal")
        .ok_or_else(|| fail("JAVASCRIPT_NUMERIC", "Expected one numeric carrier"))?;
    let Value::Object(members) = literal else {
        return Err(fail("JAVASCRIPT_NUMERIC", "Expected one numeric carrier"));
    };
    if members.len() != 1 {
        return Err(fail("JAVASCRIPT_NUMERIC", "Expected one numeric carrier"));
    }
    let carrier = match members[0].0.to_utf8().ok().as_deref() {
        Some("integerToken") => "integerToken",
        Some("decimalToken") => "decimalToken",
        _ => {
            return Err(fail(
                "JAVASCRIPT_NUMERIC",
                "Expected integerToken or decimalToken",
            ));
        }
    };
    let Value::String(token) = &members[0].1 else {
        return Err(fail("JAVASCRIPT_NUMERIC", "Expected numeric token text"));
    };
    let token = token
        .to_utf8()
        .map_err(|_| fail("JAVASCRIPT_NUMERIC", "Expected numeric token text"))?;
    Ok((carrier, token))
}

/// Execute the shared production engine request protocol. Each request uses a
/// catalog context for explicit resource/registry admission and a fresh
/// ordinary context for the document operation. Host callbacks remain supplied
/// by the trusted binding caller; document data never selects executable code.
pub fn execute_request(
    wire_json: &str,
    profile: ResourceProfile,
    capabilities: &mut dyn Capabilities,
) -> String {
    execute_request_with_engine(wire_json, profile, capabilities, None)
}

/// Execute using an explicit binding-owned cooperative work hook. The hook is
/// polled for each charged work unit during decode, resource admission,
/// document work, callbacks, and result encoding. It is never read from wire.
/// For codegen routes, the hook now observes one cumulative operation context
/// across those phases. This intentionally closes the prior split-context gap
/// (decode, compiled-resource admission, and result transport used separate
/// counters); callers should expect bounded outcomes at the cumulative budget.
pub fn execute_request_with_control(
    wire_json: &str,
    profile: ResourceProfile,
    capabilities: &mut dyn Capabilities,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    execute_request_with_engine_and_control(wire_json, profile, capabilities, control, None)
}

/// Execute only the three public Core Cardinality operations through the
/// shared request engine. This additive entry point lets opt-in bindings expose
/// Cardinality without accidentally widening their surface to every core-wire
/// operation. The operation check is performed before semantic execution; the
/// ordinary request path still owns all resource, registry, ordering, and
/// result semantics.
pub fn execute_cardinality_request_with_control(
    wire_json: &str,
    profile: ResourceProfile,
    capabilities: &mut dyn Capabilities,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let operation = {
        let mut context = Context::ordinary().with_host_control(control);
        match context.with_tagged_transport_limit(|ctx| decode(wire_json, ctx)) {
            Ok(request) => field(&request, "op")
                .and_then(as_utf16)
                .and_then(|value| value.to_utf8().ok()),
            Err(error) => return result_envelope(Err(error)),
        }
    };
    if !matches!(
        operation.as_deref(),
        Some(
            "model/inspectCoreCardinality"
                | "model/declareCoreCardinality"
                | "model/verifyCoreCardinalityDeclaration"
        )
    ) {
        return result_envelope(Err(fail(
            "REQUEST",
            "Expected a Core Cardinality operation",
        )));
    }
    execute_request_with_control(wire_json, profile, capabilities, control)
}

pub const CORE_CARDINALITY_BINDING_PROFILE: &str = "umf-core-cardinality/0.1.0";

/// Execute only the four public Core Facets operations through the shared
/// request engine. Internal admission/verification phases remain inaccessible
/// through this narrow binding surface.
pub fn execute_core_facets_request_with_control(
    wire_json: &str,
    profile: ResourceProfile,
    capabilities: &mut dyn Capabilities,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let operation = {
        let mut context = Context::ordinary().with_host_control(control);
        match context.with_tagged_transport_limit(|ctx| decode(wire_json, ctx)) {
            Ok(request) => field(&request, "op")
                .and_then(as_utf16)
                .and_then(|value| value.to_utf8().ok()),
            Err(error) => return result_envelope(Err(error)),
        }
    };
    if !matches!(
        operation.as_deref(),
        Some(
            "model/inspectCoreFacets"
                | "model/declareCoreFacets"
                | "model/verifyCoreFacetDeclaration"
                | "model/historicalCoreFacetPatch"
        )
    ) {
        return result_envelope(Err(fail("REQUEST", "Expected a Core Facets operation")));
    }
    execute_request_with_control(wire_json, profile, capabilities, control)
}

pub const CORE_FACETS_BINDING_PROFILE: &str = "umf-core-facets/0.1.0";

/// Execute only the four public Core Schema Properties operations through the
/// shared request engine, keeping this opt-in binding narrower than core-wire.
pub fn execute_schema_properties_request_with_control(
    wire_json: &str,
    profile: ResourceProfile,
    capabilities: &mut dyn Capabilities,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let operation = {
        let mut context = Context::ordinary().with_host_control(control);
        match context.with_tagged_transport_limit(|ctx| decode(wire_json, ctx)) {
            Ok(request) => field(&request, "op")
                .and_then(as_utf16)
                .and_then(|value| value.to_utf8().ok()),
            Err(error) => return result_envelope(Err(error)),
        }
    };
    if !matches!(
        operation.as_deref(),
        Some(
            "model/inspectCoreSchemaProperties"
                | "model/declareCoreSchemaProperties"
                | "model/validateCoreFieldValue"
                | "model/resolveCoreDefault"
        )
    ) {
        return result_envelope(Err(fail(
            "REQUEST",
            "Expected a Core Schema Properties operation",
        )));
    }
    execute_request_with_control(wire_json, profile, capabilities, control)
}

pub const CORE_SCHEMA_PROPERTIES_BINDING_PROFILE: &str = "umf-core-schema-properties/0.1.0";

/// Execute only explicit current-core Bit128 Field authoring. This additive
/// entry point does not select a package or binding default route.
pub fn execute_core_bit128_field_request_with_control(
    wire_json: &str,
    profile: ResourceProfile,
    capabilities: &mut dyn Capabilities,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let operation = {
        let mut context = Context::ordinary().with_host_control(control);
        match context.with_tagged_transport_limit(|ctx| decode(wire_json, ctx)) {
            Ok(request) => field(&request, "op")
                .and_then(as_utf16)
                .and_then(|value| value.to_utf8().ok()),
            Err(error) => return result_envelope(Err(error)),
        }
    };
    if operation.as_deref() != Some("model/declareCoreBit128Field") {
        return result_envelope(Err(fail(
            "REQUEST",
            "Expected a Core Bit128 Field operation",
        )));
    }
    execute_request_with_control(wire_json, profile, capabilities, control)
}

pub const CORE_BIT128_FIELD_BINDING_PROFILE: &str = "umf-core-bit128-field/0.1.0";

/// Execute only the public CSV Boolean validation and receipt-verification
/// operations. The prepare/finish implementation stages remain internal so an
/// opt-in binding cannot widen its public operation set accidentally.
pub fn execute_csv_boolean_lexical_request_with_control(
    wire_json: &str,
    profile: ResourceProfile,
    capabilities: &mut dyn Capabilities,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let operation = {
        let mut context = Context::ordinary().with_host_control(control);
        match context.with_tagged_transport_limit(|ctx| decode(wire_json, ctx)) {
            Ok(request) => field(&request, "op")
                .and_then(as_utf16)
                .and_then(|value| value.to_utf8().ok()),
            Err(error) => return result_envelope(Err(error)),
        }
    };
    if !matches!(
        operation.as_deref(),
        Some("model/validateCsvBooleanLexical" | "model/verifyCsvBooleanLexical")
    ) {
        return result_envelope(Err(fail(
            "REQUEST",
            "Expected a CSV Boolean lexical validation or verification operation",
        )));
    }
    execute_request_with_control(wire_json, profile, capabilities, control)
}

pub const CSV_BOOLEAN_LEXICAL_BINDING_PROFILE: &str = "umf-csv-boolean-lexical/0.1.0";

/// Default request route with retained resource identity admission and no
/// synthetic control capability. Explicit hooks keep their original route.
pub fn execute_request_with_engine(
    wire_json: &str,
    profile: ResourceProfile,
    capabilities: &mut dyn Capabilities,
    retained_engine: Option<&Engine>,
) -> String {
    if profile == ResourceProfile::HardIsolated {
        return error_envelope(EngineError::new("RESOURCE_PROFILE_UNAVAILABLE", Utf16::default(), "HardIsolated resource profile is unavailable"));
    }
    let mut no_control = |_amount: usize| Ok(());
    result_envelope(execute_request_inner(wire_json, capabilities, &mut no_control, retained_engine, None, false))
}

/// Private opt-in variant that reuses a caller-owned Engine while preserving
/// the ordinary request decoder, registry admission, callbacks, and contexts.
/// The request still carries its five resources as an exact identity witness;
/// they are validated structurally and discarded before registry admission.
pub fn execute_request_with_engine_and_control(
    wire_json: &str,
    profile: ResourceProfile,
    capabilities: &mut dyn Capabilities,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
    retained_engine: Option<&Engine>,
) -> String {
    if profile == ResourceProfile::HardIsolated {
        return error_envelope(EngineError::new(
            "RESOURCE_PROFILE_UNAVAILABLE",
            Utf16::default(),
            "HardIsolated resource profile is unavailable",
        ));
    }
    let result = execute_request_inner(wire_json, capabilities, control, retained_engine, None, true);
    result_envelope(result)
}

/// Binding-owned extension updater supplied directly by the trusted host.
pub trait ModelExtensionEditor {
    fn update(&mut self, payload: Value, ctx: &mut Context<'_>) -> Result<Value, EngineError>;
}

/// Execute a model request with a synchronous updater callback under one
/// cumulative operation Context.
pub fn execute_request_with_engine_editor_and_control(
    wire_json: &str,
    profile: ResourceProfile,
    capabilities: &mut dyn Capabilities,
    editor: &mut dyn ModelExtensionEditor,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
    retained_engine: Option<&Engine>,
) -> String {
    if profile == ResourceProfile::HardIsolated {
        return error_envelope(EngineError::new(
            "RESOURCE_PROFILE_UNAVAILABLE",
            Utf16::default(),
            "HardIsolated resource profile is unavailable",
        ));
    }
    result_envelope(execute_request_inner(
        wire_json,
        capabilities,
        control,
        retained_engine,
        Some(editor),
        true,
    ))
}

/// Execute the closed synchronous V3 codegen host-read route. The callback is
/// supplied by the binding and is never selected or populated from the wire.
#[cfg(feature = "codegen")]
pub fn execute_codegen_host_read_v3_wire_with_control(
    wire_json: &str,
    profile: ResourceProfile,
    host_read: &mut dyn umf_codegen::generation::PythonClientHostReadV3,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    if profile == ResourceProfile::HardIsolated {
        return error_envelope(EngineError::new(
            "RESOURCE_PROFILE_UNAVAILABLE",
            Utf16::default(),
            "HardIsolated resource profile is unavailable",
        ));
    }
    let result = execute_codegen_host_read_v3_inner(wire_json, host_read, control);
    result_envelope(result)
}

#[cfg(feature = "codegen")]
fn execute_codegen_host_read_v3_inner(
    wire_json: &str,
    host_read: &mut dyn umf_codegen::generation::PythonClientHostReadV3,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> Result<String, EngineError> {
    let mut context = Context::ordinary().with_host_control(control);
    let mut request = context.with_tagged_transport_limit(|ctx| decode(wire_json, ctx))?;
    let operation = field(&request, "op")
        .and_then(as_utf16)
        .and_then(|value| value.to_utf8().ok())
        .ok_or_else(|| fail("REQUEST", "Request op is required"))?;
    if operation != "codegen/generatePythonClientHostV3" {
        return Err(fail("REQUEST", "Unknown codegen host-read operation"));
    }
    codegen::execute_host_read_v3(&mut request, host_read, &mut context)
}

// Validator capabilities come only from trusted caller registration, never
// package metadata. Unknown identities refuse; no dynamic loading or I/O.
struct NativeCapabilities<'a> {
    inner: &'a mut dyn Capabilities,
    tokens: &'a BTreeSet<u64>,
    core: Value,
}
impl Capabilities for NativeCapabilities<'_> {
    fn validate_extension(
        &mut self,
        token: u64,
        payload: &Value,
        context: &umf_core::SemanticContext,
    ) -> Result<Vec<Diagnostic>, Utf16> {
        self.validate_extension_with_context(token, payload, context, &mut Context::ordinary())
            .map_err(|e| match e {
                umf_core::CapabilityError::Host(s) => s,
                umf_core::CapabilityError::HostPython { message, .. } => message,
                umf_core::CapabilityError::Engine(e) => e.message,
            })
    }
    fn validate_extension_with_context(
        &mut self,
        token: u64,
        payload: &Value,
        context: &umf_core::SemanticContext,
        ctx: &mut Context<'_>,
    ) -> Result<Vec<Diagnostic>, umf_core::CapabilityError> {
        if !self.tokens.contains(&token) {
            return self
                .inner
                .validate_extension_with_context(token, payload, context, ctx);
        }
        if context.scope != "document" {
            return Ok(vec![]);
        }
        let value = umf_core::lakeview::diagnostics(&context.document, &self.core, ctx)
            .map_err(umf_core::CapabilityError::Engine)?;
        let Value::Array(values) = value else {
            unreachable!()
        };
        Ok(values
            .iter()
            .map(|v| Diagnostic {
                code: field(v, "code").and_then(as_utf16).unwrap().clone(),
                path: field(v, "path").and_then(as_utf16).unwrap().clone(),
                message: field(v, "message").and_then(as_utf16).unwrap().clone(),
                severity: if field(v, "severity") == Some(&Value::string_utf8("warning")) {
                    Severity::Warning
                } else {
                    Severity::Error
                },
                python_text_origin: None,
                python_source_path: false,
            })
            .collect())
    }
    fn python_source_document(&self) -> Option<&umf_core::PythonConsumerValue> {
        self.inner.python_source_document()
    }
}

#[cfg(test)]
std::thread_local! {
    // Each successful registration below compiles one extension schema.
    static WIRE_SCHEMA_COMPILATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn has_dynamic_anchor(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            field_name_equals(key, "$dynamicAnchor") || has_dynamic_anchor(value)
        }),
        Value::Array(items) => items.iter().any(has_dynamic_anchor),
        _ => false,
    }
}

fn wire_schema_footprint(value: &Value) -> usize {
    // Allow for the retained value and the compiler's per-node tables.
    let children = match value {
        Value::Object(fields) => fields.iter().fold(0usize, |total, (key, child)| {
            total
                .saturating_add(key.len().saturating_mul(4))
                .saturating_add(wire_schema_footprint(child))
        }),
        Value::Array(items) => items.iter().fold(0usize, |total, child| {
            total.saturating_add(wire_schema_footprint(child))
        }),
        Value::String(text) => text.len().saturating_mul(4),
        _ => 0,
    };
    128usize.saturating_add(children)
}

fn wire_registry_footprint(
    key_bytes: usize,
    extensions: &[Value],
    resources: &SchemaResources,
) -> usize {
    let catalogue = resources.entries.iter().fold(0usize, |total, (id, schema)| {
        total
            .saturating_add(2 * 1024)
            .saturating_add(id.len().saturating_mul(4))
            .saturating_add(wire_schema_footprint(schema))
    });
    let registrations = extensions.iter().fold(0usize, |total, entry| {
        total.saturating_add(wire_schema_footprint(entry))
    });
    // Each compiled registration has its own index of the local catalogue,
    // even when the catalogue's schema trees are shared.
    key_bytes.saturating_add(registrations).saturating_add(
        extensions.len().saturating_mul(catalogue.saturating_add(64 * 1024)),
    )
}

fn publish_wire_registry(
    engine: &Engine,
    entry: Option<(&str, usize)>,
    registry: &Arc<WireRegistry>,
    before_steps: usize,
    ctx: &Context<'_>,
) {
    if let Some((key, bytes)) = entry.filter(|_| ctx.constraint_steps() == before_steps) {
        engine.cache_wire_registry(key, registry, bytes);
    }
}

fn execute_request_inner(
    wire_json: &str,
    capabilities: &mut dyn Capabilities,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
    retained_engine: Option<&Engine>,
    mut editor: Option<&mut dyn ModelExtensionEditor>,
    controlled: bool,
) -> Result<String, EngineError> {
    // The outer request/result envelope adds transport tags and wrapper
    // members around independently bounded catalog resources and an ordinary
    // document. Its limits must not narrow either semantic admission profile.
    let mut operation_context = if controlled { Context::ordinary().with_host_control(control) } else { Context::ordinary_construction() };
    let registry_member = (!controlled && retained_engine.is_some()).then_some("registry");
    let (mut request, registry_bytes) = operation_context.with_tagged_transport_limit(|ctx| {
        decode_with_member_bytes(wire_json, registry_member, ctx)
    })?;
    let op = field(&request, "op")
        .and_then(as_utf16)
        .and_then(|v| v.to_utf8().ok())
        .ok_or_else(|| fail("REQUEST", "Request op is required"))?;
    if op == "model/declareCoreBit128Field"
        && (!has_exact_members(
            &request,
            &[
                "op",
                "resources",
                "registry",
                "source",
                "identity",
                "scalarType",
            ],
        ) || !matches!(field(&request, "registry"), Some(Value::Array(items)) if items.is_empty())
            || !field(&request, "resources").is_some_and(|resources| {
                has_exact_members(
                    resources,
                    &[
                        "coreSchema",
                        "referenceSchema",
                        "packageSchema",
                        "constraints",
                        "domainPolicy",
                    ],
                )
            }))
    {
        return Err(fail(
            "REQUEST",
            "Closed Bit128 Field request and exact five-resource set required",
        ));
    }
    if op == "model/scalarTypesForVersion"
        && (!has_exact_members(&request, &["op", "resources", "registry", "version"])
            || !matches!(field(&request, "registry"), Some(Value::Array(_)))
            || !field(&request, "resources").is_some_and(|resources| {
                has_exact_members(
                    resources,
                    &[
                        "coreSchema",
                        "referenceSchema",
                        "packageSchema",
                        "constraints",
                        "domainPolicy",
                    ],
                )
            }))
    {
        return Err(fail(
            "REQUEST",
            "Closed scalar-types request and exact five-resource set required",
        ));
    }
    if op == "model/inspectCoreRecordMembers"
        && (!has_exact_members(
            &request,
            &["op", "resources", "registry", "source", "identity"],
        ) || !matches!(field(&request, "registry"), Some(Value::Array(items)) if items.is_empty())
            || !field(&request, "resources").is_some_and(|resources| {
                has_exact_members(
                    resources,
                    &[
                        "coreSchema",
                        "referenceSchema",
                        "packageSchema",
                        "constraints",
                        "domainPolicy",
                    ],
                )
            }))
    {
        return Err(fail(
            "REQUEST",
            "Closed record-members request and exact five-resource set required",
        ));
    }
    if (op == "model/declareCoreRecordType"
        && (!(has_exact_members(
            &request,
            &["op", "resources", "fieldAuthor", "recordAuthor"],
        ) || (has_exact_members(
            &request,
            &["op", "resources", "registry", "fieldAuthor", "recordAuthor"],
        ) && matches!(field(&request, "registry"), Some(Value::Array(items)) if items.is_empty())))
            || !field(&request, "resources").is_some_and(|resources| {
                has_exact_members(
                    resources,
                    &[
                        "coreSchema",
                        "referenceSchema",
                        "packageSchema",
                        "constraints",
                        "domainPolicy",
                    ],
                )
            })))
        || (op == "model/verifyCoreRecordTypeDeclaration"
            && (!(has_exact_members(&request, &["op", "resources", "receipt", "current"])
                || (has_exact_members(
                    &request,
                    &["op", "resources", "registry", "receipt", "current"],
                ) && matches!(field(&request, "registry"), Some(Value::Array(items)) if items.is_empty())))
                || !field(&request, "resources").is_some_and(|resources| {
                    has_exact_members(
                        resources,
                        &[
                            "coreSchema",
                            "referenceSchema",
                            "packageSchema",
                            "constraints",
                            "domainPolicy",
                        ],
                    )
                })))
    {
        return Err(fail(
            "REQUEST",
            "Closed Record Type request and exact five-resource set required",
        ));
    }
    if op == fixtures_binding::COMPARE_OPERATION {
        return fixtures_binding::execute(&request, &mut operation_context);
    }
    if read_sets_binding::OPERATIONS.contains(&op.as_str()) {
        return read_sets_binding::execute(&op, &request, &mut operation_context);
    }
    // Codegen deliberately retains operation_context through catalog
    // admission, invocation, and output encoding so the host's per-call
    // work/deadline/cancellation controls cover the complete request.
    #[cfg(feature = "codegen")]
    if let Some(operation) = op.strip_prefix("codegen/") {
        return codegen::execute(operation, &mut request, &mut operation_context);
    }
    let supplied_resources = take_field(&mut request, "resources");
    if retained_engine.is_none() && supplied_resources.is_none() {
        return Err(fail("REQUEST", "Explicit resources are required"));
    }
    if let (Some(engine), Some(resources)) = (retained_engine, supplied_resources.as_ref()) {
        if !has_exact_members(
            resources,
            &[
                "coreSchema",
                "referenceSchema",
                "packageSchema",
                "constraints",
                "domainPolicy",
            ],
        ) || !engine.matches_resource_values_with_context(
            field(resources, "coreSchema").unwrap_or(&Value::Null),
            field(resources, "referenceSchema").unwrap_or(&Value::Null),
            field(resources, "packageSchema").unwrap_or(&Value::Null),
            field(resources, "constraints").unwrap_or(&Value::Null),
            field(resources, "domainPolicy").unwrap_or(&Value::Null),
            &mut operation_context,
        )? {
            return Err(fail(
                "REQUEST",
                "Retained model resources do not match the admitted runtime",
            ));
        }
    }
    let mut resources = supplied_resources.unwrap_or_else(|| Value::Object(Vec::new()));
    let registry_value = take_field(&mut request, "registry");
    // Empty registries and keys over 2 MiB use ordinary admission on every
    // request. Admitted entries must also fit the engine's compiled budget.
    let cache_key = registry_bytes.filter(|bytes| {
        bytes.len() <= 2 * 1024 * 1024
            && matches!(&registry_value, Some(Value::Array(items)) if !items.is_empty())
    });
    let prior_work = operation_context.charged_work();
    let prior_constraint_steps = operation_context.constraint_steps();
    drop(operation_context);
    let mut operation = if controlled { Context::ordinary().with_host_control(control) } else { Context::ordinary_construction() };
    operation.carry_transport_usage(prior_work, prior_constraint_steps);
    // Only unobserved ordinary cooperative constructions may share one process
    // engine; anything controlled, observed, or differently limited rebuilds.
    let process_engine_eligible =
        operation.can_reuse_fixed_resource_profile(umf_core::Limits::ordinary());
    let mut owned_engine: Option<Arc<Engine>> = None;
    let admitted = operation.with_catalog_value_limit(|catalog| {
        let resource = |resources: &mut Value, name: &str| {
            take_field(resources, name).ok_or_else(|| {
                EngineError::new(
                    "REQUEST",
                    Utf16::from(name),
                    "Explicit resource is required",
                )
            })
        };
        if retained_engine.is_none() {
            owned_engine = Some(process_engine_cache::get_or_build(
                ResourceSet::new(
                    resource(&mut resources, "coreSchema")?,
                    resource(&mut resources, "referenceSchema")?,
                    resource(&mut resources, "packageSchema")?,
                    resource(&mut resources, "constraints")?,
                    resource(&mut resources, "domainPolicy")?,
                ),
                process_engine_eligible,
                catalog,
                |resources, catalog| Engine::new(resources, catalog),
            )?);
        }
        let engine = retained_engine
            .or(owned_engine.as_deref())
            .expect("engine selected");

        if let Some(key) = cache_key {
            if let Some(hit) = engine.cached_wire_registry(key) {
                if catalog
                    .charged_work()
                    .checked_add(hit.admission_work)
                    .is_some()
                {
                    catalog.charge_work_u64(hit.admission_work, Utf16::default())?;
                    return Ok(hit);
                }
            }
        }
        let before_work = catalog.charged_work();
        let before_steps = catalog.constraint_steps();
        let mut cache_entry = None;
        let mut native_tokens = BTreeSet::new();
        let mut registry = engine.registry(catalog)?;
        if let Some(Value::Array(extensions)) = registry_value {
            let mut schema_resources = engine.schema_resources_with_context(catalog)?;
            // Explicitly installed packages form one immutable local schema catalog.
            // Collect before compilation so forward references do not depend on
            // registration order. Artifact data never adds a remote resolver.
            for extension in &extensions {
                catalog.charge_work(1, Utf16::default())?;
                let owner = field(extension, "manifest").unwrap_or(extension);
                if let Some(schema) = field(owner, "schema") {
                    let schema = copy_json(schema, catalog)?;
                    if let Some(Value::String(id)) = field(&schema, "$id") {
                        let mut found = false;
                        for (old_id, old_schema) in &schema_resources.entries {
                            catalog.charge_work(old_id.len(), Utf16::default())?;
                            if old_id == id {
                                if old_schema != &schema {
                                    return Err(fail(
                                        "SCHEMA_RESOURCE_CONFLICT",
                                        "Conflicting explicitly installed schema identity",
                                    ));
                                }
                                found = true;
                            }
                        }
                        if !found {
                            schema_resources.entries.push((id.clone(), schema));
                        }
                    }
                }
            }
            // The fallback dynamic-anchor memo is keyed by resource address
            // and can retain the first path used to enter that resource. Keep
            // registries with such anchors on the per-call admission path.
            if let Some(key) = cache_key {
                if !extensions.iter().any(has_dynamic_anchor)
                    && !schema_resources
                        .entries
                        .iter()
                        .any(|(_, schema)| has_dynamic_anchor(schema))
                {
                    cache_entry = Some((
                        key,
                        wire_registry_footprint(key.len(), &extensions, &schema_resources),
                    ));
                }
            }
            for (index, mut extension) in extensions.into_iter().enumerate() {
                if let Some(manifest) = take_field(&mut extension, "manifest") {
                    if let Value::Object(fields) = &extension {
                        if fields.iter().any(|(key, _)| {
                            key != &Utf16::from("semantic")
                                && key != &Utf16::from("kinds")
                                && key != &Utf16::from("nativeValidator")
                        }) {
                            return Err(fail(
                                "REQUEST",
                                "Full manifest and legacy registration fields cannot be mixed",
                            ));
                        }
                    }
                    let semantic = match take_field(&mut extension, "semantic") {
                        None | Some(Value::Bool(false)) => false,
                        Some(Value::Bool(true)) => true,
                        _ => return Err(fail("REQUEST", "semantic must be a boolean")),
                    };
                    let kinds = match take_field(&mut extension, "kinds") {
                        None | Some(Value::Bool(false)) => false,
                        Some(Value::Bool(true)) => true,
                        _ => return Err(fail("REQUEST", "kinds must be a boolean")),
                    };
                    let native = match take_field(&mut extension, "nativeValidator") {
                        None => false,
                        Some(Value::String(name))
                            if name == Utf16::from("lakeview/0.2.0")
                                && field(&manifest, "id")
                                    == Some(&Value::string_utf8("umf.lakeview"))
                                && field(&manifest, "version")
                                    == Some(&Value::string_utf8("0.2.0"))
                                && !semantic =>
                        {
                            native_tokens.insert(index as u64 + 1);
                            true
                        }
                        _ => {
                            return Err(fail(
                                "NATIVE_VALIDATOR",
                                "Unknown, mismatched or conflicting explicit native validator",
                            ))
                        }
                    };
                    if kinds {
                        registry.register_kind_package(
                            &manifest,
                            (semantic || native).then_some(index as u64 + 1),
                            engine.package_schema(),
                            &schema_resources,
                            catalog,
                        )?;
                    } else {
                        registry.register(
                            &manifest,
                            (semantic || native).then_some(index as u64 + 1),
                            engine.package_schema(),
                            &schema_resources,
                            catalog,
                        )?;
                    }
                    #[cfg(test)]
                    WIRE_SCHEMA_COMPILATIONS.with(|count| count.set(count.get() + 1));
                    continue;
                }
                let id = take_field(&mut extension, "id")
                    .and_then(|v| match v {
                        Value::String(text) => Some(text),
                        _ => None,
                    })
                    .ok_or_else(|| fail("REQUEST", "Registry id must be a string"))?;
                let version = take_field(&mut extension, "version")
                    .and_then(|v| match v {
                        Value::String(text) => Some(text),
                        _ => None,
                    })
                    .ok_or_else(|| fail("REQUEST", "Registry version must be a string"))?;
                let scopes =
                    if let Some(Value::Array(scopes)) = take_field(&mut extension, "scopes") {
                        scopes
                            .into_iter()
                            .map(|scope| match scope {
                                Value::String(value) => Ok(value),
                                _ => Err(fail("REQUEST", "Registry scopes must be strings")),
                            })
                            .collect::<Result<Vec<_>, _>>()?
                    } else if let Some(Value::String(scope)) = take_field(&mut extension, "scope") {
                        vec![scope]
                    } else {
                        return Err(fail("REQUEST", "Registry scopes are required"));
                    };
                let schema = take_field(&mut extension, "schema").unwrap_or(Value::Bool(true));
                let semantic = matches!(
                    take_field(&mut extension, "semantic"),
                    Some(Value::Bool(true))
                );
                let token = semantic.then_some((index as u64) + 1);
                registry.register_extension_owned(
                    id,
                    version,
                    scopes,
                    schema,
                    semantic,
                    token,
                    engine.package_schema(),
                    &schema_resources,
                    catalog,
                )?;
                #[cfg(test)]
                WIRE_SCHEMA_COMPILATIONS.with(|count| count.set(count.get() + 1));
            }
        }
        let admitted = Arc::new(WireRegistry {
            registry,
            native_tokens,
            admission_work: catalog.charged_work() - before_work,
        });
        publish_wire_registry(engine, cache_entry, &admitted, before_steps, catalog);
        Ok::<_, EngineError>(admitted)
    })?;
    let registry = &admitted.registry;
    let engine = retained_engine
        .or(owned_engine.as_deref())
        .expect("engine selected");
    let mut native_capabilities = NativeCapabilities {
        inner: capabilities,
        tokens: &admitted.native_tokens,
        core: engine.core_version().cloned().unwrap_or(Value::Null),
    };
    let capabilities: &mut dyn Capabilities = &mut native_capabilities;

    let value = {
        match op.as_str() {
            "model/inspectCoreCardinality"
            | "model/declareCoreCardinality"
            | "model/verifyCoreCardinalityDeclaration"
            | "model/admitCoreCardinalityRequest"
            | "model/prepareCoreCardinalityVerification"
            | "model/finishCoreCardinalityVerification"
            | "model/inspectCoreKind"
            | "model/inspectCoreScalarType"
            | "model/declareCoreBit128Field"
            | "model/scalarTypesForVersion"
            | "model/inspectCoreRecordMembers"
            | "model/inspectCoreReferenceLinks"
            | "model/declareCoreKind"
            | "model/verifyCoreKindDeclaration"
            | "model/declareCoreRecordType"
            | "model/verifyCoreRecordTypeDeclaration"
            | "model/inspectCoreNullability"
            | "model/declareCoreNullability"
            | "model/verifyCoreNullabilityDeclaration"
            | "model/selectCoreElements"
            | "model/selectCoreRelationships"
            | "model/validateCoreFieldValue"
            | "model/validateCoreRecordValues"
            | "model/validateCoreDatasetValues"
            | "model/verifyCoreDatasetValues"
            | "model/validateCoreDatasetValuesCompact"
            | "model/verifyCoreDatasetValuesCompact"
            | "model/prepareCoreDatasetValuesCompactVerification"
            | "model/inspectCoreKeys"
            | "model/lookupCoreKey"
            | "model/admitCoreKeyIdentity"
            | "model/admitCoreKeyRequest"
            | "model/admitCoreKeyMemberRequest"
            | "model/prepareCoreKeyVerification"
            | "model/prepareCoreInspection"
            | "model/coreInspectionView"
            | "model/editExtension"
            | "model/declareCoreRecordMembers"
            | "model/declareCoreKey"
            | "model/verifyCoreKeyOperation"
            | "model/encodeCoreKeyTuple"
            | "model/verifyCoreKeyTuple"
            | "model/readCoreKeyTupleBytes"
            | "model/prepareCoreKeyTuples"
            | "model/encodePreparedCoreKeyTuple"
            | "model/verifyPreparedCoreKeyTuple"
            | "model/validateCsvBooleanLexical"
            | "model/verifyCsvBooleanLexical"
            | "model/prepareCsvBooleanLexicalVerification"
            | "model/finishCsvBooleanLexicalVerification"
            | "model/resolveCoreDefault"
            | "model/inspectCoreSchemaProperties"
            | "model/declareCoreSchemaProperties"
            | "model/inspectCoreFacets"
            | "model/declareCoreFacets"
            | "model/verifyCoreFacetDeclaration"
            | "model/admitCoreFacetRequest"
            | "model/prepareCoreFacetVerification"
            | "model/finishCoreFacetVerification"
            | "model/inspectCoreRelationships"
            | "model/lookupCoreRelationship"
            | "model/declareCoreRelationship"
            | "model/verifyCoreRelationshipOperation"
            | "model/admitCoreRelationshipLookupIdentity"
            | "model/admitCoreRelationshipRequest"
            | "model/prepareCoreRelationshipVerification"
            | "model/finishCoreRelationshipVerification"
            | "model/inspectSemanticTypePayload"
            | "model/inspectCoreSemanticTypes"
            | "model/getCoreSemanticTypes"
            | "model/declareCoreSemanticTypes"
            | "model/verifyCoreSemanticTypeDeclaration"
            | "model/inspectCoreEvolution"
            | "model/verifyCoreEvolution"
            | "extensions/getSemanticTypes"
            | "extensions/setSemanticTypes"
            | "model/historicalCoreFacetPatch" => model_operation(
                &op,
                &request,
                &engine,
                registry,
                capabilities,
                &mut operation,
                &mut editor,
            )?,
            "validate-extension-payload" => {
                let id = field(&request, "id")
                    .and_then(as_utf16)
                    .ok_or_else(|| fail("REQUEST", "Extension id must be a string"))?;
                let version = field(&request, "version")
                    .and_then(as_utf16)
                    .ok_or_else(|| fail("REQUEST", "Extension version must be a string"))?;
                let payload = field(&request, "payload")
                    .ok_or_else(|| fail("REQUEST", "Extension payload is required"))?;
                let entry = registry
                    .get(id, version)
                    .ok_or_else(|| fail("REQUEST", "Extension package is not registered"))?;
                let errors = entry.schema().validate(payload, &mut operation)?;
                operation.charge_work(errors.len().saturating_mul(6), Utf16::default())?;
                Value::Array(
                    errors
                        .into_iter()
                        .map(|error| {
                            object(vec![
                                ("instancePath", Value::String(error.instance_path)),
                                ("schemaPath", Value::String(error.schema_path)),
                                ("keyword", Value::string_utf8(&error.keyword)),
                                ("params", error.params),
                                ("message", Value::String(error.message)),
                            ])
                        })
                        .collect(),
                )
            }
            "lakeview-import" => umf_core::lakeview::import(
                field(&request, "source")
                    .and_then(as_utf16)
                    .ok_or_else(|| fail("REQUEST", "Source must be a string"))?,
                field(&request, "options")
                    .ok_or_else(|| fail("REQUEST", "Lakeview options are required"))?,
                engine
                    .core_version()
                    .ok_or_else(|| fail("REQUEST", "Missing current core version"))?,
                &mut operation,
            )?,
            "lakeview-export" => Value::String(umf_core::lakeview::export(
                field(&request, "document")
                    .ok_or_else(|| fail("REQUEST", "Document is required"))?,
                engine
                    .core_version()
                    .ok_or_else(|| fail("REQUEST", "Missing current core version"))?,
                &mut operation,
            )?),
            "lakeview-diagnostics" => umf_core::lakeview::diagnostics(
                field(&request, "document")
                    .ok_or_else(|| fail("REQUEST", "Document is required"))?,
                engine
                    .core_version()
                    .ok_or_else(|| fail("REQUEST", "Missing current core version"))?,
                &mut operation,
            )?,
            "list-kinds" => registry.list_kinds(&mut operation)?,
            "get-kind" => registry
                .get_kind(
                    field(&request, "reference").unwrap_or(&Value::Null),
                    &mut operation,
                )?
                .unwrap_or(Value::Null),
            "inspect-kinds" => engine.inspect_extension_kinds(
                field(&request, "document")
                    .ok_or_else(|| fail("REQUEST", "Document is required"))?,
                registry,
                capabilities,
                &mut operation,
            )?,
            "validate" => {
                let document = field(&request, "document")
                    .ok_or_else(|| fail("REQUEST", "Document is required"))?;
                validation_value(engine.validate_document(
                    document,
                    registry,
                    capabilities,
                    &mut operation,
                )?)
            }
            "read" => {
                let source = field(&request, "source")
                    .and_then(as_utf16)
                    .ok_or_else(|| fail("REQUEST", "Source must be a string"))?;
                let document = umf_core::document::read_document(
                    source.units(),
                    format_field(&request)?,
                    &engine,
                    registry,
                    capabilities,
                    &mut operation,
                )?;
                object(vec![("document", document)])
            }
            "write" => {
                let document = field(&request, "document")
                    .ok_or_else(|| fail("REQUEST", "Document is required"))?;
                let source = umf_core::document::write_document(
                    document,
                    format_field(&request)?,
                    &engine,
                    registry,
                    capabilities,
                    &mut operation,
                )?;
                object(vec![("source", Value::String(source))])
            }
            _ => return Err(fail("REQUEST", "Unknown core operation")),
        }
    };
    let mut transport = if controlled { transport_context().with_host_control(control) } else { transport_context() };
    encode(&value, &mut transport)
}

fn model_operation(
    op: &str,
    request: &Value,
    engine: &Engine,
    registry: &Registry,
    capabilities: &mut dyn Capabilities,
    ctx: &mut Context<'_>,
    editor: &mut Option<&mut dyn ModelExtensionEditor>,
) -> Result<Value, EngineError> {
    let value = |name: &str| {
        field(request, name).ok_or_else(|| fail("REQUEST", &format!("{name} is required")))
    };
    let identity = || -> Result<(Utf16, Utf16), EngineError> {
        let id = value("identity")?;
        let module = field(id, "module")
            .and_then(as_utf16)
            .cloned()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| fail("REQUEST", "identity.module must be a nonempty string"))?;
        let element = field(id, "element")
            .and_then(as_utf16)
            .cloned()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| fail("REQUEST", "identity.element must be a nonempty string"))?;
        Ok((module, element))
    };
    // The TypeScript cardinality API copies the whole identity first, then
    // validates its exact two-member shape. Keep its domain error distinct
    // from generic tagged-request admission for this operation family.
    let cardinality_identity = || -> Result<(Utf16, Utf16), EngineError> {
        let invalid = || {
            fail(
                "CORE_CARDINALITY_IDENTITY",
                "Expected explicit module and element identities",
            )
        };
        let id = field(request, "identity").ok_or_else(invalid)?;
        let Value::Object(fields) = id else {
            return Err(invalid());
        };
        if fields.len() != 2
            || fields.iter().any(|(key, _)| {
                key != &Utf16::from_utf8("module") && key != &Utf16::from_utf8("element")
            })
        {
            return Err(invalid());
        }
        let module = field(id, "module")
            .and_then(as_utf16)
            .cloned()
            .filter(|s| !s.is_empty())
            .ok_or_else(invalid)?;
        let element = field(id, "element")
            .and_then(as_utf16)
            .cloned()
            .filter(|s| !s.is_empty())
            .ok_or_else(invalid)?;
        Ok((module, element))
    };
    let result = match op {
        "model/editExtension" => {
            let module = field(request, "module")
                .and_then(as_utf16)
                .cloned()
                .ok_or_else(|| fail("REQUEST", "module must be a string"))?;
            let element = field(request, "element")
                .and_then(as_utf16)
                .cloned()
                .ok_or_else(|| fail("REQUEST", "element must be a string"))?;
            let extension = field(request, "extension")
                .and_then(as_utf16)
                .cloned()
                .ok_or_else(|| fail("REQUEST", "extension must be a string"))?;
            let updater = editor
                .as_deref_mut()
                .ok_or_else(|| fail("REQUEST", "Trusted extension updater callback is required"))?;
            umf_core::edit_extension::edit_extension_with_context(
                value("source")?,
                registry,
                &module,
                &element,
                &extension,
                engine,
                capabilities,
                ctx,
                |payload, ctx| updater.update(payload, ctx),
            )?
        }
        "model/prepareCoreInspection" => umf_core::prepared_core_inspection::prepare(
            value("source")?,
            engine,
            capabilities,
            ctx,
        )?,
        "model/coreInspectionView" => umf_core::prepared_core_inspection::view(
            value("source")?,
            value("identity")?,
            field(request, "view")
                .and_then(as_utf16)
                .ok_or_else(|| fail("REQUEST", "Inspection view is required"))?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/validateCoreFieldValue" => {
            validation_value(engine.validate_core_field_value_public(
                value("source")?,
                value("field")?,
                value("value")?,
                ctx,
            )?)
        }
        "model/validateCoreRecordValues" => umf_core::record_values::validate_core_record_values(
            engine,
            value("source")?,
            value("identity")?,
            value("values")?,
            ctx,
        )?,
        "model/validateCoreDatasetValues" => {
            umf_core::dataset_values::validate_core_dataset_values(
                value("source")?,
                value("input")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/verifyCoreDatasetValues" => umf_core::dataset_values::verify_core_dataset_values(
            value("receipt")?,
            value("current")?,
            value("expectedInput")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/validateCoreDatasetValuesCompact" => {
            umf_core::dataset_values::validate_core_dataset_values_compact(
                value("source")?,
                value("input")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/verifyCoreDatasetValuesCompact" => {
            umf_core::dataset_values::verify_core_dataset_values_compact(
                value("receipt")?,
                value("current")?,
                value("expectedInput")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/prepareCoreDatasetValuesCompactVerification" => {
            umf_core::dataset_values::prepare_core_dataset_values_compact_verification(
                value("receipt")?,
                engine,
                ctx,
            )?
        }
        "model/inspectCoreKeys" => umf_core::core_keys::inspect_core_keys(
            value("source")?,
            value("identity")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/lookupCoreKey" => umf_core::core_keys::lookup_core_key(
            value("source")?,
            value("identity")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/admitCoreKeyIdentity" => {
            umf_core::core_keys::admit_core_key_identity(value("identity")?, ctx)?
        }
        "model/admitCoreKeyRequest" => {
            umf_core::core_keys::admit_core_key_request(value("request")?, ctx)?
        }
        "model/admitCoreKeyMemberRequest" => {
            umf_core::core_keys::admit_core_key_member_request(value("request")?, ctx)?
        }
        "model/prepareCoreKeyVerification" => umf_core::core_keys::prepare_core_key_verification(
            value("receipt")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/declareCoreRecordMembers" => umf_core::core_keys::declare_core_record_members(
            value("source")?,
            value("identity")?,
            value("request")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/declareCoreKey" => umf_core::core_keys::declare_core_key(
            value("source")?,
            value("identity")?,
            value("request")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/verifyCoreKeyOperation" => umf_core::core_keys::verify_core_key_operation(
            value("receipt")?,
            value("current")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/encodeCoreKeyTuple" => {
            let profile = key_tuple_profile(field(request, "options"));
            umf_core::core_key_tuple::encode_core_key_tuple(
                value("source")?,
                value("identity")?,
                value("values")?,
                profile.as_deref(),
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/verifyCoreKeyTuple" => umf_core::core_key_tuple::verify_core_key_tuple(
            value("receipt")?,
            value("current")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/readCoreKeyTupleBytes" => {
            let bytes = umf_core::core_key_tuple::read_core_key_tuple_bytes(
                value("receipt")?,
                value("current")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?;
            if bytes.len() > ctx.limits().max_values {
                return Err(EngineError::new(
                    "LIMIT",
                    Utf16::from("/bytes"),
                    "Tuple byte result exceeds the bounded wire value limit",
                ));
            }
            ctx.charge_work(bytes.len(), Utf16::from("/bytes"))?;
            let mut values = Vec::new();
            values.try_reserve_exact(bytes.len()).map_err(|_| {
                EngineError::new(
                    "LIMIT",
                    Utf16::from("/bytes"),
                    "Tuple byte result exceeds available allocation",
                )
            })?;
            values.extend(bytes.into_iter().map(|byte| Value::Number(f64::from(byte))));
            Value::Array(values)
        }
        "model/prepareCoreKeyTuples" => {
            let prepared = umf_core::core_key_tuple::prepare_core_key_tuples(
                value("source")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?;
            prepared.into_source()
        }
        "model/encodePreparedCoreKeyTuple" => {
            let prepared = umf_core::core_key_tuple::prepare_core_key_tuples(
                value("source")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?;
            prepared.encode(
                value("identity")?,
                value("values")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/verifyPreparedCoreKeyTuple" => {
            let prepared = umf_core::core_key_tuple::prepare_core_key_tuples(
                value("source")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?;
            prepared.verify(value("receipt")?, engine, registry, capabilities, ctx)?
        }
        "model/validateCsvBooleanLexical" => {
            umf_core::csv_boolean_lexical::validate_csv_boolean_lexical(
                value("source")?,
                value("csvRequest")?,
                engine,
                ctx,
            )?
        }
        "model/verifyCsvBooleanLexical" => {
            umf_core::csv_boolean_lexical::verify_csv_boolean_lexical(
                value("receipt")?,
                value("source")?,
                value("csvRequest")?,
                engine,
                ctx,
            )?
        }
        "model/prepareCsvBooleanLexicalVerification" => {
            umf_core::csv_boolean_lexical::prepare_csv_boolean_lexical_verification(
                value("receipt")?,
                engine,
                ctx,
            )?
        }
        "model/finishCsvBooleanLexicalVerification" => {
            umf_core::csv_boolean_lexical::finish_csv_boolean_lexical_verification(
                value("preparedReceipt")?,
                value("source")?,
                value("csvRequest")?,
                engine,
                ctx,
            )?
        }
        "model/resolveCoreDefault" => engine.resolve_core_default_public(
            value("source")?,
            value("field")?,
            value("state")?,
            ctx,
        )?,
        "model/inspectCoreSchemaProperties" => {
            umf_core::schema_properties::inspect_core_schema_properties(
                value("source")?,
                value("identity")?,
                engine,
                ctx,
            )?
        }
        "model/declareCoreSchemaProperties" => {
            umf_core::schema_properties::declare_core_schema_properties(
                value("source")?,
                value("identity")?,
                value("patch")?,
                engine,
                ctx,
            )?
        }
        "model/declareCoreBit128Field" => umf_core::core_bit128_field::declare_core_bit128_field(
            value("source")?,
            value("identity")?,
            value("scalarType")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/inspectCoreFacets" => umf_core::facets::inspect_core_facets(
            value("source")?,
            value("identity")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/declareCoreFacets" => umf_core::facets::declare_core_facets(
            value("source")?,
            value("identity")?,
            value("request")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/verifyCoreFacetDeclaration" => umf_core::facets::verify_core_facet_declaration(
            value("receipt")?,
            value("current")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/admitCoreFacetRequest" => {
            umf_core::facets::admit_core_facet_request(value("request")?, engine, ctx)?
        }
        "model/prepareCoreFacetVerification" => umf_core::facets::prepare_core_facet_verification(
            value("receipt")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/finishCoreFacetVerification" => umf_core::facets::finish_core_facet_verification(
            value("prepared")?,
            value("current")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/inspectCoreRelationships" => {
            umf_core::core_relationships::inspect_core_relationships(
                value("source")?,
                value("identity")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/lookupCoreRelationship" => umf_core::core_relationships::lookup_core_relationship(
            value("source")?,
            value("identity")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/declareCoreRelationship" => umf_core::core_relationships::declare_core_relationship(
            value("source")?,
            value("identity")?,
            value("request")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/verifyCoreRelationshipOperation" => {
            umf_core::core_relationships::verify_core_relationship_operation(
                value("receipt")?,
                value("current")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/admitCoreRelationshipLookupIdentity" => {
            umf_core::core_relationships::admit_core_relationship_lookup_identity(
                value("identity")?,
                engine,
                ctx,
            )?
        }
        "model/admitCoreRelationshipRequest" => {
            umf_core::core_relationships::admit_core_relationship_request(
                value("request")?,
                engine,
                ctx,
            )?
        }
        "model/prepareCoreRelationshipVerification" => {
            umf_core::core_relationships::prepare_core_relationship_verification(
                value("receipt")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/finishCoreRelationshipVerification" => {
            umf_core::core_relationships::finish_core_relationship_verification(
                value("prepared")?,
                value("current")?,
                ctx,
            )?
        }
        "model/historicalCoreFacetPatch" => {
            umf_core::facets::historical_core_facet_patch(value("input")?, engine, ctx)?
        }
        "model/inspectSemanticTypePayload" => {
            let payload = value("payload")?;
            let path =
                as_utf16(value("path")?).ok_or_else(|| fail("REQUEST", "path must be a string"))?;
            let diagnostics = umf_core::semantic_type_accessors::inspect_semantic_type_payload(
                payload, path, ctx,
            )?;
            ctx.charge_work(diagnostics.len().saturating_mul(8), Utf16::default())?;
            Value::Array(diagnostics.into_iter().map(diagnostic_value).collect())
        }
        "model/inspectCoreSemanticTypes" => {
            umf_core::core_semantic_types::inspect_core_semantic_types(
                value("source")?,
                value("identity")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/getCoreSemanticTypes" => umf_core::core_semantic_types::get_core_semantic_types(
            value("source")?,
            value("identity")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?
        .unwrap_or_else(|| object(vec![("$umf", Value::string_utf8("undefined"))])),
        "model/declareCoreSemanticTypes" => {
            let types = field(request, "types")
                .ok_or_else(|| fail("NON_JSON", "Value is not JSON-compatible"))?;
            umf_core::core_semantic_types::declare_core_semantic_types(
                value("source")?,
                value("identity")?,
                types,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/verifyCoreSemanticTypeDeclaration" => {
            umf_core::core_semantic_types::verify_core_semantic_type_declaration(
                value("receipt")?,
                value("current")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/inspectCoreEvolution" => umf_core::core_evolution::inspect_core_evolution(
            engine,
            value("before")?,
            value("after")?,
            value("policy")?,
            ctx,
        )?,
        "model/verifyCoreEvolution" => umf_core::core_evolution::verify_core_evolution(
            value("receipt")?,
            value("before")?,
            value("after")?,
            value("policy")?,
            engine,
            ctx,
        )?,
        "extensions/getSemanticTypes" => {
            // The TS extension accessor does no runtime type guard on these
            // identity arguments: non-strings simply fail strict ID matching
            // after profile/document validation. Valid documents cannot have
            // an empty module/element id, so empty units preserve that result.
            let module = field(request, "module")
                .and_then(as_utf16)
                .cloned()
                .unwrap_or_default();
            let element = field(request, "element")
                .and_then(as_utf16)
                .cloned()
                .unwrap_or_default();
            umf_core::semantic_type_accessors::get_semantic_types_units(
                value("document")?,
                &module,
                &element,
                engine,
                ctx,
            )?
        }
        "extensions/setSemanticTypes" => {
            let module = field(request, "module")
                .and_then(as_utf16)
                .cloned()
                .unwrap_or_default();
            let element = field(request, "element")
                .and_then(as_utf16)
                .cloned()
                .unwrap_or_default();
            umf_core::semantic_type_accessors::set_semantic_types_units_optional(
                value("document")?,
                &module,
                &element,
                field(request, "annotation"),
                engine,
                ctx,
            )?
        }
        "model/selectCoreElements" => umf_core::selection::select_core_elements(
            value("source")?,
            value("query")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/selectCoreRelationships" => {
            umf_core::core_relationship_selection::select_core_relationships(
                value("source")?,
                value("query")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/inspectCoreCardinality" => {
            let (module, element) = cardinality_identity()?;
            umf_core::cardinality::inspect_core_cardinality(
                value("source")?,
                &umf_core::cardinality::Identity { module, element },
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/declareCoreCardinality" => {
            let (module, element) = cardinality_identity()?;
            umf_core::cardinality::declare_core_cardinality(
                value("source")?,
                &umf_core::cardinality::Identity { module, element },
                value("request")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/verifyCoreCardinalityDeclaration" => {
            umf_core::cardinality::verify_core_cardinality_declaration(
                value("receipt")?,
                value("current")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/admitCoreCardinalityRequest" => {
            umf_core::cardinality::admit_core_cardinality_request(value("request")?, ctx)?
        }
        "model/prepareCoreCardinalityVerification" => {
            umf_core::cardinality::prepare_core_cardinality_verification(
                value("receipt")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/finishCoreCardinalityVerification" => {
            umf_core::cardinality::finish_core_cardinality_verification(
                value("prepared")?,
                value("current")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/inspectCoreKind" => {
            let (module, element) = identity()?;
            umf_core::core_kind::inspect_core_kind(
                value("source")?,
                &umf_core::core_kind::Identity { module, element },
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/inspectCoreScalarType" => {
            umf_core::scalar_type_inspection::inspect_core_scalar_type(
                value("source")?,
                value("identity")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/scalarTypesForVersion" => {
            let version = as_utf16(value("version")?)
                .ok_or_else(|| fail("REQUEST", "version must be a string"))?;
            Value::Array(
                umf_core::scalar_type_inspection::scalar_types_for_version(version)
                    .into_iter()
                    .map(Value::String)
                    .collect(),
            )
        }
        "model/inspectCoreRecordMembers" => {
            umf_core::record_members_inspection::inspect_core_record_members(
                value("source")?,
                value("identity")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/inspectCoreReferenceLinks" => {
            umf_core::reference_links_inspection::inspect_core_reference_links(
                value("source")?,
                value("identity")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/declareCoreKind" => {
            let (module, element) = identity()?;
            let kind = as_utf16(value("kind")?)
                .and_then(|x| x.to_utf8().ok())
                .ok_or_else(|| fail("REQUEST", "kind must be a string"))?;
            umf_core::core_kind::declare_core_kind(
                value("source")?,
                &umf_core::core_kind::Identity { module, element },
                &kind,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/verifyCoreKindDeclaration" => umf_core::core_kind::verify_core_kind_declaration(
            value("receipt")?,
            value("current")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/declareCoreRecordType" => umf_core::core_record_type::declare_core_record_type(
            value("fieldAuthor")?,
            value("recordAuthor")?,
            engine,
            registry,
            capabilities,
            ctx,
        )?,
        "model/verifyCoreRecordTypeDeclaration" => {
            umf_core::core_record_type::verify_core_record_type_declaration(
                value("receipt")?,
                value("current")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/inspectCoreNullability" => {
            let (module, element) = identity()?;
            umf_core::nullability::inspect_core_nullability(
                value("source")?,
                &umf_core::nullability::Identity { module, element },
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/declareCoreNullability" => {
            let (module, element) = identity()?;
            let nullability = as_utf16(value("nullability")?)
                .and_then(|x| x.to_utf8().ok())
                .ok_or_else(|| fail("REQUEST", "nullability must be a string"))?;
            umf_core::nullability::declare_core_nullability(
                value("source")?,
                &umf_core::nullability::Identity { module, element },
                &nullability,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        "model/verifyCoreNullabilityDeclaration" => {
            umf_core::nullability::verify_core_nullability_declaration(
                value("receipt")?,
                value("current")?,
                engine,
                registry,
                capabilities,
                ctx,
            )?
        }
        _ => return Err(fail("REQUEST", "Unknown core model operation")),
    };
    Ok(result)
}

fn key_tuple_profile(options: Option<&Value>) -> Option<String> {
    options.map(|options| match options {
        Value::Object(fields) if fields.len() == 1 && fields[0].0 == Utf16::from("profile") => {
            as_utf16(&fields[0].1)
                .and_then(|text| text.to_utf8().ok())
                .unwrap_or_else(|| "<invalid-profile>".to_owned())
        }
        _ => "<invalid-profile>".to_owned(),
    })
}

// Exact UTF-16 equality with a valid UTF-8 search name, without allocating
// temporary lookup text. Malformed surrogate keys cannot match a valid name.
fn field_name_equals(key: &Utf16, name: &str) -> bool {
    if name.is_ascii() {
        key.units().len() == name.len()
            && key.units().iter().zip(name.as_bytes()).all(|(unit, byte)| *unit == u16::from(*byte))
    } else {
        key.units().iter().copied().eq(name.encode_utf16())
    }
}
fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    match value {
        Value::Object(members) => members
            .iter()
            .find(|(k, _)| field_name_equals(k, name))
            .map(|(_, value)| value),
        _ => None,
    }
}
fn has_exact_members(value: &Value, expected: &[&str]) -> bool {
    let Value::Object(members) = value else {
        return false;
    };
    members.len() == expected.len()
        && expected
            .iter()
            .all(|name| members.iter().any(|(key, _)| field_name_equals(key, name)))
}
fn as_utf16(value: &Value) -> Option<&Utf16> {
    match value {
        Value::String(s) => Some(s),
        _ => None,
    }
}
fn take_field(value: &mut Value, name: &str) -> Option<Value> {
    let Value::Object(fields) = value else {
        return None;
    };
    fields
        .iter()
        .position(|(candidate, _)| field_name_equals(candidate, name))
        .map(|index| fields.remove(index).1)
}
fn format_field(value: &Value) -> Result<Format, EngineError> {
    match field(value, "format")
        .and_then(as_utf16)
        .and_then(|s| s.to_utf8().ok())
        .as_deref()
    {
        Some("json") => Ok(Format::Json),
        Some("yaml") => Ok(Format::Yaml),
        _ => Err(fail("REQUEST", "Format must be json or yaml")),
    }
}
fn object(fields: Vec<(&str, Value)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(key, value)| (Utf16::from(key), value))
            .collect(),
    )
}

fn validation_value(validation: umf_core::Validation) -> Value {
    Value::Object(vec![
        (Utf16::from("valid"), Value::Bool(validation.valid)),
        (Utf16::from("complete"), Value::Bool(validation.complete)),
        (
            Utf16::from("diagnostics"),
            Value::Array(
                validation
                    .diagnostics
                    .into_iter()
                    .map(|item| diagnostic_value(item))
                    .collect(),
            ),
        ),
    ])
}
#[cfg(feature = "embedded-adapters")]
fn iceberg_validation_value(validation: umf_core::Validation) -> Value {
    Value::Object(vec![
        (Utf16::from("valid"), Value::Bool(validation.valid)),
        (Utf16::from("complete"), Value::Bool(validation.complete)),
        (
            Utf16::from("diagnostics"),
            Value::Array(
                validation
                    .diagnostics
                    .into_iter()
                    .map(iceberg_diagnostic_value)
                    .collect(),
            ),
        ),
    ])
}
#[cfg(feature = "embedded-adapters")]
fn iceberg_diagnostic_value(item: Diagnostic) -> Value {
    // The predecessor writes its initial context warning with severity before
    // message; other Iceberg diagnostics are created by `add` as message then
    // severity. Preserve that per-diagnostic source order without affecting
    // generic diagnostics or unrelated adapters.
    if item.code != Utf16::from("ICEBERG_CONTEXT_UNVERIFIED") {
        return diagnostic_value(item);
    }
    Value::Object(vec![
        (Utf16::from("code"), Value::String(item.code)),
        (Utf16::from("path"), Value::String(item.path)),
        (
            Utf16::from("severity"),
            Value::string_utf8(if item.severity == Severity::Warning {
                "warning"
            } else {
                "error"
            }),
        ),
        (Utf16::from("message"), Value::String(item.message)),
    ])
}
fn diagnostic_value(item: Diagnostic) -> Value {
    Value::Object(vec![
        (Utf16::from("code"), Value::String(item.code)),
        (Utf16::from("path"), Value::String(item.path)),
        (Utf16::from("message"), Value::String(item.message)),
        (
            Utf16::from("severity"),
            Value::string_utf8(if item.severity == Severity::Warning {
                "warning"
            } else {
                "error"
            }),
        ),
    ])
}

fn fail(code: &str, message: impl Into<String>) -> EngineError {
    EngineError::new(code, Utf16::default(), message.into())
}

/// Bound transport allocation and charge its token work before serde builds the tree.
/// The scanner deliberately accepts no syntax; serde remains the parser authority.
#[cfg(test)]
mod tests {
    #[test]
    fn wire_lookup_preserves_exact_unicode_and_first_duplicate() {
        use super::*;
        let names = ["", "id", "é", "e\u{301}", "𝄞", "\u{fffd}", "a\0b"];
        let mut keys: Vec<Utf16> = names.iter().map(|name| Utf16::from(*name)).collect();
        keys.extend([Utf16::new(vec![0xd800]), Utf16::new(vec![0xdc00])]);
        for key in keys {
            for name in names { assert_eq!(field_name_equals(&key, name), key == Utf16::from(name)); }
        }
        let mut value = Value::Object(vec![(Utf16::from("é"), Value::Bool(true)), (Utf16::from("é"), Value::Bool(false))]);
        assert_eq!(field(&value, "é"), Some(&Value::Bool(true)));
        assert_eq!(take_field(&mut value, "é"), Some(Value::Bool(true)));
        assert_eq!(field(&value, "é"), Some(&Value::Bool(false)));
    }
    use super::*;

    #[test]
    fn opt_in_native_yaml_matches_frozen_typescript_12_trees_and_error_codes() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/rust-core/fixtures/r8-native-yaml/predecessor.json"
        ))
        .unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let id = case["id"].as_str().unwrap();
            if case.get("options").is_some() {
                // YAML 1.1 and custom profile options are recorded by the
                // predecessor packet but not admitted by this 1.2 operation.
                continue;
            }
            let source = case["source"].as_str().unwrap();
            let request = comparison_request(vec![
                ("profile", Value::string_utf8("umf-r5-json-schema/0.1.0")),
                ("op", Value::string_utf8("parseNativeYaml")),
                ("source", Value::String(Utf16::from(source))),
            ]);
            let envelope: serde_json::Value =
                serde_json::from_str(&execute_json_schema_wire(&request)).unwrap();
            match case["outcome"].as_str().unwrap() {
                "return" => {
                    assert_eq!(envelope["status"], "ok", "case {id}: {envelope}");
                    let wire = envelope["wire"].as_str().unwrap();
                    let result = decode(wire, &mut Context::ordinary()).unwrap();
                    let json = umf_core::serialization::stringify_compact(&result)
                        .unwrap()
                        .to_utf8()
                        .unwrap();
                    assert_eq!(
                        serde_json::from_str::<serde_json::Value>(&json).unwrap(),
                        case["tree"],
                        "case {id}"
                    );
                }
                "throw" => {
                    assert_eq!(envelope["status"], "error", "case {id}: {envelope}");
                    assert_eq!(envelope["code"], case["code"], "case {id}: {envelope}");
                    let expected: Vec<u16> =
                        case["message"].as_str().unwrap().encode_utf16().collect();
                    assert_eq!(
                        envelope["messageUnits"],
                        serde_json::json!(expected),
                        "case {id}: {envelope}"
                    );
                }
                other => panic!("unknown predecessor outcome {other}"),
            }
        }
    }

    #[test]
    fn opt_in_native_yaml_matches_frozen_alias_edge_diagnostics() {
        let cases = [
            (
                "x: *missing",
                "NATIVE_YAML_NODE",
                "Aliases and non-JSON YAML nodes are unsupported",
            ),
            (
                "x: !!str *missing",
                "NATIVE_YAML_SYNTAX",
                "An alias node must not specify any properties at line 1, column 10:\n\nx: !!str *missing\n         ^^^^^^^^\n",
            ),
        ];
        for (source, expected_code, expected_message) in cases {
            let request = comparison_request(vec![
                ("profile", Value::string_utf8("umf-r5-json-schema/0.1.0")),
                ("op", Value::string_utf8("parseNativeYaml")),
                ("source", Value::String(Utf16::from(source))),
            ]);
            let envelope: serde_json::Value =
                serde_json::from_str(&execute_json_schema_wire(&request)).unwrap();
            assert_eq!(envelope["status"], "error", "source {source:?}: {envelope}");
            assert_eq!(
                envelope["code"], expected_code,
                "source {source:?}: {envelope}"
            );
            let expected: Vec<u16> = expected_message.encode_utf16().collect();
            assert_eq!(
                envelope["messageUnits"],
                serde_json::json!(expected),
                "source {source:?}: {envelope}"
            );
        }
    }

    #[test]
    fn opt_in_native_yaml_matches_frozen_option_profiles_and_precedence() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/rust-core/fixtures/r8-native-yaml/options-predecessor.json"
        ))
        .unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let id = case["id"].as_str().unwrap();
            let mut fields = vec![
                ("profile", Value::string_utf8("umf-r5-json-schema/0.1.0")),
                ("op", Value::string_utf8("parseNativeYaml")),
                (
                    "source",
                    Value::String(Utf16::from(case["source"].as_str().unwrap())),
                ),
            ];
            for (key, value) in case["options"].as_object().unwrap() {
                let wire_value = match value {
                    serde_json::Value::String(text) => Value::string_utf8(text),
                    serde_json::Value::Null => Value::Null,
                    serde_json::Value::Number(number) => Value::Number(number.as_f64().unwrap()),
                    other => panic!("unsupported frozen option value: {other}"),
                };
                fields.push((key, wire_value));
            }
            let request = comparison_request(fields);
            let envelope: serde_json::Value =
                serde_json::from_str(&execute_json_schema_wire(&request)).unwrap();
            match case["outcome"].as_str().unwrap() {
                "return" => {
                    assert_eq!(envelope["status"], "ok", "case {id}: {envelope}");
                    let result =
                        decode(envelope["wire"].as_str().unwrap(), &mut Context::ordinary())
                            .unwrap();
                    let json = umf_core::serialization::stringify_compact(&result)
                        .unwrap()
                        .to_utf8()
                        .unwrap();
                    assert_eq!(
                        serde_json::from_str::<serde_json::Value>(&json).unwrap(),
                        case["tree"],
                        "case {id}"
                    );
                }
                "throw" => {
                    assert_eq!(envelope["status"], "error", "case {id}: {envelope}");
                    assert_eq!(envelope["code"], case["code"], "case {id}: {envelope}");
                    let expected: Vec<u16> =
                        case["message"].as_str().unwrap().encode_utf16().collect();
                    assert_eq!(
                        envelope["messageUnits"],
                        serde_json::json!(expected),
                        "case {id}: {envelope}"
                    );
                }
                other => panic!("unknown predecessor outcome {other}"),
            }
        }
    }

    fn comparison_request(fields: Vec<(&str, Value)>) -> String {
        let request = Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (Utf16::from(key), value))
                .collect(),
        );
        encode(&request, &mut Context::ordinary()).unwrap()
    }

    fn numeric_request(fields: Vec<(&str, Value)>) -> String {
        let request = Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| (Utf16::from(key), value))
                .collect(),
        );
        encode(&request, &mut Context::ordinary()).unwrap()
    }

    #[test]
    fn javascript_numeric_direct_wire_rejects_forged_stage_payload() {
        let request = numeric_request(vec![
            (
                "profile",
                Value::string_utf8("umf.javascript-numeric/1.0.0"),
            ),
            ("op", Value::string_utf8("validateJavascriptNumericContext")),
            ("literal", numeric_carrier("decimalToken", "1.2300e+2")),
            ("result", Value::String(Utf16::from("forged"))),
        ]);
        let envelope: serde_json::Value =
            serde_json::from_str(&execute_javascript_numeric_wire(&request)).unwrap();
        assert_eq!(envelope["status"], "error");
        assert_eq!(envelope["code"], "REQUEST");
    }

    #[test]
    fn document_comparison_is_resource_free_and_preserves_ordered_wire_values() {
        let before = Value::Object(vec![
            (Utf16::from("z"), Value::Number(1.)),
            (Utf16::from("__proto__"), Value::string_utf8("old")),
        ]);
        let after = Value::Object(vec![
            (Utf16::from("z"), Value::Number(2.)),
            (Utf16::from("__proto__"), Value::string_utf8("new")),
        ]);
        let request = comparison_request(vec![
            ("profile", Value::string_utf8(DOCUMENT_COMPARISON_PROFILE)),
            ("before", before),
            ("after", after),
        ]);
        let envelope: serde_json::Value =
            serde_json::from_str(&execute_document_comparison_wire(&request)).unwrap();
        assert_eq!(envelope["status"], "ok");
        let result: Value =
            decode(envelope["wire"].as_str().unwrap(), &mut Context::ordinary()).unwrap();
        let expected = Value::Array(vec![
            Value::Object(vec![
                (Utf16::from("path"), Value::string_utf8("/z")),
                (Utf16::from("status"), Value::string_utf8("changed")),
                (Utf16::from("before"), Value::Number(1.)),
                (Utf16::from("after"), Value::Number(2.)),
            ]),
            Value::Object(vec![
                (Utf16::from("path"), Value::string_utf8("/__proto__")),
                (Utf16::from("status"), Value::string_utf8("changed")),
                (Utf16::from("before"), Value::string_utf8("old")),
                (Utf16::from("after"), Value::string_utf8("new")),
            ]),
        ]);
        assert_eq!(result, expected);
    }

    #[test]
    fn document_comparison_freezes_profile_and_required_field_failure_order() {
        let wrong = comparison_request(vec![("profile", Value::string_utf8("wrong"))]);
        let envelope: serde_json::Value =
            serde_json::from_str(&execute_document_comparison_wire(&wrong)).unwrap();
        assert_eq!(envelope["code"], "REQUEST");
        assert_eq!(
            envelope["messageUnits"],
            serde_json::json!("umf.schema-comparison/1 profile is required"
                .encode_utf16()
                .collect::<Vec<_>>())
        );

        let profile = Value::string_utf8(DOCUMENT_COMPARISON_PROFILE);
        let missing_both = comparison_request(vec![("profile", profile.clone())]);
        let envelope: serde_json::Value =
            serde_json::from_str(&execute_document_comparison_wire(&missing_both)).unwrap();
        assert_eq!(
            envelope["messageUnits"],
            serde_json::json!("Before value is required"
                .encode_utf16()
                .collect::<Vec<_>>())
        );
        let missing_after = comparison_request(vec![("profile", profile), ("before", Value::Null)]);
        let envelope: serde_json::Value =
            serde_json::from_str(&execute_document_comparison_wire(&missing_after)).unwrap();
        assert_eq!(
            envelope["messageUnits"],
            serde_json::json!("After value is required".encode_utf16().collect::<Vec<_>>())
        );
    }

    #[test]
    fn document_comparison_obeys_host_work_control() {
        let request = comparison_request(vec![
            ("profile", Value::string_utf8(DOCUMENT_COMPARISON_PROFILE)),
            ("before", Value::Null),
            ("after", Value::Bool(true)),
        ]);
        let mut calls = 0usize;
        let mut control = |amount| {
            calls += amount;
            if calls > 2 {
                Err(EngineError::new(
                    "TEST_BUDGET",
                    Utf16::default(),
                    "work refused",
                ))
            } else {
                Ok(())
            }
        };
        let envelope: serde_json::Value = serde_json::from_str(
            &execute_document_comparison_wire_with_control(&request, &mut control),
        )
        .unwrap();
        assert_eq!(envelope["status"], "error");
        assert_eq!(envelope["code"], "TEST_BUDGET");
    }

    struct BaselineCapabilities {
        enabled: bool,
    }

    impl umf_core::Capabilities for BaselineCapabilities {
        fn validate_extension(
            &mut self,
            token: u64,
            payload: &Value,
            context: &umf_core::SemanticContext,
        ) -> Result<Vec<umf_core::Diagnostic>, Utf16> {
            if !self.enabled || token == 0 {
                return Err(Utf16::from(
                    "No native callback capability is registered for this token",
                ));
            }
            let id = field(&context.document, "id")
                .and_then(as_utf16)
                .and_then(|value| value.to_utf8().ok())
                .unwrap_or_default();
            let kind = field(payload, "kind")
                .and_then(as_utf16)
                .and_then(|value| value.to_utf8().ok())
                .unwrap_or_default();
            let mut message = id.encode_utf16().collect::<Vec<_>>();
            message.push(b':' as u16);
            message.extend(context.scope.encode_utf16());
            message.push(b':' as u16);
            message.extend(kind.encode_utf16());
            Ok(vec![umf_core::Diagnostic {
                code: Utf16::from("BASELINE_CALLBACK"),
                path: context.path.clone(),
                python_source_path: false,
                message: Utf16::new(message),
                severity: umf_core::Severity::Warning,
                python_text_origin: None,
            }])
        }
    }

    fn parse_wire_source(source: &str, ctx: &mut Context<'_>) -> Value {
        umf_core::serialization::read_json_value(
            &source.encode_utf16().collect::<Vec<_>>(),
            umf_core::serialization::Format::Json,
            ctx,
        )
        .unwrap()
    }

    fn sorted_object_members(value: &Value) -> Value {
        match value {
            Value::Array(items) => Value::Array(items.iter().map(sorted_object_members).collect()),
            Value::Object(members) => {
                let mut members = members
                    .iter()
                    .map(|(key, value)| (key.clone(), sorted_object_members(value)))
                    .collect::<Vec<_>>();
                members.sort_by(|(left, _), (right, _)| left.cmp(right));
                Value::Object(members)
            }
            other => other.clone(),
        }
    }

    #[test]
    fn buffered_result_envelopes_match_original_bytes() {
        for wire in [String::new(), "\"\\\n\r\t\0雪😀".repeat(10_000)] {
            let expected=serde_json::json!({"profile":"umf.core-wire/1","status":"ok","wire":wire.clone()}).to_string();
            assert_eq!(result_envelope(Ok(wire)),expected);
        }
        let path=Utf16::new(vec![47,0xd800,0x7e,0x96ea]);
        let message=Utf16::new(vec![0,10,0xdc00,0x22]);
        let expected=serde_json::json!({"profile":"umf.core-wire/1","status":"error","code":"CANCELLED","pathUnits":path.units(),"messageUnits":message.units()}).to_string();
        assert_eq!(result_envelope(Err(EngineError::new("CANCELLED",path,message))),expected);
    }

    #[test]
    fn retained_engine_dispatch_rejects_resource_substitution() {
        let mut catalog = Context::catalog();
        let resources = object(vec![
            (
                "coreSchema",
                parse_wire_source(include_str!("../../../spec/core/schema.json"), &mut catalog),
            ),
            (
                "referenceSchema",
                parse_wire_source(
                    include_str!("../../../spec/core/semantic-type-reference.schema.json"),
                    &mut catalog,
                ),
            ),
            (
                "packageSchema",
                parse_wire_source(
                    include_str!("../../../spec/core/extension-package.schema.json"),
                    &mut catalog,
                ),
            ),
            (
                "constraints",
                parse_wire_source(
                    include_str!("../../../spec/metamodel/generated/core-constraints.json"),
                    &mut catalog,
                ),
            ),
            (
                "domainPolicy",
                parse_wire_source(
                    include_str!("../../../spec/metamodel/generated/domain-policy.json"),
                    &mut catalog,
                ),
            ),
        ]);
        let mut admitted = resources.clone();
        let engine = catalog
            .with_catalog_value_limit(|ctx| {
                Engine::new(
                    ResourceSet::new(
                        take_field(&mut admitted, "coreSchema").unwrap(),
                        take_field(&mut admitted, "referenceSchema").unwrap(),
                        take_field(&mut admitted, "packageSchema").unwrap(),
                        take_field(&mut admitted, "constraints").unwrap(),
                        take_field(&mut admitted, "domainPolicy").unwrap(),
                    ),
                    ctx,
                )
            })
            .unwrap();
        let mut substituted = resources;
        if let Value::Object(members) = &mut substituted {
            members
                .iter_mut()
                .find(|(key, _)| key == &Utf16::from("coreSchema"))
                .unwrap()
                .1 = Value::Bool(false);
        }
        let request = comparison_request(vec![
            ("op", Value::String(Utf16::from("model/inspectCoreKind"))),
            ("resources", substituted),
            ("registry", Value::Array(vec![])),
            ("source", object(vec![("modules", Value::Array(vec![]))])),
            (
                "identity",
                object(vec![
                    ("module", Value::String(Utf16::from("m"))),
                    ("element", Value::String(Utf16::from("e"))),
                ]),
            ),
        ]);
        let mut capabilities = NumericNoCapabilities;
        let response = execute_request_with_engine_and_control(
            &request,
            ResourceProfile::Cooperative,
            &mut capabilities,
            &mut |_| Ok(()),
            Some(&engine),
        );
        assert_eq!(response, execute_request_with_engine(
            &request, ResourceProfile::Cooperative, &mut NumericNoCapabilities, Some(&engine),
        ));
        let envelope: serde_json::Value = serde_json::from_str(&response).unwrap();
        assert_eq!(envelope["status"], "error");
        assert_eq!(envelope["code"], "REQUEST");
    }

    #[test]
    fn retained_engine_dispatch_accepts_bound_requests_without_a_resource_witness() {
        let mut catalog = Context::catalog();
        let resources = object(vec![
            (
                "coreSchema",
                parse_wire_source(include_str!("../../../spec/core/schema.json"), &mut catalog),
            ),
            (
                "referenceSchema",
                parse_wire_source(
                    include_str!("../../../spec/core/semantic-type-reference.schema.json"),
                    &mut catalog,
                ),
            ),
            (
                "packageSchema",
                parse_wire_source(
                    include_str!("../../../spec/core/extension-package.schema.json"),
                    &mut catalog,
                ),
            ),
            (
                "constraints",
                parse_wire_source(
                    include_str!("../../../spec/metamodel/generated/core-constraints.json"),
                    &mut catalog,
                ),
            ),
            (
                "domainPolicy",
                parse_wire_source(
                    include_str!("../../../spec/metamodel/generated/domain-policy.json"),
                    &mut catalog,
                ),
            ),
        ]);
        let mut admitted = resources.clone();
        let engine = catalog
            .with_catalog_value_limit(|ctx| {
                Engine::new(
                    ResourceSet::new(
                        take_field(&mut admitted, "coreSchema").unwrap(),
                        take_field(&mut admitted, "referenceSchema").unwrap(),
                        take_field(&mut admitted, "packageSchema").unwrap(),
                        take_field(&mut admitted, "constraints").unwrap(),
                        take_field(&mut admitted, "domainPolicy").unwrap(),
                    ),
                    ctx,
                )
            })
            .unwrap();
        let request = comparison_request(vec![
            ("op", Value::String(Utf16::from("model/inspectCoreKind"))),
            ("registry", Value::Array(vec![])),
            ("source", object(vec![("modules", Value::Array(vec![]))])),
            (
                "identity",
                object(vec![
                    ("module", Value::String(Utf16::from("m"))),
                    ("element", Value::String(Utf16::from("e"))),
                ]),
            ),
        ]);
        let mut capabilities = NumericNoCapabilities;
        let response = execute_request_with_engine_and_control(
            &request,
            ResourceProfile::Cooperative,
            &mut capabilities,
            &mut |_| Ok(()),
            Some(&engine),
        );
        assert_eq!(response, execute_request_with_engine(
            &request, ResourceProfile::Cooperative, &mut NumericNoCapabilities, Some(&engine),
        ));
        let envelope: serde_json::Value = serde_json::from_str(&response).unwrap();
        assert_ne!(
            envelope["code"], "REQUEST",
            "bound runtime should not require a repeated resource witness"
        );

        let witnessed_request = comparison_request(vec![
            ("op", Value::String(Utf16::from("model/inspectCoreKind"))),
            ("resources", resources),
            ("registry", Value::Array(vec![])),
            ("source", object(vec![("modules", Value::Array(vec![]))])),
            (
                "identity",
                object(vec![
                    ("module", Value::String(Utf16::from("m"))),
                    ("element", Value::String(Utf16::from("e"))),
                ]),
            ),
        ]);
        let mut charged = 0usize;
        let mut meter = |amount| {
            charged = charged.saturating_add(amount);
            Ok(())
        };
        let mut capabilities = NumericNoCapabilities;
        let _ = execute_request_with_engine_and_control(
            &witnessed_request,
            ResourceProfile::Cooperative,
            &mut capabilities,
            &mut meter,
            Some(&engine),
        );
        let default = execute_request_with_engine(&witnessed_request, ResourceProfile::Cooperative, &mut NumericNoCapabilities, Some(&engine));
        let controlled = execute_request_with_engine_and_control(&witnessed_request, ResourceProfile::Cooperative, &mut NumericNoCapabilities, &mut |_|Ok(()), Some(&engine));
        assert_eq!(default, controlled);
        let threshold = charged.saturating_sub(1);
        let mut charged_again = 0usize;
        let mut refusing_meter = |amount| {
            charged_again = charged_again.saturating_add(amount);
            if charged_again > threshold {
                Err(EngineError::new(
                    "TEST_BUDGET",
                    Utf16::default(),
                    "combined work budget exceeded",
                ))
            } else {
                Ok(())
            }
        };
        let mut capabilities = NumericNoCapabilities;
        let response = execute_request_with_engine_and_control(
            &witnessed_request,
            ResourceProfile::Cooperative,
            &mut capabilities,
            &mut refusing_meter,
            Some(&engine),
        );
        let envelope: serde_json::Value = serde_json::from_str(&response).unwrap();
        assert_eq!(
            envelope["code"], "TEST_BUDGET",
            "decode, witness comparison, and model operation share the host work cap"
        );

        let closed_request = comparison_request(vec![
            (
                "op",
                Value::String(Utf16::from("model/declareCoreRecordType")),
            ),
            ("fieldAuthor", Value::Null),
            ("recordAuthor", Value::Null),
        ]);
        let mut capabilities = NumericNoCapabilities;
        let response = execute_request_with_engine_and_control(
            &closed_request,
            ResourceProfile::Cooperative,
            &mut capabilities,
            &mut |_| Ok(()),
            Some(&engine),
        );
        let envelope: serde_json::Value = serde_json::from_str(&response).unwrap();
        assert_eq!(
            envelope["code"], "REQUEST",
            "closed Record Type request still requires its explicit witness shape"
        );
    }

    fn retained_registry_test_engine() -> Engine {
        let catalog = &mut Context::catalog();
        let resources = ResourceSet::new(
            parse_wire_source(include_str!("../../../spec/core/schema.json"), catalog),
            parse_wire_source(
                include_str!("../../../spec/core/semantic-type-reference.schema.json"),
                catalog,
            ),
            parse_wire_source(
                include_str!("../../../spec/core/extension-package.schema.json"),
                catalog,
            ),
            parse_wire_source(
                include_str!("../../../spec/metamodel/generated/core-constraints.json"),
                catalog,
            ),
            parse_wire_source(
                include_str!("../../../spec/metamodel/generated/domain-policy.json"),
                catalog,
            ),
        );
        Engine::new(resources, catalog).unwrap()
    }

    fn retained_registry_test_extension(schema: Value, semantic: bool) -> Value {
        object(vec![
            ("id", Value::string_utf8("ext")),
            ("version", Value::string_utf8("1.0.0")),
            ("scope", Value::string_utf8("document")),
            ("schema", schema),
            ("semantic", Value::Bool(semantic)),
        ])
    }

    fn retained_registry_test_request(registry: Vec<Value>, payload: &str) -> String {
        let document = parse_wire_source(
            &format!(
                r#"{{"umf":"0.10.0","id":"wire-cache","vocabularies":{{"ext":{{"version":"1.0.0"}}}},"modules":[],"extensions":{{"ext":{payload}}}}}"#
            ),
            &mut Context::ordinary(),
        );
        comparison_request(vec![
            ("op", Value::string_utf8("validate")),
            ("document", document),
            ("registry", Value::Array(registry)),
        ])
    }

    fn retained_registry_test_response(
        engine: &Engine,
        request: &str,
        capabilities: &mut dyn Capabilities,
    ) -> serde_json::Value {
        serde_json::from_str(&execute_request_with_engine(
            request,
            ResourceProfile::Cooperative,
            capabilities,
            Some(engine),
        ))
        .unwrap()
    }

    fn retained_registry_test_key(request: &str) -> &str {
        decode_with_member_bytes(request, Some("registry"), &mut transport_context())
            .unwrap()
            .1
            .unwrap()
    }

    #[test]
    fn retained_registry_compiles_once_per_exact_revision() {
        let engine = retained_registry_test_engine();
        let request = |schema_type, payload| {
            let schema = object(vec![("type", Value::string_utf8(schema_type))]);
            retained_registry_test_request(
                vec![retained_registry_test_extension(schema, false)],
                payload,
            )
        };
        let original = request("object", "{}");
        let invalid_document = request("object", "42");
        let changed = request("string", "{}");

        WIRE_SCHEMA_COMPILATIONS.with(|count| count.set(0));
        for (request, valid, compilations) in [
            (&original, true, 1),
            (&invalid_document, false, 1),
            (&original, true, 1),
            (&changed, false, 2),
            (&original, true, 2),
            (&changed, false, 2),
        ] {
            let envelope =
                retained_registry_test_response(&engine, request, &mut NumericNoCapabilities);
            assert_eq!(envelope["status"], "ok", "{envelope}");
            let result =
                decode(envelope["wire"].as_str().unwrap(), &mut Context::ordinary()).unwrap();
            assert_eq!(field(&result, "valid"), Some(&Value::Bool(valid)));
            WIRE_SCHEMA_COMPILATIONS.with(|count| assert_eq!(count.get(), compilations));
        }

        let response = execute_request_with_engine_and_control(
            &original,
            ResourceProfile::Cooperative,
            &mut NumericNoCapabilities,
            &mut |_| Ok(()),
            Some(&engine),
        );
        let envelope: serde_json::Value = serde_json::from_str(&response).unwrap();
        assert_eq!(envelope["status"], "ok", "{envelope}");
        WIRE_SCHEMA_COMPILATIONS.with(|count| assert_eq!(count.get(), 3));
    }

    #[test]
    fn retained_registry_does_not_store_failed_admission() {
        let engine = retained_registry_test_engine();
        let schema = object(vec![("type", Value::string_utf8("object"))]);
        let entry = retained_registry_test_extension(schema, false);
        let request = retained_registry_test_request(vec![entry.clone(), entry], "{}");

        WIRE_SCHEMA_COMPILATIONS.with(|count| count.set(0));
        let first = retained_registry_test_response(&engine, &request, &mut NumericNoCapabilities);
        assert_eq!(first["status"], "error");
        assert_eq!(first["code"], "DUPLICATE_VERSION");
        WIRE_SCHEMA_COMPILATIONS.with(|count| assert_eq!(count.get(), 1));

        let second = retained_registry_test_response(&engine, &request, &mut NumericNoCapabilities);
        assert_eq!(second, first);
        WIRE_SCHEMA_COMPILATIONS.with(|count| assert_eq!(count.get(), 2));
    }

    #[test]
    fn retained_registry_cache_hit_uses_the_current_callback() {
        #[derive(Default)]
        struct Recorder(Vec<(u64, Value)>);

        impl Capabilities for Recorder {
            fn validate_extension(
                &mut self,
                token: u64,
                payload: &Value,
                _: &umf_core::SemanticContext,
            ) -> Result<Vec<umf_core::Diagnostic>, Utf16> {
                self.0.push((token, payload.clone()));
                Ok(Vec::new())
            }
        }

        let engine = retained_registry_test_engine();
        let schema = object(vec![("type", Value::string_utf8("object"))]);
        let entry = retained_registry_test_extension(schema, true);
        WIRE_SCHEMA_COMPILATIONS.with(|count| count.set(0));
        for kind in ["cold", "warm"] {
            let payload = format!(r#"{{"kind":"{kind}"}}"#);
            let request = retained_registry_test_request(vec![entry.clone()], &payload);
            let mut capabilities = Recorder::default();
            let envelope = retained_registry_test_response(&engine, &request, &mut capabilities);
            assert_eq!(envelope["status"], "ok", "{envelope}");
            assert_eq!(
                capabilities.0,
                vec![(1, object(vec![("kind", Value::string_utf8(kind))]))],
            );
            WIRE_SCHEMA_COMPILATIONS.with(|count| assert_eq!(count.get(), 1));
        }
    }

    #[test]
    fn retained_registry_evicts_the_oldest_insertion() {
        let engine = retained_registry_test_engine();
        let requests = ["one", "two", "three", "four", "five"].map(|title| {
            let schema = object(vec![
                ("type", Value::string_utf8("object")),
                ("title", Value::string_utf8(title)),
            ]);
            retained_registry_test_request(
                vec![retained_registry_test_extension(schema, false)],
                "{}",
            )
        });

        WIRE_SCHEMA_COMPILATIONS.with(|count| count.set(0));
        for (index, compilations) in [
            (0, 1), (1, 2), (2, 3), (3, 4), (0, 4), (4, 5), (1, 5), (0, 6),
        ] {
            let envelope = retained_registry_test_response(
                &engine,
                &requests[index],
                &mut NumericNoCapabilities,
            );
            assert_eq!(envelope["status"], "ok", "{envelope}");
            WIRE_SCHEMA_COMPILATIONS.with(|count| assert_eq!(count.get(), compilations));
        }
    }

    #[test]
    fn retained_registry_over_budget_still_validates() {
        let engine = retained_registry_test_engine();
        let schema = object(vec![("type", Value::string_utf8("object"))]);
        let mut entries = vec![retained_registry_test_extension(schema.clone(), false)];
        for index in 1..36 {
            entries.push(object(vec![
                ("id", Value::string_utf8(&format!("ext-{index}"))),
                ("version", Value::string_utf8("1.0.0")),
                ("scope", Value::string_utf8("document")),
                ("schema", schema.clone()),
            ]));
        }
        let count = entries.len();
        let request = retained_registry_test_request(entries, "{}");
        let key = retained_registry_test_key(&request);
        assert!(key.len() < 2 * 1024 * 1024);

        WIRE_SCHEMA_COMPILATIONS.with(|compilations| compilations.set(0));
        let first = retained_registry_test_response(&engine, &request, &mut NumericNoCapabilities);
        assert_eq!(first["status"], "ok", "{first}");
        let result = decode(first["wire"].as_str().unwrap(), &mut Context::ordinary()).unwrap();
        assert_eq!(field(&result, "valid"), Some(&Value::Bool(true)));
        assert!(engine.cached_wire_registry(key).is_none());
        let second = retained_registry_test_response(&engine, &request, &mut NumericNoCapabilities);
        assert_eq!(second, first);
        WIRE_SCHEMA_COMPILATIONS.with(|compilations| assert_eq!(compilations.get(), 2 * count));
    }

    #[test]
    fn retained_registry_total_budget_evicts_oldest_until_it_fits() {
        const MIB: usize = 1024 * 1024;
        let source = retained_registry_test_engine();
        let request = retained_registry_test_request(
            vec![retained_registry_test_extension(Value::Bool(true), false)],
            "{}",
        );
        let response = retained_registry_test_response(&source, &request, &mut NumericNoCapabilities);
        assert_eq!(response["status"], "ok", "{response}");
        let registry = source.cached_wire_registry(retained_registry_test_key(&request)).unwrap();

        let engine = retained_registry_test_engine();
        for key in ["first", "second", "third"] {
            engine.cache_wire_registry(key, &registry, 6 * MIB);
        }
        assert!(engine.cached_wire_registry("first").is_some());
        engine.cache_wire_registry("fourth", &registry, 16 * MIB);

        assert!(engine.cached_wire_registry("first").is_none());
        assert!(engine.cached_wire_registry("second").is_none());
        assert!(engine.cached_wire_registry("third").is_some());
        assert!(engine.cached_wire_registry("fourth").is_some());
    }

    #[test]
    fn retained_registry_reserves_lookup_space_per_schema() {
        let source = retained_registry_test_engine();
        let registration = |id| {
            object(vec![
                ("id", Value::string_utf8(id)),
                ("version", Value::string_utf8("1.0.0")),
                ("scope", Value::string_utf8("document")),
                ("schema", Value::Bool(true)),
            ])
        };
        let admitted = |entries| {
            let request = retained_registry_test_request(entries, "{}");
            let response =
                retained_registry_test_response(&source, &request, &mut NumericNoCapabilities);
            assert_eq!(response["status"], "ok", "{response}");
            source
                .cached_wire_registry(retained_registry_test_key(&request))
                .unwrap()
        };
        let one = admitted(vec![registration("ext")]);
        let two = admitted(vec![registration("ext"), registration("inventory")]);

        let engine = retained_registry_test_engine();
        let estimate = 22 * 1024 * 1024;
        engine.cache_wire_registry("one", &one, estimate + 1);
        assert!(engine.cached_wire_registry("one").is_some());
        engine.cache_wire_registry("two", &two, estimate + 1);
        assert!(engine.cached_wire_registry("two").is_none());
        engine.cache_wire_registry("two", &two, estimate);
        assert!(engine.cached_wire_registry("two").is_some());
    }

    #[test]
    fn retained_registries_reuse_validated_schemas() {
        let engine = retained_registry_test_engine();
        let requests = ["available", "allocated", "ordered", "returned"].map(|name| {
            let schema = parse_wire_source(
                &format!(r##"{{"$id":"urn:umf:test:{name}","$defs":{{"quantity":{{"type":"integer"}}}},"properties":{{"{name}":{{"$ref":"#/$defs/quantity"}}}}}}"##),
                &mut Context::catalog(),
            );
            retained_registry_test_request(
                vec![retained_registry_test_extension(schema, false)],
                &format!(r#"{{"{name}":4}}"#),
            )
        });
        WIRE_SCHEMA_COMPILATIONS.with(|count| count.set(0));
        for _ in 0..2 {
            for request in &requests {
                let response = retained_registry_test_response(&engine, request, &mut NumericNoCapabilities);
                assert_eq!(response["status"], "ok", "{response}");
                let result = decode(response["wire"].as_str().unwrap(), &mut Context::ordinary()).unwrap();
                assert_eq!(field(&result, "valid"), Some(&Value::Bool(true)));
            }
        }
        WIRE_SCHEMA_COMPILATIONS.with(|count| assert_eq!(count.get(), requests.len()));
    }

    #[test]
    fn retained_registry_large_keys_bypass_cache() {
        const KEY_LIMIT: usize = 2 * 1024 * 1024;
        let engine = retained_registry_test_engine();
        let request = retained_registry_test_request(
            vec![retained_registry_test_extension(Value::Bool(true), false)],
            "{}",
        );
        let key = retained_registry_test_key(&request);
        let offset = request.find(key).unwrap() + 1;
        // Legal tagged JSON whitespace changes only the exact wire key size.
        let padded_request = |size| {
            let mut padded = request.clone();
            padded.insert_str(offset, &" ".repeat(size - key.len()));
            assert_eq!(retained_registry_test_key(&padded).len(), size);
            padded
        };
        let fitting = padded_request(KEY_LIMIT);
        let oversized = padded_request(KEY_LIMIT + 1);
        WIRE_SCHEMA_COMPILATIONS.with(|count| count.set(0));
        let expected = retained_registry_test_response(&engine, &fitting, &mut NumericNoCapabilities);
        assert_eq!(expected["status"], "ok", "{expected}");
        assert!(engine.cached_wire_registry(retained_registry_test_key(&fitting)).is_some());
        for compilations in [2, 3] {
            let actual = retained_registry_test_response(&engine, &oversized, &mut NumericNoCapabilities);
            assert_eq!(actual, expected);
            WIRE_SCHEMA_COMPILATIONS.with(|count| assert_eq!(count.get(), compilations));
        }
        assert!(engine.cached_wire_registry(retained_registry_test_key(&oversized)).is_none());
    }

    #[test]
    fn retained_registry_with_constraint_steps_stays_uncached() {
        let source = retained_registry_test_engine();
        let request = retained_registry_test_request(
            vec![retained_registry_test_extension(Value::Bool(true), false)],
            "{}",
        );
        let response = retained_registry_test_response(&source, &request, &mut NumericNoCapabilities);
        assert_eq!(response["status"], "ok", "{response}");
        let key = retained_registry_test_key(&request);
        let registry = source.cached_wire_registry(key).unwrap();

        let engine = retained_registry_test_engine();
        let mut ctx = Context::ordinary_construction();
        let before_steps = ctx.constraint_steps();
        // Exercise the publication guard with actual context usage. Today's
        // registry registration does not itself execute constraint programs.
        ctx.charge_constraint_step(Utf16::default()).unwrap();
        publish_wire_registry(&engine, Some((key, key.len())), &registry, before_steps, &ctx);
        assert!(engine.cached_wire_registry(key).is_none());
        let before_steps = ctx.constraint_steps();
        publish_wire_registry(&engine, Some((key, key.len())), &registry, before_steps, &ctx);
        assert!(engine.cached_wire_registry(key).is_some());
    }

    #[test]
    fn retained_registry_with_dynamic_anchor_stays_uncached() {
        let engine = retained_registry_test_engine();
        let schema = object(vec![
            ("$id", Value::string_utf8("urn:umf:test:registry-cache")),
            ("$dynamicAnchor", Value::string_utf8("root")),
            ("type", Value::string_utf8("object")),
        ]);
        let request = retained_registry_test_request(
            vec![retained_registry_test_extension(schema, false)],
            "{}",
        );

        WIRE_SCHEMA_COMPILATIONS.with(|count| count.set(0));
        for compilations in [1, 2] {
            let envelope =
                retained_registry_test_response(&engine, &request, &mut NumericNoCapabilities);
            assert_eq!(envelope["status"], "ok", "{envelope}");
            let result =
                decode(envelope["wire"].as_str().unwrap(), &mut Context::ordinary()).unwrap();
            assert_eq!(field(&result, "valid"), Some(&Value::Bool(true)));
            WIRE_SCHEMA_COMPILATIONS.with(|count| assert_eq!(count.get(), compilations));
        }
    }

    #[test]
    fn production_request_dispatcher_matches_all_frozen_139_vectors() {
        let mut catalog = Context::catalog();
        let fixture = parse_wire_source(
            include_str!("../../../tests/rust-core/fixtures/r2/baseline-current-conformance.json"),
            &mut catalog,
        );
        let resources = Value::Object(vec![
            (
                Utf16::from("coreSchema"),
                parse_wire_source(include_str!("../../../spec/core/schema.json"), &mut catalog),
            ),
            (
                Utf16::from("referenceSchema"),
                parse_wire_source(
                    include_str!("../../../spec/core/semantic-type-reference.schema.json"),
                    &mut catalog,
                ),
            ),
            (
                Utf16::from("packageSchema"),
                parse_wire_source(
                    include_str!("../../../spec/core/extension-package.schema.json"),
                    &mut catalog,
                ),
            ),
            (
                Utf16::from("constraints"),
                parse_wire_source(
                    include_str!("../../../spec/metamodel/generated/core-constraints.json"),
                    &mut catalog,
                ),
            ),
            (
                Utf16::from("domainPolicy"),
                parse_wire_source(
                    include_str!("../../../spec/metamodel/generated/domain-policy.json"),
                    &mut catalog,
                ),
            ),
        ]);
        let Value::Array(cases) = field(&fixture, "cases").expect("case array") else {
            panic!("frozen case array expected")
        };
        assert_eq!(cases.len(), 139);

        let mut capabilities = BaselineCapabilities { enabled: true };
        for case in cases {
            let mut members = vec![
                (Utf16::from("op"), Value::string_utf8("validate")),
                (Utf16::from("resources"), resources.clone()),
                (
                    Utf16::from("document"),
                    field(case, "document").expect("case document").clone(),
                ),
            ];
            if let Some(registry) = field(case, "registry") {
                let extension = Value::Object(vec![
                    (Utf16::from("id"), field(registry, "id").unwrap().clone()),
                    (
                        Utf16::from("version"),
                        field(registry, "version").unwrap().clone(),
                    ),
                    (
                        Utf16::from("scopes"),
                        Value::Array(vec![field(registry, "scope").unwrap().clone()]),
                    ),
                    (Utf16::from("schema"), Value::Bool(true)),
                    (Utf16::from("semantic"), Value::Bool(true)),
                ]);
                members.push((Utf16::from("registry"), Value::Array(vec![extension])));
            }
            let request = Value::Object(members);
            let wire = encode(&request, &mut transport_context()).unwrap();
            let envelope: serde_json::Value = serde_json::from_str(&execute_request(
                &wire,
                ResourceProfile::Cooperative,
                &mut capabilities,
            ))
            .unwrap();
            assert_eq!(
                envelope["status"],
                "ok",
                "case {}",
                as_utf16(field(case, "id").unwrap())
                    .unwrap()
                    .to_utf8()
                    .unwrap()
            );
            let result_wire = envelope["wire"].as_str().expect("result wire");
            let actual = decode(result_wire, &mut transport_context()).unwrap();
            let expected = Value::Object(vec![
                (Utf16::from("valid"), field(case, "valid").unwrap().clone()),
                (
                    Utf16::from("complete"),
                    field(case, "complete").unwrap().clone(),
                ),
                (
                    Utf16::from("diagnostics"),
                    field(case, "diagnostics").unwrap().clone(),
                ),
            ]);
            assert_eq!(
                sorted_object_members(&actual),
                sorted_object_members(&expected),
                "case {}",
                as_utf16(field(case, "id").unwrap())
                    .unwrap()
                    .to_utf8()
                    .unwrap()
            );
        }
    }

    #[test]
    fn preserves_member_order_and_accepts_member_field_order_independently() {
        let source = r#"{"kind":"object","members":[{"value":{"kind":"number","bits":"3ff0000000000000"},"key":[98]},{"key":[97],"value":{"kind":"string","units":[55296]}}]}"#;
        let mut ctx = Context::ordinary();
        let value = decode(source, &mut ctx).unwrap();
        let roundtrip = decode(
            &encode(&value, &mut Context::ordinary()).unwrap(),
            &mut Context::ordinary(),
        )
        .unwrap();
        assert_eq!(roundtrip, value);
        let Value::Object(members) = value else {
            panic!("object expected")
        };
        assert_eq!(
            members
                .iter()
                .map(|(key, _)| key.units()[0])
                .collect::<Vec<_>>(),
            [98, 97]
        );
        assert_eq!(members[1].1, Value::String(Utf16::new(vec![0xd800])));
    }

    #[test]
    fn bounded_iterative_transport_preserves_semantic_depth_128_and_rejects_129() {
        fn nested_array(depth: usize) -> String {
            format!(
                "{}{{\"kind\":\"null\"}}{}",
                "{\"kind\":\"array\",\"items\":[".repeat(depth),
                "]}".repeat(depth)
            )
        }
        let at_limit = nested_array(128);
        let mut ctx = Context::ordinary();
        let decoded = decode(&at_limit, &mut ctx).expect("semantic depth 128 is supported");
        let encoded =
            encode(&decoded, &mut Context::ordinary()).expect("semantic depth 128 can be encoded");
        assert_eq!(decode(&encoded, &mut Context::ordinary()).unwrap(), decoded);
        let Value::Array(mut child) = decoded else {
            panic!("nested array expected")
        };
        for _ in 0..127 {
            let Some(Value::Array(items)) = child.into_iter().next() else {
                panic!("nested array expected")
            };
            child = items;
        }
        assert_eq!(child, [Value::Null]);

        let above_limit = nested_array(129);
        let error = decode(&above_limit, &mut Context::ordinary()).unwrap_err();
        assert_eq!(error.code, "LIMIT");
    }

    #[test]
    fn encoding_charges_exact_transport_before_reserving_output() {
        let value = Value::String(Utf16::new(vec![b'a' as u16; 10_000]));
        let expected_size = encode(&value, &mut Context::ordinary()).unwrap().len();
        let mut denied_output_charge = false;
        let mut meter = |amount| {
            if amount == expected_size {
                denied_output_charge = true;
                Err(EngineError::new(
                    "OUTPUT_PREALLOCATION",
                    Utf16::default(),
                    "denied before wire output allocation",
                ))
            } else {
                Ok(())
            }
        };
        let mut ctx = Context::ordinary().with_meter(&mut meter);
        let error = encode(&value, &mut ctx).unwrap_err();
        assert_eq!(error.code, "OUTPUT_PREALLOCATION");
        assert!(
            denied_output_charge,
            "the exact tagged output size must be charged before the writer reserves it"
        );
    }

    #[test]
    fn rejects_duplicate_unknown_and_malformed_transport_fields() {
        for source in [
            r#"{"kind":"null","kind":"null"}"#,
            r#"{"kind":"null","extra":1}"#,
            r#"{"kind":"number","bits":"800000000000000X"}"#,
            r#"{"kind":"object","members":[{"key":[97],"value":{"kind":"null"}},{"key":[97],"value":{"kind":"null"}}]}"#,
        ] {
            assert!(
                decode(source, &mut Context::ordinary()).is_err(),
                "accepted {source}"
            );
        }
    }

    #[test]
    fn closed_error_envelope_preserves_utf16_path_and_message_units() {
        let error = EngineError::new(
            "HOST_ERROR",
            Utf16::new(vec![b'/' as u16, 0xd800]),
            Utf16::new(vec![b'c' as u16, 0xdc00]),
        );
        let envelope: serde_json::Value = serde_json::from_str(&error_envelope(error)).unwrap();
        assert_eq!(envelope["profile"], "umf.core-wire/1");
        assert_eq!(envelope["status"], "error");
        assert_eq!(envelope["pathUnits"], serde_json::json!([47, 55296]));
        assert_eq!(envelope["messageUnits"], serde_json::json!([99, 56320]));
    }

    #[test]
    fn callback_snapshot_charges_operation_context_before_encoding() {
        let payload = Value::Object(vec![(
            Utf16::from("large"),
            Value::String(Utf16::from("payload")),
        )]);
        let document = Value::Object(vec![(
            Utf16::from("large"),
            Value::String(Utf16::from("document")),
        )]);
        let mut charges = 0usize;
        let mut control = |amount| {
            charges += amount;
            if charges > 1 {
                Err(EngineError::new(
                    "TEST_BUDGET",
                    Utf16::default(),
                    "callback copy charged",
                ))
            } else {
                Ok(())
            }
        };
        let mut ctx = Context::ordinary().with_host_control(&mut control);
        let error = encode_callback_request(
            &payload,
            &document,
            &Utf16::from("/ext"),
            "document",
            &mut ctx,
        )
        .unwrap_err();
        assert_eq!(error.code, "TEST_BUDGET");
        assert!(charges > 0);
    }

    #[test]
    fn callback_paths_and_scopes_are_metered_work_not_source_text() {
        const LENGTH: usize = 4_000_001;
        let payload = Value::Null;
        let document = Value::Null;
        let path = Utf16::new(vec![b'p' as u16; LENGTH]);
        let mut ctx = Context::ordinary();
        let encoded = encode_callback_request(&payload, &document, &path, "x", &mut ctx).unwrap();
        assert!(encoded.len() > LENGTH);
        drop(encoded);

        let scope = "s".repeat(LENGTH);
        let mut ctx = Context::ordinary();
        let encoded =
            encode_callback_request(&payload, &document, &Utf16::from("/"), &scope, &mut ctx)
                .unwrap();
        assert!(encoded.len() > LENGTH);
        drop(encoded);

        let mut control = |amount| {
            if amount >= LENGTH {
                Err(EngineError::new(
                    "TEST_BUDGET",
                    Utf16::default(),
                    "callback path work denied",
                ))
            } else {
                Ok(())
            }
        };
        let mut ctx = Context::ordinary().with_host_control(&mut control);
        let error = encode_callback_request(&payload, &document, &path, "x", &mut ctx).unwrap_err();
        assert_eq!(error.code, "TEST_BUDGET");
    }
}
pub mod gregorian_date_binding;

#[cfg(feature = "embedded-adapters")]
pub mod core_ideal_reports_binding;

#[cfg(all(test, feature = "codegen"))]
#[path = "installed_codegen_factory_independent_tests.rs"]
mod installed_codegen_factory_independent_tests;
