use napi::{Env, Error, JsFunction, JsString, JsUnknown, Result as NapiResult, ValueType};
use napi_derive::napi;
use std::{cell::RefCell, rc::Rc};
use umf_core::{
    context::TransportUsage,
    copy_json,
    gregorian_date::{parse_gregorian_date, truncate_gregorian_date},
    rfc3339_exact_instant::parse_rfc3339_exact_instant,
    Capabilities, CapabilityError, Context, Diagnostic, EngineError, ResourceProfile,
    SemanticContext, Severity, Utf16, Value,
};

mod core_key_tuple;
mod core_key_verification;
mod core_record_type_verification;
mod host_json;
mod javascript_numeric_runtime;
mod json_schema_import_session_runtime;
mod json_schema_runtime;
mod protobuf_document;
mod protobuf_source;
mod read_json_value;
mod read_json_value_host;
mod record_members_inspection;
mod sec_projection;
mod security_candidate_condition;
mod security_literal;
mod workflow;

const HOST_READ_FRAME_EVENT: &str = "__umf_host_read_v3_frame__";
const HOST_READ_ARRAY_ITEM_EVENT: &str = "__umf_host_read_v3_array_item__";

#[napi(js_name = "accessRrfProfileVersion")]
pub fn access_rrf_profile_version() -> String {
    umf_core_wire::access_rrf_binding::PROFILE.to_owned()
}

#[napi(js_name = "accessTemporalProfileVersion")]
pub fn access_temporal_profile_version() -> String {
    umf_core::access_temporal::ACCESS_TEMPORAL_PROFILE.to_owned()
}

#[napi(js_name = "executeAccessTemporalWire")]
pub fn execute_access_temporal_wire(wire_json: String) -> String {
    umf_core_wire::access_temporal_binding::execute_access_temporal_wire(&wire_json)
}

#[napi(js_name = "graphqlProfileVersion")]
pub fn graphql_profile_version() -> String {
    umf_core_wire::graphql_binding::PROFILE.to_owned()
}

const POSTGRESQL_PARSER_SESSION_PROFILE: &str = "umf.postgresql-parser-wire/1";

#[napi]
pub struct PostgresqlParserSession {
    inner: std::sync::Mutex<umf_core::parser_backend_protocol::ParserSession>,
}

#[napi]
impl PostgresqlParserSession {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self {
            inner: std::sync::Mutex::new(
                umf_core::parser_backend_protocol::ParserSession::default(),
            ),
        }
    }

    #[napi(js_name = "profileVersion")]
    pub fn profile_version(&self) -> String {
        POSTGRESQL_PARSER_SESSION_PROFILE.to_owned()
    }

    #[napi(js_name = "executePostgresqlParserSessionWire")]
    pub fn execute_wire(
        &self,
        env: Env,
        wire_json: String,
        control_dispatcher: Option<JsFunction>,
    ) -> String {
        let Ok(mut inner) = self.inner.try_lock() else {
            return umf_core_wire::postgresql_parser_binding::busy_session_envelope();
        };
        if let Some(dispatcher) = control_dispatcher {
            let mut control = NodeControl { env, dispatcher };
            let mut hook = |amount| control.check(amount);
            umf_core_wire::postgresql_parser_binding::execute_wire_with_session(
                &mut inner, &wire_json, &mut hook,
            )
        } else {
            umf_core_wire::postgresql_parser_binding::execute_wire_with_session_default(
                &mut inner,
                &wire_json,
            )
        }
    }
}

#[napi(js_name = "nativeFamilyDispatcherProfileVersion")]
pub fn native_family_dispatcher_profile_version() -> String {
    umf_core_wire::native_family_binding::PROFILE.to_owned()
}

#[napi(js_name = "executeNativeFamilyWire")]
pub fn execute_native_family_wire(
    env: Env,
    family: String,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> String {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        umf_core_wire::native_family_binding::execute_wire_with_control(
            &family, &wire_json, &mut hook,
        )
    } else {
        umf_core_wire::native_family_binding::execute_wire(&family, &wire_json)
    }
}

#[cfg(feature = "native-postgresql")]
#[napi(js_name = "postgresqlNativeSqlProfileVersion")]
pub fn postgresql_native_sql_profile_version() -> String {
    umf_core_wire::postgresql_native_binding::PROFILE.to_owned()
}

#[cfg(feature = "native-postgresql")]
#[napi(js_name = "executePostgresqlNativeSqlWire")]
pub fn execute_postgresql_native_sql_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> String {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        umf_core_wire::postgresql_native_binding::execute_wire_with_control(&wire_json, &mut hook)
    } else {
        umf_core_wire::postgresql_native_binding::execute_wire(&wire_json)
    }
}

#[napi(js_name = "executeGraphqlWire")]
pub fn execute_graphql_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> String {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        umf_core_wire::graphql_binding::execute_wire_with_control(&wire_json, &mut hook)
    } else {
        umf_core_wire::graphql_binding::execute_wire(&wire_json)
    }
}

#[napi(js_name = "executeSecurityCandidateConditionWire")]
pub fn execute_security_candidate_condition_wire(
    env: Env,
    wire_json: String,
    dispatcher: JsFunction,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    security_candidate_condition::execute(env, &wire_json, dispatcher, control_dispatcher)
}

/// Run the native GraphQL editor with the host callback invoked between Rust's
/// prevalidation and postvalidation phases. The callback exchanges tagged wire.
#[napi(js_name = "executeGraphqlEditWire")]
pub fn execute_graphql_edit_wire(
    env: Env,
    wire_json: String,
    editor: JsFunction,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    let env = Rc::new(env);
    let callback_env = Rc::clone(&env);
    let mut editor_hook = |ast: &mut Value, ctx: &mut Context<'_>| {
        let input = umf_core_wire::encode_host_callback_value(ast, ctx)?;
        let argument = callback_env.create_string(&input).map_err(|_| {
            EngineError::new(
                "GRAPHQL_CALLBACK",
                Utf16::default(),
                "GraphQL callback bridge failed",
            )
        })?;
        let output = editor.call(None, &[argument.into_unknown()]).map_err(|_| {
            EngineError::new(
                "GRAPHQL_CALLBACK",
                Utf16::default(),
                "GraphQL host callback threw",
            )
        })?;
        if output.get_type().map_err(|_| {
            EngineError::new(
                "GRAPHQL_CALLBACK",
                Utf16::default(),
                "GraphQL callback bridge failed",
            )
        })? != ValueType::String
        {
            return Err(EngineError::new(
                "GRAPHQL_CALLBACK",
                Utf16::default(),
                "GraphQL host callback must return tagged wire text",
            ));
        }
        let output: JsString = unsafe { output.cast() };
        let output_units = output.utf16_len().map_err(|_| {
            EngineError::new(
                "GRAPHQL_CALLBACK",
                Utf16::default(),
                "GraphQL callback returned invalid text",
            )
        })?;
        let output_bytes = output.utf8_len().map_err(|_| {
            EngineError::new(
                "GRAPHQL_CALLBACK",
                Utf16::default(),
                "GraphQL callback returned invalid text",
            )
        })?;
        if output_units > 32 * 1024 * 1024 || output_bytes > 32 * 1024 * 1024 {
            return Err(EngineError::new(
                "RESOURCE_LIMIT",
                Utf16::default(),
                "GraphQL callback wire exceeds the transport limit",
            ));
        }
        ctx.charge_work(output_units, Utf16::default())?;
        let output = output.into_utf8().map_err(|_| {
            EngineError::new(
                "GRAPHQL_CALLBACK",
                Utf16::default(),
                "GraphQL callback returned invalid text",
            )
        })?;
        let output = output.as_str().map_err(|_| {
            EngineError::new(
                "GRAPHQL_CALLBACK",
                Utf16::default(),
                "GraphQL callback returned invalid text",
            )
        })?;
        *ast = ctx.with_tagged_transport_limit(|ctx| umf_core_wire::decode(output, ctx))?;
        Ok(())
    };
    let mut control = control_dispatcher.map(|dispatcher| GraphqlNodeControl { env, dispatcher });
    let mut control_hook = |amount| match control.as_mut() {
        Some(control) => control.check(amount),
        None => Ok(()),
    };
    Ok(umf_core_wire::graphql_binding::execute_wire_with_editor(
        &wire_json,
        &mut editor_hook,
        &mut control_hook,
    ))
}

/// Opt-in CONTRACT-052 schema generated by Rust; the JS wrapper parses a fresh value.
#[napi(js_name = "domainPackSchemaJson")]
pub fn domain_pack_schema_json(version: String) -> NapiResult<String> {
    umf_core::domain_pack_schema::domain_pack_schema_json(&version)
        .map_err(|error| Error::from_reason(error.code))
}

/// Default-route schema graph with Rust-owned intra-result alias metadata.
#[napi(js_name = "domainPackSchemaGraphJson")]
pub fn domain_pack_schema_graph_json() -> NapiResult<String> {
    umf_core::domain_pack_schema::domain_pack_schema_graph_json()
        .map_err(|error| Error::from_reason(error.code))
}

#[napi(js_name = "datasetSourceSchemaGraphJson")]
pub fn dataset_source_schema_graph_json() -> NapiResult<String> {
    umf_core::domain_pack_schema::dataset_source_schema_graph_json()
        .map_err(|error| Error::from_reason(error.code))
}

#[napi(js_name = "artifactCollectionSchemaGraphJson")]
pub fn artifact_collection_schema_graph_json() -> NapiResult<String> {
    umf_core::domain_pack_schema::artifact_collection_schema_graph_json()
        .map_err(|error| Error::from_reason(error.code))
}

#[napi(js_name = "domainPackLoaderSchemaGraphJson")]
pub fn domain_pack_loader_schema_graph_json() -> NapiResult<String> {
    umf_core::domain_pack_loader_schemas::domain_pack_loader_schema_graph_json()
        .map_err(|error| Error::from_reason(error.code))
}

#[napi(js_name = "loaderInventorySchemaGraphJson")]
pub fn loader_inventory_schema_graph_json() -> NapiResult<String> {
    umf_core::domain_pack_loader_schemas::loader_inventory_schema_graph_json()
        .map_err(|error| Error::from_reason(error.code))
}

/// Pure CONTRACT-057 loader inspection; accepts the JSON copied by the JS host wrapper.
#[napi(js_name = "inspectDomainPackLoaderWire")]
pub fn inspect_domain_pack_loader_wire(input_json: String) -> NapiResult<String> {
    umf_core::domain_pack_loader_inspection::inspect_domain_pack_loader_wire(&input_json)
        .map_err(|_| Error::from_reason("Malformed loader inspection JSON"))
}

/// Pure CONTRACT-052/053 pack-profile inspection after host JSON admission.
#[napi(js_name = "inspectDomainPackProfileWire")]
pub fn inspect_domain_pack_profile_wire(input_json: String) -> NapiResult<String> {
    umf_core::domain_pack_profile_inspection::inspect_domain_pack_profile_wire(&input_json)
        .map_err(|_| Error::from_reason("Malformed domain-pack profile inspection JSON"))
}

#[napi(js_name = "executeAccessRrfWire")]
pub fn execute_access_rrf_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::access_rrf_binding::execute_wire_with_control(&wire_json, &mut hook))
    } else {
        Ok(umf_core_wire::access_rrf_binding::execute_wire(&wire_json))
    }
}

#[napi(js_name = "copyJsonWire")]
pub fn copy_json_wire(wire_json: String, catalog: Option<bool>) -> NapiResult<String> {
    Ok(umf_core_wire::copy_wire_envelope(
        &wire_json,
        catalog.unwrap_or(false),
    ))
}

#[napi(js_name = "executeBit128Wire")]
pub fn execute_bit128_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_bit128_wire_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::execute_bit128_wire(&wire_json))
    }
}

#[napi(js_name = "jsonNumberProfileVersion")]
pub fn json_number_profile_version() -> String {
    umf_core_wire::json_number_binding::JSON_NUMBER_PROFILE.to_owned()
}

#[napi(js_name = "executeJsonNumberWire")]
pub fn execute_json_number_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(
            umf_core_wire::json_number_binding::execute_json_number_wire_with_control(
                &wire_json, &mut hook,
            ),
        )
    } else {
        Ok(umf_core_wire::json_number_binding::execute_json_number_wire(&wire_json))
    }
}

#[napi(js_name = "executeCodegenHostReadV3Wire")]
pub fn execute_codegen_host_read_v3_wire(
    env: Env,
    wire_json: String,
    profile: String,
    dispatcher: JsFunction,
    control_dispatcher: Option<JsFunction>,
) -> String {
    let profile = match profile.as_str() {
        "cooperative" => ResourceProfile::Cooperative,
        "hard-isolated" => ResourceProfile::HardIsolated,
        _ => {
            return umf_core_wire::error_envelope(EngineError::new(
                "RESOURCE_PROFILE",
                Utf16::default(),
                "Unknown resource profile",
            ));
        }
    };
    let control =
        control_dispatcher.map(|dispatcher| Rc::new(RefCell::new(NodeControl { env, dispatcher })));
    let mut host = NodeHostRead {
        env,
        dispatcher,
        control: control.clone(),
        transport_usage: TransportUsage::default(),
    };
    if let Some(control) = control {
        let mut hook = |amount| control.borrow_mut().check(amount);
        umf_core_wire::execute_codegen_host_read_v3_wire_with_control(
            &wire_json, profile, &mut host, &mut hook,
        )
    } else {
        let mut no_control = |_amount| Ok(());
        umf_core_wire::execute_codegen_host_read_v3_wire_with_control(
            &wire_json,
            profile,
            &mut host,
            &mut no_control,
        )
    }
}

/// Narrow V3 bridge probe: call the JS-owned closed dispatcher synchronously
/// and return its already-serialized wire response without touching the
/// original host exception value.
#[napi(js_name = "executeCodegenHostReadV3Probe")]
pub fn execute_codegen_host_read_v3_probe(env: Env, dispatcher: JsFunction) -> NapiResult<String> {
    let event = env.create_string("InitialPackage")?;
    let args = [event.into_unknown()];
    dispatcher
        .call(None, &args)?
        .coerce_to_string()?
        .into_utf8()?
        .as_str()
        .map(str::to_owned)
}

#[napi(js_name = "readValueWire")]
pub fn read_value_wire(
    env: Env,
    wire_json: String,
    format: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::read_value_wire_with_control(
            &wire_json, &format, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::read_value_wire(&wire_json, &format))
    }
}

#[napi(js_name = "readTypescriptJsonValueWire")]
pub fn read_typescript_json_value_wire(
    env: Env,
    wire_json: String,
    format: String,
    control_dispatcher: Option<JsFunction>,
    catalog: Option<bool>,
) -> NapiResult<String> {
    let catalog = catalog.unwrap_or(false);
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::read_typescript_json_value_wire_with_control(
            &wire_json, &format, catalog, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::read_typescript_json_value_wire(
            &wire_json, &format, catalog,
        ))
    }
}

#[napi(js_name = "writeTypescriptJsonValueWire")]
pub fn write_typescript_json_value_wire(
    env: Env,
    wire_json: String,
    format: String,
    control_dispatcher: Option<JsFunction>,
    catalog: Option<bool>,
) -> NapiResult<String> {
    let catalog = catalog.unwrap_or(false);
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(
            umf_core_wire::write_typescript_json_value_wire_with_control(
                &wire_json, &format, &mut hook, catalog,
            ),
        )
    } else {
        Ok(umf_core_wire::write_typescript_json_value_wire(
            &wire_json, &format, catalog,
        ))
    }
}

#[napi(js_name = "writeValueWire")]
pub fn write_value_wire(
    env: Env,
    wire_json: String,
    format: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::write_value_wire_with_control(
            &wire_json, &format, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::write_value_wire(&wire_json, &format))
    }
}

#[napi(js_name = "engineVersion")]
pub fn engine_version() -> &'static str {
    "umf-core-r2"
}

#[napi(js_name = "temporalParseGregorianDateWire")]
pub fn temporal_parse_gregorian_date_wire(token: JsUnknown) -> NapiResult<String> {
    let token = temporal_value(token)?;
    Ok(match parse_gregorian_date(&token) {
        Ok(date) => format!("OK|{}|{}|{}", date.year(), date.month(), date.day()),
        Err(error) => format!("ERR|{}|{}", error.name(), error.message()),
    })
}

#[napi(js_name = "temporalTruncateGregorianDateWire")]
pub fn temporal_truncate_gregorian_date_wire(
    token: JsUnknown,
    unit: JsUnknown,
) -> NapiResult<String> {
    let token = temporal_value(token)?;
    let _parsed = match parse_gregorian_date(&token) {
        Ok(parsed) => parsed,
        Err(error) => return Ok(format!("ERR|{}|{}", error.name(), error.message())),
    };
    let unit = temporal_value(unit)?;
    Ok(match truncate_gregorian_date(&token, &unit) {
        Ok(result) => format!("OK|{}", result.to_utf8().expect("truncated date is ASCII")),
        Err(error) => format!("ERR|{}|{}", error.name(), error.message()),
    })
}

#[napi(js_name = "temporalParseRfc3339ExactInstantWire")]
pub fn temporal_parse_rfc3339_exact_instant_wire(token: JsUnknown) -> NapiResult<String> {
    let token = temporal_value(token)?;
    Ok(match parse_rfc3339_exact_instant(&token) {
        Ok(parsed) => format!(
            "OK|{}|{}|{}|{}",
            parsed.utc_seconds(),
            parsed.fractional_digits(),
            parsed.original_offset(),
            parsed.local_offset_known()
        ),
        Err(error) => format!("ERR|{}|{}", error.name(), error.message()),
    })
}

#[napi(js_name = "temporalSameRfc3339ExactInstantWire")]
pub fn temporal_same_rfc3339_exact_instant_wire(
    left: JsUnknown,
    right: JsUnknown,
) -> NapiResult<String> {
    let left = temporal_value(left)?;
    let parsed_left = match parse_rfc3339_exact_instant(&left) {
        Ok(parsed) => parsed,
        Err(error) => return Ok(format!("ERR|{}|{}", error.name(), error.message())),
    };
    let right = temporal_value(right)?;
    let parsed_right = match parse_rfc3339_exact_instant(&right) {
        Ok(parsed) => parsed,
        Err(error) => return Ok(format!("ERR|{}|{}", error.name(), error.message())),
    };
    let same = parsed_left.utc_seconds() == parsed_right.utc_seconds()
        && parsed_left.fractional_digits() == parsed_right.fractional_digits();
    Ok(format!("OK|{same}"))
}

fn temporal_value(value: JsUnknown) -> NapiResult<Value> {
    if value.get_type()? != ValueType::String {
        return Ok(Value::Null);
    }
    let string: JsString = unsafe { value.cast() };
    let mut units = string.into_utf16()?.as_slice().to_vec();
    // N-API's UTF-16 getter includes a trailing NUL sentinel. Preserve
    // embedded NUL code units and drop only that terminator.
    if units.last() == Some(&0) {
        units.pop();
    }
    Ok(Value::String(Utf16::new(units)))
}

#[napi(js_name = "executeRequestWire")]
pub fn execute_request_wire(
    env: Env,
    wire_json: String,
    profile: String,
    dispatcher: JsFunction,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    let profile = match profile.as_str() {
        "cooperative" => ResourceProfile::Cooperative,
        "hard-isolated" => ResourceProfile::HardIsolated,
        _ => {
            return Ok(umf_core_wire::error_envelope(EngineError::new(
                "RESOURCE_PROFILE",
                Utf16::default(),
                "Unknown resource profile",
            )));
        }
    };
    let mut capabilities = NodeCapabilities { env, dispatcher };
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_request_with_control(
            &wire_json,
            profile,
            &mut capabilities,
            &mut hook,
        ))
    } else {
        Ok(umf_core_wire::execute_request(
            &wire_json,
            profile,
            &mut capabilities,
        ))
    }
}

/// Opt-in closed current-core Bit128 Field authoring route. This deliberately
/// accepts one wire operation and does not widen the default request router.
#[napi(js_name = "executeCoreBit128FieldRequestWire")]
pub fn execute_core_bit128_field_request_wire(
    env: Env,
    wire_json: String,
    profile: String,
    dispatcher: JsFunction,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    let profile = match profile.as_str() {
        "cooperative" => ResourceProfile::Cooperative,
        "hard-isolated" => ResourceProfile::HardIsolated,
        _ => {
            return Ok(umf_core_wire::error_envelope(EngineError::new(
                "RESOURCE_PROFILE",
                Utf16::default(),
                "Unknown resource profile",
            )));
        }
    };
    let mut capabilities = NodeCapabilities { env, dispatcher };
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(
            umf_core_wire::execute_core_bit128_field_request_with_control(
                &wire_json,
                profile,
                &mut capabilities,
                &mut hook,
            ),
        )
    } else {
        let mut no_control = |_amount| Ok(());
        Ok(
            umf_core_wire::execute_core_bit128_field_request_with_control(
                &wire_json,
                profile,
                &mut capabilities,
                &mut no_control,
            ),
        )
    }
}

#[napi(js_name = "executeSemanticValueWire")]
pub fn execute_semantic_value_wire(
    env: Env,
    wire_json: String,
    dispatcher: JsFunction,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    let mut validator = NodeSemanticTypeValidator { env, dispatcher };
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::semantic_value::execute(
            &wire_json,
            &mut validator,
            &mut hook,
        ))
    } else {
        let mut no_control = |_amount| Ok(());
        Ok(umf_core_wire::semantic_value::execute(
            &wire_json,
            &mut validator,
            &mut no_control,
        ))
    }
}

struct NodeSemanticTypeValidator {
    env: Env,
    dispatcher: JsFunction,
}
impl umf_core::core_semantic_types::SemanticTypeValidator for NodeSemanticTypeValidator {
    fn validate(
        &mut self,
        token: u64,
        value: &Value,
        definition: &Value,
        ctx: &mut Context<'_>,
    ) -> Result<Value, CapabilityError> {
        let wire = umf_core_wire::encode_semantic_validator_request(value, definition, ctx)
            .map_err(CapabilityError::Engine)?;
        let token = self.env.create_double(token as f64).map_err(|_| {
            CapabilityError::Host(Utf16::from("Node semantic validator bridge failed"))
        })?;
        let input = self.env.create_string(&wire).map_err(|_| {
            CapabilityError::Host(Utf16::from("Node semantic validator bridge failed"))
        })?;
        let args = [token.into_unknown(), input.into_unknown()];
        let output = self
            .dispatcher
            .call(None, &args)
            .map_err(|_| CapabilityError::Host(Utf16::default()))?;
        let output = output
            .coerce_to_string()
            .and_then(|v| v.into_utf8())
            .and_then(|v| v.as_str().map(str::to_owned))
            .map_err(|_| CapabilityError::Host(Utf16::default()))?;
        let response = umf_core_wire::decode(&output, ctx).map_err(CapabilityError::Engine)?;
        let reported_work = match value_field(&response, "reportedWork") {
            Some(Value::Number(n))
                if n.is_finite()
                    && *n >= 0.0
                    && n.fract() == 0.0
                    && *n <= 9_007_199_254_740_991.0 =>
            {
                *n as usize
            }
            _ => {
                return Err(CapabilityError::Engine(EngineError::new(
                    "HOST_CONTROL",
                    Utf16::default(),
                    "Invalid semantic validator reported work",
                )));
            }
        };
        ctx.charge_work(reported_work, Utf16::default())
            .map_err(CapabilityError::Engine)?;
        match value_field(&response, "status")
            .and_then(value_text)
            .and_then(|s| s.to_utf8().ok())
            .as_deref()
        {
            Some("returned") => value_field(&response, "result")
                .cloned()
                .ok_or_else(|| CapabilityError::Host(Utf16::from("Value is not JSON-compatible"))),
            Some("threw") => {
                let message = value_field(&response, "message")
                    .and_then(value_text)
                    .cloned()
                    .unwrap_or_default();
                Err(CapabilityError::Host(message))
            }
            Some("resource") => {
                let code = value_field(&response, "code")
                    .and_then(value_text)
                    .and_then(|s| s.to_utf8().ok())
                    .unwrap_or_else(|| "RESOURCE_LIMIT".to_owned());
                let message = value_field(&response, "message")
                    .and_then(value_text)
                    .cloned()
                    .unwrap_or_default();
                Err(CapabilityError::Engine(EngineError::new(
                    code,
                    Utf16::default(),
                    message.to_utf8().unwrap_or_default(),
                )))
            }
            _ => Err(CapabilityError::Host(Utf16::from(
                "Malformed semantic validator response",
            ))),
        }
    }
}

#[napi(js_name = "executeIcebergWire")]
pub fn execute_iceberg_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_iceberg_wire_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::execute_iceberg_wire(&wire_json))
    }
}

#[napi(js_name = "executeIcebergTableWire")]
pub fn execute_iceberg_table_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::iceberg_table_binding::execute_wire_with_control(&wire_json, &mut hook))
    } else {
        Ok(umf_core_wire::iceberg_table_binding::execute_wire(
            &wire_json,
        ))
    }
}

#[napi(js_name = "icebergTableProfileVersion")]
pub fn iceberg_table_profile_version() -> &'static str {
    umf_core_wire::iceberg_table_binding::PROFILE
}

#[napi(js_name = "icebergSchemaProfileVersion")]
pub fn iceberg_schema_profile_version() -> &'static str {
    umf_core_wire::ICEBERG_SCHEMA_PROFILE
}

#[napi(js_name = "executeDeltaSchemaTableWire")]
pub fn execute_delta_schema_table_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::delta_schema_table::execute_json_with_control(&wire_json, &mut hook))
    } else {
        Ok(umf_core_wire::delta_schema_table::execute_json(&wire_json))
    }
}
#[napi(js_name = "deltaSchemaTableProfileVersion")]
pub fn delta_schema_table_profile_version() -> &'static str {
    umf_core_wire::delta_schema_table::PROFILE
}
#[napi(js_name = "executeDeltaLogWire")]
pub fn execute_delta_log_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::delta_log_binding::execute_json_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::delta_log_binding::execute_json(&wire_json))
    }
}
#[napi(js_name = "deltaLogProfileVersion")]
pub fn delta_log_profile_version() -> &'static str {
    umf_core_wire::delta_log_binding::PROFILE
}

#[napi(js_name = "executeArrowSchemaWire")]
pub fn execute_arrow_schema_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_arrow_schema_wire_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::execute_arrow_schema_wire(&wire_json))
    }
}

#[napi(js_name = "arrowSchemaProfileVersion")]
pub fn arrow_schema_profile_version() -> &'static str {
    umf_core_wire::ARROW_SCHEMA_PROFILE
}

#[napi(js_name = "executeArrowIpcWire")]
pub fn execute_arrow_ipc_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_arrow_ipc_wire_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::execute_arrow_ipc_wire(&wire_json))
    }
}

#[napi(js_name = "arrowIpcProfileVersion")]
pub fn arrow_ipc_profile_version() -> &'static str {
    umf_core_wire::ARROW_IPC_PROFILE
}

#[napi(js_name = "executeParquetCaptureWire")]
pub fn execute_parquet_capture_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_parquet_capture_wire_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::execute_parquet_capture_wire(&wire_json))
    }
}

#[napi(js_name = "parquetCaptureProfileVersion")]
pub fn parquet_capture_profile_version() -> &'static str {
    umf_core_wire::PARQUET_CAPTURE_PROFILE
}

#[napi(js_name = "executeProtobufInspectWire")]
pub fn execute_protobuf_inspect_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_protobuf_inspect_wire_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::execute_protobuf_inspect_wire(&wire_json))
    }
}

#[napi(js_name = "executeArtifactReferencesWire")]
pub fn execute_artifact_references_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(
            umf_core_wire::artifact_references_binding::execute_wire_with_control(
                &wire_json, &mut hook,
            ),
        )
    } else {
        Ok(umf_core_wire::artifact_references_binding::execute_wire(
            &wire_json,
        ))
    }
}

#[napi(js_name = "protobufInspectProfileVersion")]
pub fn protobuf_inspect_profile_version() -> &'static str {
    umf_core_wire::PROTOBUF_INSPECT_PROFILE
}

#[napi(js_name = "executeAvroInspectWire")]
pub fn execute_avro_inspect_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_avro_inspect_wire_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::execute_avro_inspect_wire(&wire_json))
    }
}

#[napi(js_name = "avroInspectProfileVersion")]
pub fn avro_inspect_profile_version() -> &'static str {
    umf_core_wire::AVRO_INSPECT_PROFILE
}

#[napi(js_name = "executeAvroDocumentInspectWire")]
pub fn execute_avro_document_inspect_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_avro_document_inspect_wire_with_control(&wire_json, &mut hook))
    } else {
        Ok(umf_core_wire::execute_avro_document_inspect_wire(
            &wire_json,
        ))
    }
}

#[napi(js_name = "avroDocumentInspectProfileVersion")]
pub fn avro_document_inspect_profile_version() -> &'static str {
    umf_core_wire::AVRO_DOCUMENT_INSPECT_PROFILE
}

#[napi(js_name = "executeAvroCandidateWire")]
pub fn execute_avro_candidate_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_avro_candidate_wire_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::execute_avro_candidate_wire(&wire_json))
    }
}

#[napi(js_name = "avroCandidateProfileVersion")]
pub fn avro_candidate_profile_version() -> &'static str {
    umf_core_wire::AVRO_CANDIDATE_PROFILE
}

#[napi(js_name = "executeJsonSchemaWire")]
pub fn execute_json_schema_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_json_schema_wire_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::execute_json_schema_wire(&wire_json))
    }
}

#[napi(js_name = "jsonSchemaProfileVersion")]
pub fn json_schema_profile_version() -> &'static str {
    umf_core_wire::JSON_SCHEMA_PROFILE
}

#[napi(js_name = "executeDocumentComparisonWire")]
pub fn execute_document_comparison_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_document_comparison_wire_with_control(&wire_json, &mut hook))
    } else {
        Ok(umf_core_wire::execute_document_comparison_wire(&wire_json))
    }
}

#[napi(js_name = "documentComparisonProfile")]
pub fn document_comparison_profile() -> &'static str {
    umf_core_wire::DOCUMENT_COMPARISON_PROFILE
}

#[napi(js_name = "executeAvroFieldsWire")]
pub fn execute_avro_fields_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_avro_fields_wire_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::execute_avro_fields_wire(&wire_json))
    }
}

#[napi(js_name = "executeRecordTypeWire")]
pub fn execute_record_type_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::record_type_binding::execute_wire_with_control(&wire_json, &mut hook))
    } else {
        Ok(umf_core_wire::record_type_binding::execute_wire(&wire_json))
    }
}

#[napi(js_name = "recordTypeBindingProfileVersion")]
pub fn record_type_binding_profile_version() -> &'static str {
    umf_core_wire::record_type_binding::PROFILE
}

#[napi(js_name = "executeAvroCardinalityWire")]
pub fn execute_avro_cardinality_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(
            umf_core_wire::avro_cardinality_binding::execute_wire_with_control(
                &wire_json, &mut hook,
            ),
        )
    } else {
        Ok(umf_core_wire::avro_cardinality_binding::execute_wire(
            &wire_json,
        ))
    }
}
#[napi(js_name = "avroCardinalityBindingProfileVersion")]
pub fn avro_cardinality_binding_profile_version() -> &'static str {
    umf_core_wire::avro_cardinality_binding::PROFILE
}

#[napi(js_name = "executeDbtWire")]
pub fn execute_dbt_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::dbt_binding::execute_wire_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::dbt_binding::execute_wire(&wire_json))
    }
}
#[napi(js_name = "dbtProfileVersion")]
pub fn dbt_profile_version() -> &'static str {
    umf_core_wire::dbt_binding::PROFILE
}

#[napi(js_name = "executeRdfWire")]
pub fn execute_rdf_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::rdf_binding::execute_wire_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::rdf_binding::execute_wire(&wire_json))
    }
}
#[napi(js_name = "rdfProfileVersion")]
pub fn rdf_profile_version() -> &'static str {
    umf_core_wire::rdf_binding::PROFILE
}

#[napi(js_name = "avroFieldsProfileVersion")]
pub fn avro_fields_profile_version() -> &'static str {
    umf_core_wire::AVRO_FIELDS_PROFILE
}

#[napi(js_name = "executeJavascriptNumericWire")]
pub fn execute_javascript_numeric_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(umf_core_wire::execute_javascript_numeric_wire_with_control(
            &wire_json, &mut hook,
        ))
    } else {
        Ok(umf_core_wire::execute_javascript_numeric_wire(&wire_json))
    }
}

#[napi(js_name = "executeSecurityLogicWire")]
pub fn execute_security_logic_wire(
    env: Env,
    wire_json: String,
    control_dispatcher: Option<JsFunction>,
    candidate: Option<bool>,
) -> NapiResult<String> {
    if candidate == Some(true) {
        if control_dispatcher.is_none() {
            return Ok(umf_core_wire::security_logic_binding::execute_candidate_security_logic_wire_default(&wire_json));
        }
        let mut control = control_dispatcher.map(|dispatcher| NodeControl { env, dispatcher });
        return Ok(umf_core_wire::security_logic_binding::execute_candidate_security_logic_wire(
            &wire_json,
            &mut |amount| match &mut control {
                Some(control) => control.check(amount),
                None => Ok(()),
            },
        ));
    }
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(
            umf_core_wire::security_logic_binding::execute_security_logic_wire_with_control(
                &wire_json, &mut hook,
            ),
        )
    } else {
        Ok(umf_core_wire::security_logic_binding::execute_security_logic_wire(&wire_json))
    }
}

#[napi(js_name = "executeSecurityFunctionsWire")]
pub fn execute_security_functions_wire(wire_json: String) -> String {
    umf_core_wire::security_functions_binding::execute_security_functions_wire(&wire_json)
}

#[napi(js_name = "executeSecurityProtectionSourceWire")]
pub fn execute_security_protection_source_wire(wire_json: String) -> String {
    umf_core_wire::security_protection_source_binding::execute_security_protection_source_wire(
        &wire_json,
    )
}

#[napi]
pub fn execute_security_policy_source_wire(wire_json: String) -> String {
    umf_core_wire::security_policy_source_binding::execute_security_policy_source_wire(&wire_json)
}

#[napi(js_name = "executeSecurityDomainsWire")]
pub fn execute_security_domains_wire(wire_json: String) -> String {
    umf_core_wire::security_domains_binding::execute_security_domains_wire(&wire_json)
}

#[napi(js_name = "executeSecurityQueryPropertiesWire")]
pub fn execute_security_query_properties_wire(wire_json: String) -> String {
    umf_core_wire::security_queries_binding::execute_security_queries_wire(&wire_json)
}

#[napi(js_name = "executeSecurityProtectionParametersWire")]
pub fn execute_security_protection_parameters_wire(wire_json: String) -> String {
    umf_core_wire::security_parameters_binding::execute_security_parameters_wire(&wire_json)
}

#[napi(js_name = "securityNotScalar")]
pub fn security_not_scalar(
    env: Env,
    value: String,
    control_dispatcher: Option<JsFunction>,
) -> NapiResult<String> {
    if let Some(dispatcher) = control_dispatcher {
        let mut control = NodeControl { env, dispatcher };
        let mut hook = |amount| control.check(amount);
        Ok(
            umf_core_wire::security_logic_binding::execute_security_not_scalar_with_control(
                &value, &mut hook,
            ),
        )
    } else {
        Ok(umf_core_wire::security_logic_binding::execute_security_not_scalar(&value))
    }
}

pub(crate) struct NodeControl {
    pub(crate) env: Env,
    pub(crate) dispatcher: JsFunction,
}

struct GraphqlNodeControl {
    env: Rc<Env>,
    dispatcher: JsFunction,
}

impl GraphqlNodeControl {
    fn check(&mut self, amount: usize) -> Result<(), EngineError> {
        let amount = self.env.create_double(amount as f64).map_err(|_| {
            EngineError::new(
                "HOST_CONTROL",
                Utf16::default(),
                "Node host control bridge failed",
            )
        })?;
        let response = self
            .dispatcher
            .call(None, &[amount.into_unknown()])
            .map_err(|_| {
                EngineError::new(
                    "HOST_CONTROL",
                    Utf16::default(),
                    "Node host control bridge failed",
                )
            })?;
        let response = response
            .coerce_to_string()
            .and_then(|value| value.into_utf8())
            .and_then(|value| value.as_str().map(str::to_owned))
            .map_err(|_| {
                EngineError::new(
                    "HOST_CONTROL",
                    Utf16::default(),
                    "Node host control bridge failed",
                )
            })?;
        if response.is_empty() {
            return Ok(());
        }
        let result = umf_core_wire::decode(&response, &mut umf_core_wire::transport_context())
            .map_err(|_| {
                EngineError::new(
                    "HOST_CONTROL",
                    Utf16::default(),
                    "Malformed Node host control result",
                )
            })?;
        if matches!(value_field(&result, "ok"), Some(Value::Bool(true))) {
            return Ok(());
        }
        let code = value_field(&result, "code")
            .and_then(value_text)
            .and_then(|text| text.to_utf8().ok())
            .unwrap_or_else(|| "HOST_CONTROL".to_owned());
        let message = value_field(&result, "message")
            .and_then(value_text)
            .cloned()
            .unwrap_or_else(|| Utf16::from("Host control rejected the operation"));
        let path = value_field(&result, "path")
            .and_then(value_text)
            .cloned()
            .unwrap_or_default();
        Err(EngineError::new(code, path, message))
    }
}

impl NodeControl {
    fn check(&mut self, amount: usize) -> Result<(), EngineError> {
        let amount = self.env.create_double(amount as f64).map_err(|_| {
            EngineError::new(
                "HOST_CONTROL",
                Utf16::default(),
                "Node host control bridge failed",
            )
        })?;
        let args = [amount.into_unknown()];
        let response = self
            .dispatcher
            .call(None, &args)
            .map_err(|_| {
                EngineError::new(
                    "HOST_CONTROL",
                    Utf16::default(),
                    "Node host control bridge failed",
                )
            })?
            .coerce_to_string()
            .and_then(|value| value.into_utf8())
            .and_then(|value| value.as_str().map(str::to_owned))
            .map_err(|_| {
                EngineError::new(
                    "HOST_CONTROL",
                    Utf16::default(),
                    "Node host control returned non-text data",
                )
            })?;
        if response.is_empty() {
            return Ok(());
        }
        let result = umf_core_wire::decode(&response, &mut umf_core_wire::transport_context())
            .map_err(|_| {
                EngineError::new(
                    "HOST_CONTROL",
                    Utf16::default(),
                    "Malformed Node host control result",
                )
            })?;
        if matches!(value_field(&result, "ok"), Some(Value::Bool(true))) {
            return Ok(());
        }
        let code = value_field(&result, "code")
            .and_then(value_text)
            .and_then(|text| text.to_utf8().ok())
            .unwrap_or_else(|| "HOST_CONTROL".to_owned());
        let message = value_field(&result, "message")
            .and_then(value_text)
            .cloned()
            .unwrap_or_else(|| Utf16::from("Host control rejected the operation"));
        let path = value_field(&result, "path")
            .and_then(value_text)
            .cloned()
            .unwrap_or_default();
        Err(EngineError::new(code, path, message))
    }
}

/// Opt-in owner for compiled codegen resources. Setup and calls receive
/// separate explicit control callbacks from the JS wrapper.
#[napi]
pub struct RetainedCodegenResourcesRuntime {
    inner: Option<umf_core_wire::CodegenResourcesHandle>,
}

fn retained_codegen_disposed() -> EngineError {
    EngineError::new(
        "RUST_CODEGEN_HANDLE_DISPOSED",
        Utf16::default(),
        "Retained codegen resources have been disposed",
    )
}

#[napi]
impl RetainedCodegenResourcesRuntime {
    #[napi(constructor)]
    pub fn new(
        env: Env,
        setup_wire: String,
        setup_dispatcher: Option<JsFunction>,
    ) -> napi::Result<Self> {
        let inner = if let Some(dispatcher) = setup_dispatcher {
            let mut control = NodeControl { env, dispatcher };
            let mut hook = |amount| control.check(amount);
            umf_core_wire::CodegenResourcesHandle::new_with_control(&setup_wire, &mut hook)
        } else {
            let mut no_control = |_amount| Ok(());
            umf_core_wire::CodegenResourcesHandle::new_with_control(&setup_wire, &mut no_control)
        }
        .map_err(|error| Error::from_reason(umf_core_wire::error_envelope(error)))?;
        Ok(Self { inner: Some(inner) })
    }

    #[napi]
    pub fn dispose(&mut self) {
        self.inner.take();
    }

    #[napi]
    pub fn execute_wire(
        &self,
        env: Env,
        request_wire: String,
        control_dispatcher: Option<JsFunction>,
    ) -> String {
        if let Some(dispatcher) = control_dispatcher {
            let mut control = NodeControl { env, dispatcher };
            let mut hook = |amount| control.check(amount);
            match &self.inner {
                Some(inner) => inner.execute_with_control(&request_wire, &mut hook),
                None => umf_core_wire::error_envelope(retained_codegen_disposed()),
            }
        } else {
            let mut no_control = |_amount| Ok(());
            match &self.inner {
                Some(inner) => inner.execute_with_control(&request_wire, &mut no_control),
                None => umf_core_wire::error_envelope(retained_codegen_disposed()),
            }
        }
    }

    #[napi]
    pub fn execute_host_read_v3_wire(
        &self,
        env: Env,
        request_wire: String,
        _profile: String,
        dispatcher: JsFunction,
        control_dispatcher: Option<JsFunction>,
    ) -> String {
        let control = control_dispatcher
            .map(|dispatcher| Rc::new(RefCell::new(NodeControl { env, dispatcher })));
        let mut host = NodeHostRead {
            env,
            dispatcher,
            control: control.clone(),
            transport_usage: TransportUsage::default(),
        };
        if let Some(control) = control {
            let mut hook = |amount| control.borrow_mut().check(amount);
            match &self.inner {
                Some(inner) => {
                    inner.execute_host_read_v3_with_control(&request_wire, &mut host, &mut hook)
                }
                None => umf_core_wire::error_envelope(retained_codegen_disposed()),
            }
        } else {
            let mut no_control = |_amount| Ok(());
            match &self.inner {
                Some(inner) => inner.execute_host_read_v3_with_control(
                    &request_wire,
                    &mut host,
                    &mut no_control,
                ),
                None => umf_core_wire::error_envelope(retained_codegen_disposed()),
            }
        }
    }
}

/// Opt-in owner for compiled Arrow schema grammar/resources. Control
/// callbacks are used only during construction or an individual call.
#[napi]
pub struct ArrowSchemaResourcesRuntime {
    inner: Option<umf_core_wire::ArrowSchemaResourcesHandle>,
}

fn arrow_schema_disposed() -> EngineError {
    EngineError::new(
        "RUST_ARROW_SCHEMA_HANDLE_DISPOSED",
        Utf16::default(),
        "Arrow schema resources have been disposed",
    )
}

#[napi]
impl ArrowSchemaResourcesRuntime {
    #[napi(constructor)]
    pub fn new(
        env: Env,
        setup_wire: String,
        setup_dispatcher: Option<JsFunction>,
    ) -> napi::Result<Self> {
        let inner = if let Some(dispatcher) = setup_dispatcher {
            let mut control = NodeControl { env, dispatcher };
            let mut hook = |amount| control.check(amount);
            umf_core_wire::ArrowSchemaResourcesHandle::new_with_control(&setup_wire, &mut hook)
        } else {
            let mut no_control = |_amount| Ok(());
            umf_core_wire::ArrowSchemaResourcesHandle::new_with_control(
                &setup_wire,
                &mut no_control,
            )
        }
        .map_err(|error| Error::from_reason(umf_core_wire::error_envelope(error)))?;
        Ok(Self { inner: Some(inner) })
    }

    #[napi]
    pub fn dispose(&mut self) {
        self.inner.take();
    }

    #[napi]
    pub fn execute_wire(
        &self,
        env: Env,
        request_wire: String,
        control_dispatcher: Option<JsFunction>,
    ) -> String {
        if let Some(dispatcher) = control_dispatcher {
            let mut control = NodeControl { env, dispatcher };
            let mut hook = |amount| control.check(amount);
            match &self.inner {
                Some(inner) => inner.execute_with_control(&request_wire, &mut hook),
                None => umf_core_wire::error_envelope(arrow_schema_disposed()),
            }
        } else {
            let mut no_control = |_amount| Ok(());
            match &self.inner {
                Some(inner) => inner.execute_with_control(&request_wire, &mut no_control),
                None => umf_core_wire::error_envelope(arrow_schema_disposed()),
            }
        }
    }
}

struct NodeHostRead {
    env: Env,
    dispatcher: JsFunction,
    control: Option<Rc<RefCell<NodeControl>>>,
    transport_usage: TransportUsage,
}

impl umf_core_wire::PythonClientHostReadV3 for NodeHostRead {
    fn read(&mut self, event: &str, argument: Option<&str>) -> Result<Value, EngineError> {
        let descriptor_text = self.call_host_dispatcher(event, argument)?;
        let descriptor = umf_core_wire::host_response_frames::HostReadResponseDescriptor::parse(
            &descriptor_text,
        )
        .map_err(|_| {
            host_read_frame_error("Node host-read dispatcher returned invalid descriptor")
        })?;
        let tokens = descriptor
            .tagged_wire_token_count()
            .map_err(|_| host_read_frame_error("Node host-read response accounting overflowed"))?;
        self.charge_host_response(tokens)?;
        let value = match descriptor {
            umf_core_wire::host_response_frames::HostReadResponseDescriptor::Null => Value::Null,
            umf_core_wire::host_response_frames::HostReadResponseDescriptor::Bool(value) => {
                Value::Bool(value)
            }
            umf_core_wire::host_response_frames::HostReadResponseDescriptor::Abort => {
                Value::Object(vec![(
                    Utf16::from("kind"),
                    Value::String(Utf16::from("umf.host-abort/3")),
                )])
            }
            umf_core_wire::host_response_frames::HostReadResponseDescriptor::ResourceLimit {
                path,
            } => {
                return Err(EngineError::new(
                    "RESOURCE_LIMIT",
                    Utf16::from(path),
                    "V4 host-read resource limit exceeded",
                ));
            }
            umf_core_wire::host_response_frames::HostReadResponseDescriptor::String {
                token,
                units,
            } => Value::String(self.read_host_string(token, units)?),
            umf_core_wire::host_response_frames::HostReadResponseDescriptor::StringArray {
                token,
                items,
                units,
            } => {
                let mut values = Vec::new();
                values
                    .try_reserve(items)
                    .map_err(|_| host_read_frame_error("Node host-read array allocation failed"))?;
                let mut observed_units = 0usize;
                for index in 0..items {
                    let argument = format!("{token}:{index}");
                    let item =
                        self.call_host_dispatcher(HOST_READ_ARRAY_ITEM_EVENT, Some(&argument))?;
                    let descriptor =
                        umf_core_wire::host_response_frames::HostReadResponseDescriptor::parse(
                            &item,
                        )
                        .map_err(|_| {
                            host_read_frame_error("Node host-read array descriptor was invalid")
                        })?;
                    let umf_core_wire::host_response_frames::HostReadResponseDescriptor::String {
                        token,
                        units: item_units,
                    } = descriptor
                    else {
                        return Err(host_read_frame_error(
                            "Node host-read array item was not a string",
                        ));
                    };
                    observed_units = observed_units.checked_add(item_units).ok_or_else(|| {
                        host_read_frame_error("Node host-read array length overflowed")
                    })?;
                    if observed_units > units {
                        return Err(host_read_frame_error(
                            "Node host-read array exceeded declared unit count",
                        ));
                    }
                    values.push(Value::String(self.read_host_string(token, item_units)?));
                }
                if umf_core_wire::host_response_frames::verify_string_array_units(
                    units,
                    observed_units,
                )
                .is_err()
                {
                    return Err(host_read_frame_error(
                        "Node host-read array length did not match descriptor",
                    ));
                }
                Value::Array(values)
            }
        };
        self.admit_host_response(value)
    }
}

impl NodeHostRead {
    fn call_host_dispatcher(
        &self,
        event: &str,
        argument: Option<&str>,
    ) -> Result<String, EngineError> {
        let event = self
            .env
            .create_string(event)
            .map_err(|_| host_read_frame_error("Node host-read bridge failed"))?;
        let argument = match argument {
            Some(argument) => self
                .env
                .create_string(argument)
                .map(|value| value.into_unknown()),
            None => self.env.get_undefined().map(|value| value.into_unknown()),
        }
        .map_err(|_| host_read_frame_error("Node host-read bridge failed"))?;
        let args = [event.into_unknown(), argument];
        let output = self
            .dispatcher
            .call(None, &args)
            .map_err(|_| host_read_frame_error("Node host-read bridge failed"))?;
        if output
            .get_type()
            .map_err(|_| host_read_frame_error("Node host-read bridge failed"))?
            != ValueType::String
        {
            return Err(host_read_frame_error(
                "Node host-read dispatcher returned non-text data",
            ));
        }
        let output: JsString = unsafe { output.cast() };
        let utf8 = output
            .into_utf8()
            .map_err(|_| host_read_frame_error("Node host-read descriptor was invalid"))?;
        utf8.as_str()
            .map(str::to_owned)
            .map_err(|_| host_read_frame_error("Node host-read descriptor was invalid"))
    }

    fn read_host_string(&self, token: u64, total_units: usize) -> Result<Utf16, EngineError> {
        use umf_core_wire::host_response_frames::HostReadStringFrames;
        let mut frames = HostReadStringFrames::new(token, total_units)
            .map_err(|_| host_read_frame_error("Node host-read frame header was invalid"))?;
        while let Some((token, offset, maximum)) = frames.request() {
            let argument = format!("{token}:{offset}:{maximum}");
            let frame = self.call_host_dispatcher(HOST_READ_FRAME_EVENT, Some(&argument))?;
            frames
                .append_ascii_frame(&frame)
                .map_err(|_| host_read_frame_error("Node host-read frame was invalid"))?;
        }
        frames
            .finish()
            .map_err(|_| host_read_frame_error("Node host-read frames were incomplete"))
    }

    fn charge_host_response(&mut self, tokens: usize) -> Result<(), EngineError> {
        if let Some(control) = self.control.clone() {
            let mut hook = |amount| control.borrow_mut().check(amount);
            let mut context = umf_core_wire::transport_context().with_host_control(&mut hook);
            self.transport_usage.seed(&mut context);
            let result = context.charge_work(tokens, Utf16::default());
            self.transport_usage.capture(&context);
            result
        } else {
            let mut context = umf_core_wire::transport_context();
            self.transport_usage.seed(&mut context);
            let result = context.charge_work(tokens, Utf16::default());
            self.transport_usage.capture(&context);
            result
        }
    }

    fn admit_host_response(&mut self, value: Value) -> Result<Value, EngineError> {
        if let Some(control) = self.control.clone() {
            let mut hook = |amount| control.borrow_mut().check(amount);
            let mut context = umf_core_wire::transport_context().with_host_control(&mut hook);
            self.transport_usage.seed(&mut context);
            let result = copy_json(&value, &mut context);
            self.transport_usage.capture(&context);
            result
        } else {
            let mut context = umf_core_wire::transport_context();
            self.transport_usage.seed(&mut context);
            let result = copy_json(&value, &mut context);
            self.transport_usage.capture(&context);
            result
        }
    }
}

fn host_read_frame_error(message: &str) -> EngineError {
    EngineError::new("HOST_READ_BRIDGE", Utf16::default(), message)
}

pub(crate) struct NodeCapabilities {
    pub(crate) env: Env,
    pub(crate) dispatcher: JsFunction,
}

impl NodeCapabilities {
    fn dispatch(&mut self, token: u64, wire: &str) -> std::result::Result<Vec<Diagnostic>, Utf16> {
        let token = self
            .env
            .create_uint32(
                u32::try_from(token)
                    .map_err(|_| Utf16::from("Callback token exceeds the Node bridge range"))?,
            )
            .map_err(|_| Utf16::from("Node callback bridge failed"))?;
        let input = self
            .env
            .create_string(&wire)
            .map_err(|_| Utf16::from("Node callback bridge failed"))?;
        let args = [token.into_unknown(), input.into_unknown()];
        let output = self
            .dispatcher
            .call(None, &args)
            .map_err(|_| Utf16::from("Node callback bridge failed"))?;
        let output = output
            .coerce_to_string()
            .and_then(|value| value.into_utf8())
            .and_then(|value| value.as_str().map(str::to_owned))
            .map_err(|_| Utf16::from("Node callback bridge returned a non-text result"))?;
        let decoded = umf_core_wire::decode(&output, &mut umf_core_wire::transport_context())
            .map_err(|error| error.message)?;
        let ok = match value_field(&decoded, "ok") {
            Some(Value::Bool(value)) => *value,
            _ => return Err(Utf16::from("Malformed Node callback result")),
        };
        if !ok {
            return Err(value_field(&decoded, "message")
                .and_then(value_text)
                .cloned()
                .unwrap_or_else(|| Utf16::from("Node callback failed")));
        }
        let Some(Value::Array(items)) = value_field(&decoded, "diagnostics") else {
            return Err(Utf16::from("Node callback diagnostics must be an array"));
        };
        items
            .iter()
            .map(|item| {
                let code = value_field(item, "code")
                    .and_then(value_text)
                    .cloned()
                    .ok_or_else(|| Utf16::from("Node callback diagnostic code must be text"))?;
                let path = value_field(item, "path")
                    .and_then(value_text)
                    .cloned()
                    .ok_or_else(|| Utf16::from("Node callback diagnostic path must be text"))?;
                let message = value_field(item, "message")
                    .and_then(value_text)
                    .cloned()
                    .ok_or_else(|| Utf16::from("Node callback diagnostic message must be text"))?;
                let severity = match value_field(item, "severity")
                    .and_then(value_text)
                    .and_then(|value| value.to_utf8().ok())
                    .as_deref()
                {
                    Some("error") => Severity::Error,
                    Some("warning") => Severity::Warning,
                    _ => {
                        return Err(Utf16::from(
                            "Node callback severity must be error or warning",
                        ));
                    }
                };
                Ok(Diagnostic {
                    code,
                    path,
                    message,
                    severity,
                    python_source_path: false,
                    python_text_origin: None,
                })
            })
            .collect()
    }
}

impl Capabilities for NodeCapabilities {
    fn validate_extension(
        &mut self,
        token: u64,
        payload: &Value,
        context: &SemanticContext,
    ) -> std::result::Result<Vec<Diagnostic>, Utf16> {
        let mut ctx = umf_core_wire::transport_context();
        let wire = umf_core_wire::encode_callback_request(
            payload,
            &context.document,
            &context.path,
            &context.scope,
            &mut ctx,
        )
        .map_err(|error| error.message)?;
        self.dispatch(token, &wire)
    }

    fn validate_extension_with_context(
        &mut self,
        token: u64,
        payload: &Value,
        context: &SemanticContext,
        ctx: &mut Context<'_>,
    ) -> std::result::Result<Vec<Diagnostic>, CapabilityError> {
        let wire = umf_core_wire::encode_callback_request(
            payload,
            &context.document,
            &context.path,
            &context.scope,
            ctx,
        )
        .map_err(CapabilityError::Engine)?;
        self.dispatch(token, &wire).map_err(CapabilityError::Host)
    }
}

fn value_field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(fields) => fields
            .iter()
            .find(|(name, _)| name == &Utf16::from(key))
            .map(|(_, value)| value),
        _ => None,
    }
}
fn value_text(value: &Value) -> Option<&Utf16> {
    match value {
        Value::String(value) => Some(value),
        _ => None,
    }
}

const TYPESPEC_SESSION_PROFILE: &str = "umf.typespec-source-wire/1";

#[napi]
pub struct TypeSpecSession {
    inner: std::sync::Mutex<umf_core_wire::typespec_binding::Session>,
}

#[napi]
impl TypeSpecSession {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self {
            inner: std::sync::Mutex::new(umf_core_wire::typespec_binding::Session::new()),
        }
    }
    #[napi(js_name = "profileVersion")]
    pub fn profile_version(&self) -> String {
        TYPESPEC_SESSION_PROFILE.to_owned()
    }
    #[napi(js_name = "executeTypeSpecSessionWire")]
    pub fn execute_wire(
        &self,
        env: Env,
        wire_json: String,
        control_dispatcher: Option<JsFunction>,
    ) -> String {
        let Ok(mut inner) = self.inner.try_lock() else {
            return umf_core_wire::typespec_binding::busy_session_envelope();
        };
        if let Some(dispatcher) = control_dispatcher {
            let mut control = NodeControl { env, dispatcher };
            let mut hook = |amount| control.check(amount);
            umf_core_wire::typespec_binding::execute_wire_with_session(
                &mut inner, &wire_json, &mut hook,
            )
        } else {
            let mut no_control = |_amount| Ok(());
            umf_core_wire::typespec_binding::execute_wire_with_session(
                &mut inner,
                &wire_json,
                &mut no_control,
            )
        }
    }
}

const SMITHY_SESSION_PROFILE: &str = "umf.smithy-native-wire/1";

#[napi]
pub struct SmithySession {
    inner: std::sync::Mutex<umf_core_wire::smithy_binding::Session>,
}

#[napi]
impl SmithySession {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self {
            inner: std::sync::Mutex::new(umf_core_wire::smithy_binding::Session::new()),
        }
    }
    #[napi(js_name = "profileVersion")]
    pub fn profile_version(&self) -> String {
        SMITHY_SESSION_PROFILE.to_owned()
    }
    #[napi(js_name = "executeSmithySessionWire")]
    pub fn execute_wire(
        &self,
        env: Env,
        wire_json: String,
        control_dispatcher: Option<JsFunction>,
    ) -> String {
        let Ok(mut inner) = self.inner.try_lock() else {
            return umf_core_wire::smithy_binding::busy_session_envelope();
        };
        if let Some(dispatcher) = control_dispatcher {
            let mut control = NodeControl { env, dispatcher };
            let mut hook = |amount| control.check(amount);
            umf_core_wire::smithy_binding::execute_wire_with_session(
                &mut inner, &wire_json, &mut hook,
            )
        } else {
            let mut no_control = |_amount| Ok(());
            umf_core_wire::smithy_binding::execute_wire_with_session(
                &mut inner,
                &wire_json,
                &mut no_control,
            )
        }
    }
}

const ACTION_PLAN_PROFILE: &str = "umf.actions-plan-wire/1";

#[napi]
pub struct ActionPlanSession {
    inner: std::sync::Mutex<umf_core_wire::action_plan_binding::Session>,
}

#[napi]
impl ActionPlanSession {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self {
            inner: std::sync::Mutex::new(umf_core_wire::action_plan_binding::Session::new()),
        }
    }

    #[napi(js_name = "profileVersion")]
    pub fn profile_version(&self) -> String {
        ACTION_PLAN_PROFILE.to_owned()
    }

    #[napi(js_name = "executeActionPlanSessionWire")]
    pub fn execute_wire(
        &self,
        env: Env,
        wire_json: String,
        control_dispatcher: Option<JsFunction>,
    ) -> String {
        let Ok(mut inner) = self.inner.try_lock() else {
            return umf_core_wire::action_plan_binding::busy_session_envelope();
        };
        if let Some(dispatcher) = control_dispatcher {
            let mut control = NodeControl { env, dispatcher };
            let mut hook = |amount| control.check(amount);
            umf_core_wire::action_plan_binding::execute_wire_with_session(
                &mut inner, &wire_json, &mut hook,
            )
        } else {
            let mut no_control = |_amount| Ok(());
            umf_core_wire::action_plan_binding::execute_wire_with_session(
                &mut inner,
                &wire_json,
                &mut no_control,
            )
        }
    }
}

const SECURITY_READ_REGISTRATION_PROFILE: &str = "umf.security-read-registration/1";

#[napi]
pub struct SecurityReadRegistrationSession {
    inner: std::sync::Mutex<umf_core_wire::security_read_registration_binding::Session>,
}

#[napi]
impl SecurityReadRegistrationSession {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self {
            inner: std::sync::Mutex::new(
                umf_core_wire::security_read_registration_binding::Session::new(),
            ),
        }
    }

    #[napi(js_name = "profileVersion")]
    pub fn profile_version(&self) -> String {
        SECURITY_READ_REGISTRATION_PROFILE.to_owned()
    }

    #[napi(js_name = "executeSecurityReadRegistrationWire")]
    pub fn execute_wire(&self, wire_json: String) -> String {
        match self.inner.try_lock() {
            Ok(mut session) => {
                let mut no_control = |_amount| Ok(());
                umf_core_wire::security_read_registration_binding::execute_security_read_registration_wire_with_session(
                    &mut session,
                    &wire_json,
                    &mut no_control,
                )
            }
            Err(_) => umf_core_wire::security_read_registration_binding::busy_session_envelope(),
        }
    }
}

const SECURITY_AUTHORITY_GUARD_PROFILE: &str = "umf.security-authority-guard/1";

#[napi]
pub struct SecurityAuthorityGuardSession {
    inner: std::sync::Mutex<umf_core_wire::security_authority_guard_binding::Session>,
}

#[napi]
impl SecurityAuthorityGuardSession {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self {
            inner: std::sync::Mutex::new(
                umf_core_wire::security_authority_guard_binding::Session::new(),
            ),
        }
    }
    #[napi(js_name = "profileVersion")]
    pub fn profile_version(&self) -> String {
        SECURITY_AUTHORITY_GUARD_PROFILE.to_owned()
    }
    #[napi(js_name = "executeSecurityAuthorityGuardWire")]
    pub fn execute_wire(&self, wire_json: String) -> String {
        match self.inner.try_lock() {
            Ok(mut session) => umf_core_wire::security_authority_guard_binding::execute_security_authority_guard_wire_with_session(&mut session, &wire_json),
            Err(_) => umf_core_wire::security_authority_guard_binding::busy_session_envelope(),
        }
    }
}
