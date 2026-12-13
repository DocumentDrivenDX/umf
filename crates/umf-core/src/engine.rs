// SPDX-License-Identifier: MIT OR Apache-2.0
use crate::{
    constraints::{execute_constraints_admitted, prepare_program, PreparedProgram},
    context::Context,
    error::{Diagnostic, EngineError, Severity, Validation},
    literal_policy::{prepare_policy, PreparedPolicy},
    registry::Registry,
    schema::{CompiledSchema, SchemaResources},
    value::{copy_json, Utf16, Value},
};
pub use crate::resource_set::{OwnedResourceSet, ResourceSet};
use std::{
    collections::{BTreeSet, VecDeque},
    sync::{Arc, Mutex},
};
#[derive(Clone, Debug)]
pub struct SemanticContext {
    pub document: Value,
    /// Source-preserving Python view when validation entered through the
    /// Python compatibility API. Core callbacks continue to use `document`.
    pub source_document: Option<Arc<crate::python_value::PythonConsumerValue>>,
    pub source_payload: Option<Arc<crate::python_value::PythonConsumerValue>>,
    pub path: Utf16,
    pub scope: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum CapabilityError {
    Host(Utf16),
    HostPython {
        message: Utf16,
        source: crate::python_value::PyText,
    },
    Engine(EngineError),
}
pub trait Capabilities {
    fn validate_extension(
        &mut self,
        token: u64,
        payload: &Value,
        context: &SemanticContext,
    ) -> Result<Vec<Diagnostic>, Utf16>;

    /// Context-aware callback path for bindings that must meter serialization
    /// or host-value materialization. Resource failures remain operation
    /// errors instead of becoming ordinary model diagnostics.
    fn validate_extension_with_context(
        &mut self,
        token: u64,
        payload: &Value,
        context: &SemanticContext,
        _ctx: &mut Context<'_>,
    ) -> Result<Vec<Diagnostic>, CapabilityError> {
        self.validate_extension(token, payload, context)
            .map_err(CapabilityError::Host)
    }

    /// Borrow the source-preserving Python document when the engine is using
    /// its compatibility carrier. Ordinary implementations return `None`.
    fn python_source_document(&self) -> Option<&crate::python_value::PythonConsumerValue> {
        None
    }
}
enum EngineInput<'o>{Raw(ResourceSet),Owned(OwnedResourceSet,&'o crate::value::OwnedCoreOperation)}
#[derive(Clone,Debug)]
enum EngineResources { Owned(ResourceSet), Admitted(Arc<ResourceSet>) }
impl std::ops::Deref for EngineResources {
    type Target=ResourceSet;
    fn deref(&self)->&ResourceSet {match self{Self::Owned(v)=>v,Self::Admitted(v)=>v}}
}
#[derive(Clone, Debug)]
pub struct Engine {
    resources: EngineResources,
    core: CompiledSchema,
    reference: CompiledSchema,
    package: CompiledSchema,
    program: PreparedProgram,
    policy: PreparedPolicy,
    pub(crate) key_tuple_schema: Arc<std::sync::OnceLock<crate::resource_cache::Fixed<CompiledSchema>>>,
    pub(crate) key_tuple_schema_ordinary: Arc<std::sync::OnceLock<crate::resource_cache::Fixed<CompiledSchema>>>,
    wire_registries: Arc<Mutex<VecDeque<WireRegistryEntry>>>,
}

#[derive(Debug)]
struct WireRegistryEntry {
    key: Box<str>,
    registry: Arc<WireRegistry>,
    estimated_bytes: usize,
}

/// Result of binding-owned registry admission. Native token identities come
/// from the request bytes. Host callbacks are provided afresh on every call.
#[doc(hidden)]
#[derive(Debug)]
pub struct WireRegistry {
    pub registry: Registry,
    pub native_tokens: BTreeSet<u64>,
    pub admission_work: u64,
}

impl Engine {
    // The engine reserves this full allowance for each retained schema.
    const WIRE_SCHEMA_LOOKUP_BUDGET: usize = 1024 * 1024;

    // Leave headroom under the retained-memory target for estimating compiled schemas.
    const WIRE_REGISTRY_BUDGET: usize = 24 * 1024 * 1024;

    // Retained wire requests share the same immutable engine resources. The
    // cache lock covers only byte comparisons and publication, never admission
    // or invocation of a host callback.
    #[doc(hidden)]
    pub fn cached_wire_registry(&self, bytes: &str) -> Option<Arc<WireRegistry>> {
        let cache = self
            .wire_registries
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        cache
            .iter()
            .find(|entry| entry.key.as_ref() == bytes)
            .map(|entry| Arc::clone(&entry.registry))
    }

    #[doc(hidden)]
    pub fn cache_wire_registry(
        &self,
        bytes: &str,
        registry: &Arc<WireRegistry>,
        estimated_bytes: usize,
    ) {
        const CAPACITY: usize = 4;
        let schemas = registry.registry.entries();
        let estimated_bytes = estimated_bytes.saturating_add(
            schemas.len().saturating_mul(Self::WIRE_SCHEMA_LOOKUP_BUDGET),
        );
        if estimated_bytes > Self::WIRE_REGISTRY_BUDGET {
            return;
        }
        let limit = Self::WIRE_SCHEMA_LOOKUP_BUDGET;
        if !schemas.iter().all(|entry| entry.schema().lookup_caches_fit(limit))
            || !schemas.iter().all(|entry| entry.schema().limit_lookup_caches(limit)) {
            return;
        }
        let mut evicted = Vec::new();
        {
            let mut cache = self
                .wire_registries
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if cache.iter().any(|entry| entry.key.as_ref() == bytes) {
                return;
            }
            let mut total = estimated_bytes
                + cache.iter().map(|entry| entry.estimated_bytes).sum::<usize>();
            while cache.len() == CAPACITY || total > Self::WIRE_REGISTRY_BUDGET {
                let entry = cache.pop_front().expect("registry budget includes an existing entry");
                total -= entry.estimated_bytes;
                evicted.push(entry);
            }
            cache.push_back(WireRegistryEntry {
                key: bytes.into(),
                registry: Arc::clone(registry),
                estimated_bytes,
            });
        }
        drop(evicted);
    }
}

struct SourceCapabilities<'a> {
    inner: &'a mut dyn Capabilities,
    source_document: Arc<crate::python_value::PythonConsumerValue>,
}
impl Capabilities for SourceCapabilities<'_> {
    fn python_source_document(&self) -> Option<&crate::python_value::PythonConsumerValue> {
        Some(&self.source_document)
    }
    fn validate_extension(
        &mut self,
        token: u64,
        payload: &Value,
        context: &SemanticContext,
    ) -> Result<Vec<Diagnostic>, Utf16> {
        let mut source_context = SemanticContext {
            document: context.document.clone(),
            source_document: None,
            source_payload: None,
            path: context.path.clone(),
            scope: context.scope.clone(),
        };
        source_context.source_document = Some(Arc::clone(&self.source_document));
        self.inner
            .validate_extension(token, payload, &source_context)
    }

    fn validate_extension_with_context(
        &mut self,
        token: u64,
        payload: &Value,
        context: &SemanticContext,
        ctx: &mut Context<'_>,
    ) -> Result<Vec<Diagnostic>, CapabilityError> {
        let source_payload = self
            .source_document
            .pointer_get(&context.path, ctx)
            .map_err(CapabilityError::Engine)?
            .map(|payload| payload.snapshot_with_context(ctx))
            .transpose()
            .map_err(CapabilityError::Engine)?
            .map(Arc::new);
        let document = copy_json(&context.document, ctx).map_err(CapabilityError::Engine)?;
        ctx.charge_work(
            context.path.len().saturating_add(context.scope.len()),
            context.path.clone(),
        )
        .map_err(CapabilityError::Engine)?;
        let source_context = SemanticContext {
            document,
            source_document: Some(Arc::clone(&self.source_document)),
            source_payload,
            path: context.path.clone(),
            scope: context.scope.clone(),
        };
        self.inner
            .validate_extension_with_context(token, payload, &source_context, ctx)
    }
}
fn k(s: &str) -> Utf16 {
    Utf16::from(s)
}
fn as_utf16(value: &Value) -> Option<&Utf16> {
    match value {
        Value::String(text) => Some(text),
        _ => None,
    }
}
fn object(fields: Vec<(&str, Value)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(name, value)| (k(name), value))
            .collect(),
    )
}
fn get<'a>(v: &'a Value, n: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.iter().find(|(x, _)| x.equals_str(n)).map(|(_, v)| v),
        _ => None,
    }
}
fn resource_id(v: &Value) -> Option<&Utf16> {
    get(v, "$id").and_then(|v| match v {
        Value::String(s) => Some(s),
        _ => None,
    })
}
fn is_model_admission_error(code: &str) -> bool {
    matches!(
        code,
        "NUMBER" | "PYTHON_SCHEMA_SOURCE_UNREPRESENTABLE" | "VALUE_INVALID"
    )
}
fn numeric_context_refusal_with_code(code: &str, message: &str) -> Validation {
    Validation {
        valid: false,
        complete: false,
        diagnostics: vec![Diagnostic {
            code: Utf16::from(code),
            path: Utf16::default(),
            python_source_path: false,
            message: Utf16::from(message),
            severity: Severity::Error,
            python_text_origin: None,
        }],
    }
}
fn field_value_refusal(code: &str, message: &str, path: &str) -> Validation {
    field_value_refusal_utf16(code, Utf16::from(message), Utf16::from(path))
}
fn field_value_refusal_utf16(code: &str, message: Utf16, path: Utf16) -> Validation {
    Validation {
        valid: false,
        complete: false,
        diagnostics: vec![Diagnostic {
            code: Utf16::from(code),
            path,
            python_source_path: false,
            message,
            severity: Severity::Error,
            python_text_origin: None,
        }],
    }
}
fn field_value_error(error: EngineError) -> Result<Validation, EngineError> {
    if error.is_control_failure() || !is_model_admission_error(&error.code) {
        return Err(error);
    }
    Ok(Validation {
        valid: false,
        complete: false,
        diagnostics: vec![Diagnostic {
            code: Utf16::from(error.code),
            path: error.path,
            python_source_path: false,
            message: error.message,
            severity: Severity::Error,
            python_text_origin: None,
        }],
    })
}

fn core_field_identity_refusal(identity: &Value) -> Option<Validation> {
    let Value::Object(fields) = identity else {
        return Some(field_value_refusal(
            "CORE_SCHEMA_PROPERTIES",
            "Expected object",
            "/identity",
        ));
    };
    for (name, _) in fields {
        if name != &k("module") && name != &k("element") {
            let mut path = "/identity/".encode_utf16().collect::<Vec<_>>();
            path.extend(name.units());
            let mut message = "Unknown relevant qualifier: "
                .encode_utf16()
                .collect::<Vec<_>>();
            message.extend(name.units());
            return Some(field_value_refusal_utf16(
                "CORE_SCHEMA_PROPERTY_UNKNOWN",
                Utf16::new(message),
                Utf16::new(path),
            ));
        }
    }
    None
}
struct FieldValueNoCapabilities;
impl Capabilities for FieldValueNoCapabilities {
    fn validate_extension(
        &mut self,
        _: u64,
        _: &Value,
        _: &SemanticContext,
    ) -> Result<Vec<Diagnostic>, Utf16> {
        Ok(Vec::new())
    }
}
impl Engine {
    /// Compare a caller-supplied retained-dispatch resource witness while
    /// charging every visited value and object key to the current operation.
    pub fn matches_resource_values_with_context(
        &self,
        core_schema: &Value,
        reference_schema: &Value,
        package_schema: &Value,
        constraints: &Value,
        domain_policy: &Value,
        ctx: &mut Context<'_>,
    ) -> Result<bool, EngineError> {
        Ok(resource_values_equal(&self.resources.core_schema, core_schema, ctx)?
            && resource_values_equal(&self.resources.reference_schema, reference_schema, ctx)?
            && resource_values_equal(&self.resources.package_schema, package_schema, ctx)?
            && resource_values_equal(&self.resources.constraints, constraints, ctx)?
            && resource_values_equal(&self.resources.domain_policy, domain_policy, ctx)?)
    }
    /// Resolve a declared core Field default without mutating its source.
    /// This is the Rust-owned CONTRACT-049 operation used by the opt-in
    /// model binding; missing and present-null remain distinct states.
    pub fn resolve_core_default_public(
        &self,
        source: &Value,
        identity: &Value,
        state: &Value,
        ctx: &mut Context<'_>,
    ) -> Result<Value, EngineError> {
        let identity = copy_json(identity, ctx)?;
        let state = copy_json(state, ctx)?;
        crate::schema_properties::preflight_core_default_operands(&identity, &state, ctx)?;
        let source = copy_json(source, ctx)?;
        self.resolve_core_default_after_preflight(source, identity, state, ctx)
    }

    /// Run default semantics on admitted operands after the staged state and
    /// relevant identity checks have passed. This avoids a second source copy
    /// in the raw host-object route.
    pub(crate) fn resolve_core_default_after_preflight(
        &self,
        source: Value,
        identity: Value,
        state: Value,
        ctx: &mut Context<'_>,
    ) -> Result<Value, EngineError> {
        let properties_error = |message: &str, path: &str| {
            EngineError::new("CORE_SCHEMA_PROPERTIES", Utf16::from(path), message)
        };
        let unknown = |name: &Utf16, base: &str| {
            let mut path = base.encode_utf16().collect::<Vec<_>>();
            path.extend(name.units());
            let mut message = "Unknown relevant qualifier: "
                .encode_utf16()
                .collect::<Vec<_>>();
            message.extend(name.units());
            EngineError::new(
                "CORE_SCHEMA_PROPERTY_UNKNOWN",
                Utf16::new(path),
                Utf16::new(message),
            )
        };
        let Value::Object(_) = &state else {
            return Err(properties_error("Expected object", "/state"));
        };
        let state_name = get(&state, "state").and_then(as_utf16);
        let missing = state_name == Some(&Utf16::from("missing"));
        let Value::Object(identity_fields) = &identity else {
            return Err(properties_error("Expected object", "/identity"));
        };
        let module_id = get(&identity, "module").and_then(as_utf16);
        let element_id = get(&identity, "element").and_then(as_utf16);

        // Source is already admitted. The predecessor validates it before
        // identity cardinality and nonempty checks.
        if get(&source, "umf") != Some(&Value::string_utf8("0.10.0")) {
            return Err(properties_error(
                "Expected valid current 0.10.0 envelope",
                "",
            ));
        }
        let mut capabilities = FieldValueNoCapabilities;
        let document_validation =
            self.validate_document(&source, &Registry::default(), &mut capabilities, ctx)?;
        if !document_validation.valid {
            return Err(properties_error(
                "Expected valid current 0.10.0 envelope",
                "",
            ));
        }
        if identity_fields.len() != 2 {
            return Err(properties_error("Explicit identity required", ""));
        }
        let module_id = module_id
            .filter(|value| !value.is_empty())
            .ok_or_else(|| properties_error("Nonempty module ID required", ""))?;

        let module_index = match get(&source, "modules") {
            Some(Value::Array(modules)) => {
                let mut found = None;
                for (index, module) in modules.iter().enumerate() {
                    ctx.charge_work(1, Utf16::default())?;
                    if get(module, "id").and_then(as_utf16) == Some(module_id) {
                        found = Some((index, module));
                        break;
                    }
                }
                found
            }
            _ => None,
        }
        .ok_or_else(|| properties_error("Module not found", ""))?;
        let (module_index, module) = module_index;
        let element_id = element_id
            .filter(|value| !value.is_empty())
            .ok_or_else(|| properties_error("Nonempty element ID required", ""))?;
        let element = match get(module, "elements") {
            Some(Value::Array(elements)) => {
                let mut found = None;
                for (index, element) in elements.iter().enumerate() {
                    ctx.charge_work(1, Utf16::default())?;
                    if get(element, "id").and_then(as_utf16) == Some(element_id) {
                        found = Some((index, element));
                        break;
                    }
                }
                found
            }
            _ => None,
        }
        .ok_or_else(|| properties_error("Element not found", ""))?;
        let (element_index, field) = element;
        if get(field, "kind") != Some(&Value::string_utf8("field")) {
            return Err(properties_error("Default target must be a Field", ""));
        }
        let declaration = get(field, "default");
        if let Some(Value::Object(members)) = declaration {
            let default_path = format!("/modules/{module_index}/elements/{element_index}/default/");
            for (key, _) in members {
                if key != &k("value") && key != &k("on") {
                    ctx.charge_text(
                        key.len().saturating_mul(2).saturating_add(64),
                        Utf16::from("/default"),
                    )?;
                    return Err(unknown(key, &default_path));
                }
            }
        }
        let apply = declaration.is_some_and(|default| {
            let on = get(default, "on").and_then(as_utf16);
            if missing {
                on == Some(&Utf16::from("missing")) || on == Some(&Utf16::from("missing-or-null"))
            } else {
                get(&state, "value") == Some(&Value::Null)
                    && (on == Some(&Utf16::from("null"))
                        || on == Some(&Utf16::from("missing-or-null")))
            }
        });
        let result = if apply {
            object(vec![
                ("state", Value::string_utf8("present")),
                (
                    "value",
                    copy_json(get(declaration.unwrap(), "value").unwrap(), ctx)?,
                ),
            ])
        } else {
            copy_json(&state, ctx)?
        };
        if let Some(value) = get(&result, "value") {
            let validation =
                self.validate_core_field_value_public(&source, &identity, value, ctx)?;
            if !validation.valid {
                let mut diagnostic_units = 0usize;
                for diagnostic in &validation.diagnostics {
                    ctx.charge_work(1, diagnostic.path.clone())?;
                    diagnostic_units = diagnostic_units
                        .saturating_add(diagnostic.code.len())
                        .saturating_add(diagnostic.path.len())
                        .saturating_add(diagnostic.message.len())
                        .saturating_add(64);
                }
                // Compact JSON escaping can expand a UTF-16 unit to six
                // ASCII units. Admit that upper bound before allocating the
                // diagnostic envelope and serialized refusal string.
                ctx.charge_text(diagnostic_units.saturating_mul(6), Utf16::default())?;
                let diagnostics = Value::Array(
                    validation
                        .diagnostics
                        .iter()
                        .map(|diagnostic| {
                            object(vec![
                                ("code", Value::String(diagnostic.code.clone())),
                                ("path", Value::String(diagnostic.path.clone())),
                                ("message", Value::String(diagnostic.message.clone())),
                                (
                                    "severity",
                                    Value::string_utf8(match diagnostic.severity {
                                        Severity::Error => "error",
                                        Severity::Warning => "warning",
                                    }),
                                ),
                            ])
                        })
                        .collect(),
                );
                let message = crate::serialization::stringify_compact(&diagnostics)?;
                return Err(EngineError::new(
                    "CORE_SCHEMA_PROPERTIES",
                    Utf16::default(),
                    message,
                ));
            }
        }
        Ok(object(vec![
            ("operation", Value::string_utf8("resolve-core-default")),
            ("version", Value::string_utf8("2.0.0")),
            ("source", source),
            ("identity", identity),
            ("input", state),
            ("result", result),
            ("applied", Value::Bool(apply)),
        ]))
    }

    /// Evaluate the public CONTRACT-049 field-value operation. The caller does
    /// not provide a registry: like the TypeScript API, this operation uses an
    /// empty default registry while still validating the complete source.
    /// Identity members remain UTF-16 values until exact lookup is complete.
    pub fn validate_core_field_value_public(
        &self,
        source: &Value,
        identity: &Value,
        value: &Value,
        ctx: &mut Context<'_>,
    ) -> Result<Validation, EngineError> {
        let identity = match copy_json(identity, ctx) {
            Ok(value) => value,
            Err(error) => return field_value_error(error),
        };
        let value = match copy_json(value, ctx) {
            Ok(value) => value,
            Err(error) => return field_value_error(error),
        };
        if let Some(refusal) = core_field_identity_refusal(&identity) {
            return Ok(refusal);
        }
        let source = match copy_json(source, ctx) {
            Ok(value) => value,
            Err(error) => return field_value_error(error),
        };
        self.validate_core_field_value_after_admission(source, identity, value, ctx)
    }

    /// Apply the shared semantic body after host operands have been admitted
    /// in predecessor order. It does not copy source, identity, or value.
    pub(crate) fn validate_core_field_value_after_admission(
        &self,
        source: Value,
        identity: Value,
        value: Value,
        ctx: &mut Context<'_>,
    ) -> Result<Validation, EngineError> {
        self.validate_core_field_value_after_admission_inner(source, identity, value, None, ctx)
    }

    pub(crate) fn validate_core_field_value_after_admission_with_host(
        &self,
        source: Value,
        identity: Value,
        value: Value,
        host: &mut dyn crate::host_json::HostJsonReflection,
        ctx: &mut Context<'_>,
    ) -> Result<Validation, EngineError> {
        self.validate_core_field_value_after_admission_inner(
            source,
            identity,
            value,
            Some(host),
            ctx,
        )
    }

    fn validate_core_field_value_after_admission_inner(
        &self,
        source: Value,
        identity: Value,
        value: Value,
        host: Option<&mut dyn crate::host_json::HostJsonReflection>,
        ctx: &mut Context<'_>,
    ) -> Result<Validation, EngineError> {
        let identity_fields = match &identity {
            Value::Object(fields) => fields,
            _ => {
                return Ok(field_value_refusal(
                    "CORE_SCHEMA_PROPERTIES",
                    "Expected object",
                    "/identity",
                ));
            }
        };
        let mut capabilities = FieldValueNoCapabilities;
        let document_validation =
            self.validate_document(&source, &Registry::default(), &mut capabilities, ctx)?;
        if get(&source, "umf") != Some(&Value::string_utf8("0.10.0")) || !document_validation.valid
        {
            return Ok(field_value_refusal(
                "CORE_SCHEMA_PROPERTIES",
                "Expected valid current 0.10.0 envelope",
                "",
            ));
        }
        if identity_fields.len() != 2 {
            return Ok(field_value_refusal(
                "CORE_SCHEMA_PROPERTIES",
                "Explicit identity required",
                "",
            ));
        }
        let module_id = get(&identity, "module").and_then(|v| match v {
            Value::String(s) if !s.is_empty() => Some(s),
            _ => None,
        });
        let Some(module_id) = module_id else {
            return Ok(field_value_refusal(
                "CORE_SCHEMA_PROPERTIES",
                "Nonempty module ID required",
                "",
            ));
        };
        let module = match get(&source, "modules") {
            Some(Value::Array(items)) => items
                .iter()
                .find(|item| get(item, "id") == Some(&Value::String(module_id.clone()))),
            _ => None,
        };
        let Some(module) = module else {
            return Ok(field_value_refusal(
                "CORE_SCHEMA_PROPERTIES",
                "Module not found",
                "",
            ));
        };
        let element_id = get(&identity, "element").and_then(|v| match v {
            Value::String(s) if !s.is_empty() => Some(s),
            _ => None,
        });
        let Some(element_id) = element_id else {
            return Ok(field_value_refusal(
                "CORE_SCHEMA_PROPERTIES",
                "Nonempty element ID required",
                "",
            ));
        };
        let field = match get(module, "elements") {
            Some(Value::Array(items)) => items
                .iter()
                .find(|item| get(item, "id") == Some(&Value::String(element_id.clone()))),
            _ => None,
        };
        let Some(field) = field else {
            return Ok(field_value_refusal(
                "CORE_SCHEMA_PROPERTIES",
                "Element not found",
                "",
            ));
        };
        if get(field, "kind") != Some(&Value::string_utf8("field")) {
            return Ok(field_value_refusal(
                "CORE_SCHEMA_PROPERTIES",
                "Value properties apply only to Fields",
                "",
            ));
        }
        if let Some(host) = host {
            self.validate_core_field_value_admitted_with_host(&source, field, &value, host, ctx)
        } else {
            self.validate_core_field_value_admitted(&source, field, &value, ctx)
        }
    }

    pub(crate) fn preflight_core_field_value_identity(identity: &Value) -> Option<Validation> {
        core_field_identity_refusal(identity)
    }

    /// Shared Field-value body for callers that already own an admitted
    /// immutable source and have selected the exact Field. This intentionally
    /// performs no source copy or document revalidation.
    pub(crate) fn validate_core_field_value_admitted(
        &self,
        source: &Value,
        field: &Value,
        value: &Value,
        ctx: &mut Context<'_>,
    ) -> Result<Validation, EngineError> {
        let mut diagnostics = crate::literal::literal_field_value_errors_admitted(
            source,
            field,
            value,
            true,
            &self.policy,
            ctx,
        )?;
        for diagnostic in &mut diagnostics {
            if diagnostic.code == Utf16::from("CORE_SCHEMA_PROPERTY_UNKNOWN") {
                diagnostic.severity = Severity::Error;
            }
        }
        let valid = !diagnostics
            .iter()
            .any(|item| item.severity == Severity::Error);
        let complete = diagnostics.is_empty();
        Ok(Validation {
            valid,
            complete,
            diagnostics,
        })
    }

    pub(crate) fn validate_core_field_value_admitted_with_host(
        &self,
        source: &Value,
        field: &Value,
        value: &Value,
        host: &mut dyn crate::host_json::HostJsonReflection,
        ctx: &mut Context<'_>,
    ) -> Result<Validation, EngineError> {
        let mut diagnostics = crate::literal::literal_field_value_errors_with_host_admitted(
            source,
            field,
            value,
            true,
            &self.policy,
            host,
            ctx,
        )?;
        for diagnostic in &mut diagnostics {
            if diagnostic.code == Utf16::from("CORE_SCHEMA_PROPERTY_UNKNOWN") {
                diagnostic.severity = Severity::Error;
            }
        }
        let valid = !diagnostics
            .iter()
            .any(|item| item.severity == Severity::Error);
        let complete = diagnostics.is_empty();
        Ok(Validation {
            valid,
            complete,
            diagnostics,
        })
    }

    /// Evaluate a Field literal against an already selected, possibly edited
    /// source. This matches the predecessor schema-literal check used while
    /// declaring allowed values/defaults: it does not require the whole
    /// intermediate document to validate before the literal is checked.
    pub fn validate_schema_literal_public(
        &self,
        source: &Value,
        field: &Value,
        value: &Value,
        ctx: &mut Context<'_>,
    ) -> Result<Validation, EngineError> {
        let diagnostics = crate::literal::literal_field_value_errors_admitted(
            source,
            field,
            value,
            true,
            &self.policy,
            ctx,
        )?;
        let valid = !diagnostics
            .iter()
            .any(|item| item.severity == Severity::Error);
        let complete = diagnostics.is_empty();
        Ok(Validation {
            valid,
            complete,
            diagnostics,
        })
    }

    /// Evaluate a Field literal with the caller-selected refinement mode.
    /// Model scalar adapters use the unrefined form for declared opaque token
    /// families such as float/date/time/timestamp while retaining wrapper and
    /// exact text admission.
    pub fn validate_schema_literal_with_refinements_public(
        &self,
        source: &Value,
        field: &Value,
        value: &Value,
        refinements: bool,
        ctx: &mut Context<'_>,
    ) -> Result<Validation, EngineError> {
        let diagnostics = crate::literal::literal_field_value_errors_admitted(
            source,
            field,
            value,
            refinements,
            &self.policy,
            ctx,
        )?;
        let valid = !diagnostics
            .iter()
            .any(|item| item.severity == Severity::Error);
        let complete = diagnostics.is_empty();
        Ok(Validation {
            valid,
            complete,
            diagnostics,
        })
    }

    /// Apply the direct `checkSchemaLiteral` contract to an already admitted
    /// source, selected Field and literal. Unlike the validation projection,
    /// this returns the first literal diagnostic as an operation error.
    pub fn check_schema_literal_public(
        &self,
        source: &Value,
        field: &Value,
        value: &Value,
        ctx: &mut Context<'_>,
    ) -> Result<(), EngineError> {
        let validation = self.validate_schema_literal_public(source, field, value, ctx)?;
        if let Some(diagnostic) = validation.diagnostics.into_iter().next() {
            let code = diagnostic.code.to_utf8().map_err(|_| {
                EngineError::new(
                    "CONSTRAINT_POLICY",
                    Utf16::default(),
                    "Literal diagnostic code is not UTF-8",
                )
            })?;
            return Err(EngineError::new(code, diagnostic.path, diagnostic.message));
        }
        Ok(())
    }

    pub fn new(resources: ResourceSet, ctx: &mut Context<'_>) -> Result<Self, EngineError> {
        Self::new_input(EngineInput::Raw(resources),ctx)
    }
    #[doc(hidden)]
    pub fn from_owned_resources(resources:OwnedResourceSet,operation:&crate::value::OwnedCoreOperation,ctx:&mut Context<'_>)->Result<Self,EngineError>{
        Self::new_input(EngineInput::Owned(resources,operation),ctx)
    }
    fn new_input(input:EngineInput<'_>,ctx:&mut Context<'_>)->Result<Self,EngineError>{
        if ctx.profile() == crate::context::ResourceProfile::HardIsolated {
            return Err(EngineError::new(
                "RESOURCE_PROFILE_UNAVAILABLE",
                Utf16::default(),
                "HardIsolated resource profile is unavailable",
            ));
        }
        let (resources,input_bank)=match input {
            EngineInput::Owned(resources,operation) if ctx.in_codegen_construction()=>{
                let admitted=crate::schema::admitted_bank::SchemaBank::admit_core_owned(resources,operation,ctx)?;
                (EngineResources::Admitted(admitted.resources),Some(admitted.bank))
            },
            EngineInput::Owned(resources,_)=>return Self::new(resources.into_raw(),ctx),
            EngineInput::Raw(resources)=>{if ctx.in_codegen_construction() {
            let admitted=crate::schema::admitted_bank::SchemaBank::admit_core(resources,ctx)?;
            (EngineResources::Admitted(admitted.resources),Some(admitted.bank))
        } else {
        let resources = ResourceSet {
            core_schema: if ctx.in_codegen_construction() { crate::value::admit_owned_json(resources.core_schema, ctx)? } else { copy_json(&resources.core_schema, ctx)? },
            reference_schema: if ctx.in_codegen_construction() { crate::value::admit_owned_json(resources.reference_schema, ctx)? } else { copy_json(&resources.reference_schema, ctx)? },
            package_schema: if ctx.in_codegen_construction() { crate::value::admit_owned_json(resources.package_schema, ctx)? } else { copy_json(&resources.package_schema, ctx)? },
            constraints: if ctx.in_codegen_construction() { crate::value::admit_owned_json(resources.constraints, ctx)? } else { copy_json(&resources.constraints, ctx)? },
            domain_policy: if ctx.in_codegen_construction() { crate::value::admit_owned_json(resources.domain_policy, ctx)? } else { copy_json(&resources.domain_policy, ctx)? },
        };
            (EngineResources::Owned(resources),None)
        }},
        };
        let (core,reference,package)=if let Some(bank)=input_bank {
            ctx.charge_work(3,Utf16::default())?;
            let core=ctx.with_constructor_root("core",|ctx|CompiledSchema::compile_input_bank(Arc::clone(&bank),0,ctx))?;
            let reference=ctx.with_constructor_root("reference",|ctx|CompiledSchema::compile_input_bank(Arc::clone(&bank),1,ctx))?;
            let package=ctx.with_constructor_root("package",|ctx|CompiledSchema::compile_input_bank(bank,2,ctx))?;
            (core,reference,package)
        } else {
        let mut schemas = SchemaResources::default();
        for v in [
            &resources.core_schema,
            &resources.reference_schema,
            &resources.package_schema,
        ] {
            if let Some(id) = resource_id(v) {
                ctx.charge_work(id.len(), Utf16::default())?;
                schemas.entries.push((id.clone(), copy_json(v, ctx)?))
            }
        }
        let core = ctx.with_constructor_root("core", |ctx| CompiledSchema::compile(&resources.core_schema, &schemas, ctx))?;
        let reference = ctx.with_constructor_root("reference", |ctx| CompiledSchema::compile(&resources.reference_schema, &schemas, ctx))?;
        let package = ctx.with_constructor_root("package", |ctx| CompiledSchema::compile(&resources.package_schema, &schemas, ctx))?;
            (core,reference,package)
        };
        let program = ctx.with_constructor_root("constraints", |ctx| prepare_program(&resources.constraints, ctx))?;
        let literal_value = get(&resources.domain_policy, "literal").ok_or_else(|| {
            EngineError::new(
                "CONSTRAINT_POLICY",
                Utf16::default(),
                "Missing literal policy",
            )
        })?;
        let literal = ctx.with_constructor_root("literal-policy", |ctx| prepare_policy(literal_value, ctx))?;
        Ok(Self {
            resources,
            core,
            reference,
            package,
            program,
            policy: literal,
            key_tuple_schema: Arc::new(std::sync::OnceLock::new()),
            key_tuple_schema_ordinary: Arc::new(std::sync::OnceLock::new()),
            wire_registries: Arc::default(),
        })
    }
    pub fn validate_document(
        &self,
        value: &Value,
        registry: &Registry,
        capabilities: &mut dyn Capabilities,
        ctx: &mut Context<'_>,
    ) -> Result<Validation, EngineError> {
        self.validate_document_observed(value, registry, capabilities, ctx, None)
    }

    /// Validate a document while reporting the predecessor's observational
    /// work categories. The observer never charges or alters `Context`.
    pub(crate) fn validate_document_observed(
        &self,
        value: &Value,
        registry: &Registry,
        capabilities: &mut dyn Capabilities,
        ctx: &mut Context<'_>,
        mut observer: Option<&mut dyn FnMut(&'static str, usize)>,
    ) -> Result<Validation, EngineError> {
        let mut fallible_observer = |category, amount| {
            if let Some(observer) = observer.as_deref_mut() {
                observer(category, amount);
            }
            Ok(())
        };
        self.validate_document_observed_fallible(
            value,
            registry,
            capabilities,
            ctx,
            Some(&mut fallible_observer),
        )
    }

    pub(crate) fn validate_document_observed_fallible(
        &self,
        value: &Value,
        registry: &Registry,
        capabilities: &mut dyn Capabilities,
        ctx: &mut Context<'_>,
        observer: Option<&mut dyn FnMut(&'static str, usize) -> Result<(), EngineError>>,
    ) -> Result<Validation, EngineError> {
        let provider = crate::registry::StaticRegistrationProvider(registry);
        self.validate_document_observed_fallible_with_provider(
            value,
            &provider,
            capabilities,
            ctx,
            observer,
        )
    }

    pub(crate) fn validate_document_observed_fallible_with_provider(
        &self,
        value: &Value,
        provider: &dyn crate::registry::RegistrationProvider,
        capabilities: &mut dyn Capabilities,
        ctx: &mut Context<'_>,
        mut observer: Option<&mut dyn FnMut(&'static str, usize) -> Result<(), EngineError>>,
    ) -> Result<Validation, EngineError> {
        let document = match copy_json(value, ctx) {
            Ok(v) => v,
            Err(e) => {
                if e.is_control_failure() || !is_model_admission_error(&e.code) {
                    return Err(e);
                }
                return Ok(Validation {
                    valid: false,
                    complete: false,
                    diagnostics: vec![Diagnostic {
                        code: Utf16::from(e.code),
                        path: e.path,
                        python_source_path: false,
                        message: e.message,
                        severity: Severity::Error,
                        python_text_origin: None,
                    }],
                });
            }
        };
        if let Some(observer) = observer.as_deref_mut() {
            observer("document-copy", crate::dataset_values::tree_values(value))?;
        }
        self.validate_admitted_document(document, None, provider, capabilities, ctx, observer)
    }

    /// Selection-only admission that retains host-owned structure messages
    /// until its private host refusal materializer. The established public
    /// Validation API continues to require static diagnostics.
    pub(crate) fn selection_diagnostic_packet_with_provider(
        &self,
        document: &Value,
        provider: &dyn crate::registry::RegistrationProvider,
        capabilities: &mut dyn Capabilities,
        ctx: &mut Context<'_>,
    ) -> Result<crate::selection_diagnostics::SelectionDiagnosticMaterialization, EngineError> {
        // Match the public observed provider path's second admission copy and
        // its model-error conversion before structural validation.
        let document = match copy_json(document, ctx) {
            Ok(document) => document,
            Err(error) => {
                if error.is_control_failure() || !is_model_admission_error(&error.code) {
                    return Err(error);
                }
                return Ok(
                    crate::selection_diagnostics::SelectionDiagnosticMaterialization::from_static_validation(
                        Validation {
                            valid: false,
                            complete: false,
                            diagnostics: vec![Diagnostic {
                                code: Utf16::from(error.code),
                                path: error.path,
                                python_source_path: false,
                                message: error.message,
                                severity: Severity::Error,
                                python_text_origin: None,
                            }],
                        },
                    ),
                );
            }
        };
        let structural = self.core_structure_admitted_snapshot(&document, ctx)?;
        if !structural.is_empty() {
            return Ok(
                crate::selection_diagnostics::SelectionDiagnosticMaterialization::from_static_validation(
                    Validation {
                        valid: false,
                        complete: false,
                        diagnostics: structural,
                    },
                ),
            );
        }
        let mixed = crate::constraints::execute_constraints_admitted_observed_with_provider_mixed(
            &document,
            &self.program,
            &self.resources.domain_policy,
            provider,
            capabilities,
            ctx,
            None,
        )?;
        let complete = mixed.is_empty();
        let mut entries = Vec::with_capacity(mixed.len());
        let mut valid = true;
        for diagnostic in mixed {
            entries.push(match diagnostic {
                crate::constraints::ConstraintDiagnostic::Static(diagnostic) => {
                    if valid && diagnostic.severity == Severity::Error {
                        valid = false;
                    }
                    crate::selection_diagnostics::SelectionDiagnosticEntry::Static(diagnostic)
                }
                crate::constraints::ConstraintDiagnostic::HostCallback(original) => {
                    let is_error = valid && provider.host_callback_is_error(&original, ctx)?;
                    if is_error { valid = false; }
                    crate::selection_diagnostics::SelectionDiagnosticEntry::Callback {
                        original,
                        severity: Utf16::from(if is_error { "error" } else { "warning" }),
                    }
                }
                crate::constraints::ConstraintDiagnostic::HostStructure {
                    code,
                    path,
                    severity,
                    message,
                } => {
                    let crate::host_json::HostOpaqueValue::String(message) = message else {
                        return Err(EngineError::new(
                            "HOST_JSON_UNSUPPORTED",
                            path,
                            "Caller-owned Selection structure diagnostic message is not a host string",
                        ));
                    };
                    if valid && severity == Severity::Error { valid = false; }
                    crate::selection_diagnostics::SelectionDiagnosticEntry::HostStructure {
                        code,
                        path,
                        message,
                        severity,
                    }
                }
            });
        }
        Ok(crate::selection_diagnostics::SelectionDiagnosticMaterialization {
            complete,
            static_valid: Some(valid),
            entries,
        })
    }

    /// Validate one value against an explicitly selected Field in the current
    /// core 0.10.0 document. This is the Rust counterpart used by the opt-in
    /// CONTRACT-049 JavaScript numeric context; it does not infer identity or
    /// treat an unqualified context as declared-domain validation.
    pub fn validate_core_field_value(
        &self,
        source: &Value,
        module_id: &str,
        element_id: &str,
        value: &Value,
        registry: &Registry,
        capabilities: &mut dyn Capabilities,
        ctx: &mut Context<'_>,
    ) -> Result<Validation, EngineError> {
        let document = copy_json(source, ctx)?;
        if get(&document, "umf") != Some(&Value::string_utf8("0.10.0")) {
            return Ok(numeric_context_refusal_with_code(
                "CORE_SCHEMA_PROPERTIES",
                "Expected valid current 0.10.0 envelope",
            ));
        }
        let document_validation = self.validate_document(&document, registry, capabilities, ctx)?;
        if !document_validation.valid {
            return Ok(numeric_context_refusal_with_code(
                "CORE_SCHEMA_PROPERTIES",
                "Expected valid current 0.10.0 envelope",
            ));
        }
        let module = match get(&document, "modules") {
            Some(Value::Array(modules)) => modules
                .iter()
                .find(|module| get(module, "id") == Some(&Value::String(Utf16::from(module_id)))),
            _ => None,
        };
        let Some(module) = module else {
            return Ok(numeric_context_refusal_with_code(
                "CORE_SCHEMA_PROPERTIES",
                "Module not found",
            ));
        };
        let field = match get(module, "elements") {
            Some(Value::Array(elements)) => elements.iter().find(|element| {
                get(element, "id") == Some(&Value::String(Utf16::from(element_id)))
            }),
            _ => None,
        };
        let Some(field) = field else {
            return Ok(numeric_context_refusal_with_code(
                "CORE_SCHEMA_PROPERTIES",
                "Element not found",
            ));
        };
        if get(field, "kind") != Some(&Value::string_utf8("field")) {
            return Ok(numeric_context_refusal_with_code(
                "CORE_SCHEMA_PROPERTIES",
                "Literal target must be a Field",
            ));
        }
        let mut diagnostics =
            crate::literal::literal_errors(&document, field, value, true, &self.policy, ctx)?;
        for diagnostic in &mut diagnostics {
            if diagnostic.code == Utf16::from("CORE_SCHEMA_PROPERTY_UNKNOWN") {
                diagnostic.severity = Severity::Error;
            }
        }
        let valid = !diagnostics
            .iter()
            .any(|item| item.severity == Severity::Error);
        let complete = diagnostics.is_empty();
        Ok(Validation {
            valid,
            complete,
            diagnostics,
        })
    }

    /// Validate a Python-compatible source tree. Core semantics operate on a
    /// checked interoperable projection; extension callbacks also receive the
    /// original source tree through `SemanticContext::source_document`.
    pub fn validate_python_document(
        &self,
        source: &crate::python_value::PythonConsumerValue,
        registry: &Registry,
        capabilities: &mut dyn Capabilities,
        ctx: &mut Context<'_>,
    ) -> Result<Validation, EngineError> {
        if ctx.profile() == crate::context::ResourceProfile::HardIsolated {
            return Err(EngineError::new(
                "RESOURCE_PROFILE_UNAVAILABLE",
                Utf16::default(),
                "HardIsolated resource profile is unavailable",
            ));
        }
        let (document, source_snapshot) = match source.admit_core_snapshot(ctx) {
            Ok(pair) => pair,
            Err(error) if !error.is_control_failure() && is_model_admission_error(&error.code) => {
                return Ok(Validation {
                    valid: false,
                    complete: false,
                    diagnostics: vec![Diagnostic {
                        code: Utf16::from(error.code),
                        path: error.path,
                        python_source_path: false,
                        message: error.message,
                        severity: Severity::Error,
                        python_text_origin: None,
                    }],
                });
            }
            Err(error) => return Err(error),
        };
        let provider = crate::registry::StaticRegistrationProvider(registry);
        self.validate_admitted_document(
            document,
            Some(Arc::new(source_snapshot)),
            &provider,
            capabilities,
            ctx,
            None,
        )
    }

    fn validate_admitted_document(
        &self,
        document: Value,
        source_document: Option<Arc<crate::python_value::PythonConsumerValue>>,
        registry: &dyn crate::registry::RegistrationProvider,
        capabilities: &mut dyn Capabilities,
        ctx: &mut Context<'_>,
        observer: Option<&mut dyn FnMut(&'static str, usize) -> Result<(), EngineError>>,
    ) -> Result<Validation, EngineError> {
        let diagnostics = self.core_structure_admitted_snapshot(&document, ctx)?;
        if !diagnostics.is_empty() {
            return Ok(Validation {
                valid: false,
                complete: false,
                diagnostics,
            });
        }
        let diagnostics = if let Some(source_document) = source_document {
            self.run_constraints_with_source(
                &document,
                source_document,
                registry,
                capabilities,
                ctx,
            )?
        } else {
            crate::constraints::execute_constraints_admitted_observed_with_provider(
                &document,
                &self.program,
                &self.resources.domain_policy,
                registry,
                capabilities,
                ctx,
                observer,
            )?
        };
        let valid = !diagnostics.iter().any(|d| d.severity == Severity::Error);
        let complete = diagnostics.is_empty();
        Ok(Validation {
            valid,
            complete,
            diagnostics,
        })
    }

    /// Run only the core structural schema and normalize its diagnostics using
    /// the generated structuralDiagnostic policy. This intentionally skips
    /// the generic semantic constraint program.
    pub fn core_structure_diagnostics(
        &self,
        value: &Value,
        ctx: &mut Context<'_>,
    ) -> Result<Vec<Diagnostic>, EngineError> {
        let structural = self.core.validate(value, ctx)?;
        self.present_core_structure(structural,ctx)
    }
    // Both callers own the fully checked snapshot; no capability or observer
    // receives mutable access between admission and this borrowed evaluation.
    fn core_structure_admitted_snapshot(&self,value:&Value,ctx:&mut Context<'_>) -> Result<Vec<Diagnostic>,EngineError> {
        let structural=self.core.validate_owned_core_snapshot(value,ctx)?;
        self.present_core_structure(structural,ctx)
    }
    fn present_core_structure(&self,structural:Vec<crate::schema::StructuralError>,ctx:&mut Context<'_>) -> Result<Vec<Diagnostic>,EngineError> {
        if structural.is_empty() {
            return Ok(Vec::new());
        }
        let rule = get(&self.resources.domain_policy, "structuralDiagnostic").ok_or_else(|| {
            EngineError::new(
                "CONSTRAINT_PROGRAM",
                Utf16::default(),
                "Missing structural diagnostic policy",
            )
        })?;
        let code = match get(rule, "code") {
            Some(Value::String(code)) => Some(code),
            _ => None,
        };
        let configured_message = match get(rule, "message") {
            Some(Value::String(message)) => Some(message),
            _ => None,
        };
        let default_message = "Invalid core structure".encode_utf16().count();
        let code_units = code.map(Utf16::len).unwrap_or("SCHEMA_INVALID".len());
        let message_units = configured_message
            .map(Utf16::len)
            .unwrap_or(default_message);
        let severity = match get(rule, "severity") {
            Some(Value::String(value)) if value.units() == [119, 97, 114, 110, 105, 110, 103] => {
                Severity::Warning
            }
            _ => Severity::Error,
        };

        // Reserve enough metered work for the worst case (one normalized
        // diagnostic plus one `then` diagnostic per structural error) before
        // cloning model strings, normalizing messages, or allocating records.
        let record_slots = structural.len().checked_mul(2).ok_or_else(|| {
            EngineError::new("LIMIT", Utf16::default(), "Diagnostic count overflow")
        })?;
        let mut output_work = record_slots
            .saturating_add(record_slots.saturating_mul(code_units))
            .saturating_add(record_slots.saturating_mul(message_units));
        for error in &structural {
            output_work = output_work
                .saturating_add(error.instance_path.len().saturating_mul(2))
                .saturating_add(error.schema_path.len())
                .saturating_add(error.keyword.len())
                .saturating_add(error.message.len());
        }
        ctx.charge_work(output_work, Utf16::default())?;
        for error in &structural {
            charge_value_output(&error.params, ctx)?;
        }

        let code = code
            .cloned()
            .unwrap_or_else(|| Utf16::from("SCHEMA_INVALID"));
        let message = configured_message
            .cloned()
            .unwrap_or_else(|| Utf16::from("Invalid core structure"));
        let mut diagnostics = Vec::with_capacity(record_slots);
        for error in structural {
            diagnostics.push(Diagnostic {
                code: code.clone(),
                path: error.instance_path.clone(),
                python_source_path: error.python_source_path,
                message: if error.message.is_empty() {
                    message.clone()
                } else {
                    normalized_structural_message(&error, &message)
                },
                severity,
                python_text_origin: None,
            });
            if let Some(path) = then_failure_path(&error) {
                diagnostics.push(Diagnostic {
                    code: code.clone(),
                    path,
                    python_source_path: error.python_source_path,
                    message: Utf16::from("must match \"then\" schema"),
                    severity,
                    python_text_origin: None,
                });
            }
        }
        Ok(diagnostics)
    }

    /// Execute the core semantic program without performing structural
    /// validation. This preserves the predecessor constraint-only API.
    pub fn run_core_constraints(
        &self,
        document: &Value,
        registry: &Registry,
        capabilities: &mut dyn Capabilities,
        ctx: &mut Context<'_>,
    ) -> Result<Vec<Diagnostic>, EngineError> {
        let document = copy_json(document, ctx)?;
        let policy = copy_json(&self.resources.domain_policy, ctx)?;
        if let Some(literal) = get(&policy, "literal") {
            prepare_policy(literal, ctx)?;
        }
        execute_constraints_admitted(
            &document,
            &self.program,
            &policy,
            registry,
            capabilities,
            ctx,
        )
    }

    /// Execute only the core semantic program while preserving a Python
    /// source document for capability callbacks.
    pub fn run_python_core_constraints(
        &self,
        source: &crate::python_value::PythonConsumerValue,
        registry: &Registry,
        capabilities: &mut dyn Capabilities,
        ctx: &mut Context<'_>,
    ) -> Result<Vec<Diagnostic>, EngineError> {
        if ctx.profile() == crate::context::ResourceProfile::HardIsolated {
            return Err(EngineError::new(
                "RESOURCE_PROFILE_UNAVAILABLE",
                Utf16::default(),
                "HardIsolated resource profile is not available",
            ));
        }
        let (document, source_snapshot) = source.admit_core_snapshot(ctx)?;
        let provider = crate::registry::StaticRegistrationProvider(registry);
        self.run_constraints_with_source(
            &document,
            Arc::new(source_snapshot),
            &provider,
            capabilities,
            ctx,
        )
    }

    fn run_constraints_with_source(
        &self,
        document: &Value,
        source_document: Arc<crate::python_value::PythonConsumerValue>,
        registry: &dyn crate::registry::RegistrationProvider,
        capabilities: &mut dyn Capabilities,
        ctx: &mut Context<'_>,
    ) -> Result<Vec<Diagnostic>, EngineError> {
        let mut source_capabilities = SourceCapabilities {
            inner: capabilities,
            source_document,
        };
        crate::constraints::execute_constraints_admitted_with_provider(
            document,
            &self.program,
            &self.resources.domain_policy,
            registry,
            &mut source_capabilities,
            ctx,
        )
    }
    pub fn package_schema(&self) -> &CompiledSchema {
        &self.package
    }
    pub fn core_version(&self) -> Option<&Value> {
        get(&self.resources.core_schema, "properties")
            .and_then(|v| get(v, "umf"))
            .and_then(|v| get(v, "const"))
    }
    /// Opaque construction-owned catalogue; no new admission proof is minted
    /// for raw Engine backing or an expired/foreign construction Context.
    #[doc(hidden)]
    pub fn codegen_catalogue_with_context(&self,ctx:&mut Context<'_>)->Result<Option<crate::schema::CodegenCatalogue>,EngineError>{
        ctx.charge_work(2,Utf16::default())?;
        match &self.resources {
            EngineResources::Admitted(resources)=>crate::schema::CodegenCatalogue::from_engine([&self.core,&self.reference,&self.package],resources,ctx),
            EngineResources::Owned(_)=>Ok(None),
        }
    }
    pub fn schema_resources_with_context(
        &self,
        ctx: &mut Context<'_>,
    ) -> Result<SchemaResources, EngineError> {
        let mut resources = SchemaResources::default();
        for value in [
            &self.resources.core_schema,
            &self.resources.reference_schema,
            &self.resources.package_schema,
        ] {
            if let Some(id) = resource_id(value) {
                ctx.charge_work(id.len(), Utf16::default())?;
                resources.entries.push((id.clone(), copy_json(value, ctx)?));
            }
        }
        Ok(resources)
    }
    pub fn policy(&self) -> &PreparedPolicy {
        &self.policy
    }
    pub(crate) fn kind_policy(&self) -> &Value {
        get(&self.resources.domain_policy, "extensions").unwrap_or(&Value::Null)
    }
    pub fn reference_schema(&self) -> &CompiledSchema {
        &self.reference
    }
}

fn resource_values_equal(
    left: &Value,
    right: &Value,
    ctx: &mut Context<'_>,
) -> Result<bool, EngineError> {
    match (left, right) {
        (Value::Null, Value::Null) => {
            ctx.charge_work(1, Utf16::default())?;
            Ok(true)
        }
        (Value::Bool(left), Value::Bool(right)) => {
            ctx.charge_work(1, Utf16::default())?;
            Ok(left == right)
        }
        (Value::Number(left), Value::Number(right)) => {
            ctx.charge_work(1, Utf16::default())?;
            Ok(left == right)
        }
        (Value::String(left), Value::String(right)) => {
            ctx.charge_work(1usize.saturating_add(left.len()), Utf16::default())?;
            Ok(left == right)
        }
        (Value::Array(left), Value::Array(right)) => {
            ctx.charge_work(1usize.saturating_add(left.len()), Utf16::default())?;
            if left.len() != right.len() {
                return Ok(false);
            }
            for (left, right) in left.iter().zip(right) {
                if !resource_values_equal(left, right, ctx)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        (Value::Object(left), Value::Object(right)) => {
            ctx.charge_work(1usize.saturating_add(left.len()), Utf16::default())?;
            if left.len() != right.len() {
                return Ok(false);
            }
            for ((left_key, left_value), (right_key, right_value)) in left.iter().zip(right) {
                ctx.charge_work(left_key.len(), Utf16::default())?;
                if left_key != right_key || !resource_values_equal(left_value, right_value, ctx)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        _ => {
            ctx.charge_work(1, Utf16::default())?;
            Ok(false)
        }
    }
}

#[cfg(test)]
mod registration_provider_tests {
    use super::*;
    use crate::{
        serialization::{read_json_value, Format},
        value::Utf16,
    };
    use std::cell::Cell;

    struct RejectIfCalled(Cell<usize>);

    impl crate::registry::RegistrationProvider for RejectIfCalled {
        fn lookup<'a>(
            &'a self,
            _id: &Utf16,
            _version: &Utf16,
            _ctx: &mut Context<'_>,
        ) -> Result<Option<crate::registry::RegistrationLookup<'a>>, EngineError> {
            self.0.set(self.0.get() + 1);
            Err(EngineError::new(
                "UNEXPECTED_LOOKUP",
                Utf16::default(),
                "registration lookup must follow the structural gate",
            ))
        }
    }

    fn parse(source: &str) -> Value {
        read_json_value(
            &source.encode_utf16().collect::<Vec<_>>(),
            Format::Json,
            &mut Context::ordinary(),
        )
        .unwrap()
    }

    #[test]
    fn admitted_validation_keeps_structural_refusal_before_provider_access() {
        let engine = Engine::new(
            ResourceSet::new(
                parse(include_str!("../../../spec/core/schema.json")),
                parse(include_str!(
                    "../../../spec/core/semantic-type-reference.schema.json"
                )),
                parse(include_str!(
                    "../../../spec/core/extension-package.schema.json"
                )),
                parse(include_str!(
                    "../../../spec/metamodel/generated/core-constraints.json"
                )),
                parse(include_str!(
                    "../../../spec/metamodel/generated/domain-policy.json"
                )),
            ),
            &mut Context::ordinary(),
        )
        .unwrap();
        let provider = RejectIfCalled(Cell::new(0));
        let result = engine
            .validate_document_observed_fallible_with_provider(
                &Value::Null,
                &provider,
                &mut NoCapabilities,
                &mut Context::ordinary(),
                None,
            )
            .unwrap();
        assert!(!result.valid);
        assert_eq!(provider.0.get(), 0);
    }

    struct NoCapabilities;

    impl Capabilities for NoCapabilities {
        fn validate_extension(
            &mut self,
            _token: u64,
            _payload: &Value,
            _context: &SemanticContext,
        ) -> Result<Vec<Diagnostic>, Utf16> {
            Ok(Vec::new())
        }
    }
}

/// Charge the size and traversal work of diagnostic parameters before the
/// normalizer turns them into message text. This does not apply the source
/// text ceiling; these values are already admitted semantic data.
fn charge_value_output(value: &Value, ctx: &mut Context<'_>) -> Result<(), EngineError> {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => ctx.charge_work(1, Utf16::default()),
        Value::String(text) => ctx.charge_work(1usize.saturating_add(text.len()), Utf16::default()),
        Value::Array(items) => {
            ctx.charge_work(1usize.saturating_add(items.len()), Utf16::default())?;
            for item in items {
                charge_value_output(item, ctx)?;
            }
            Ok(())
        }
        Value::Object(members) => {
            ctx.charge_work(1usize.saturating_add(members.len()), Utf16::default())?;
            for (key, value) in members {
                ctx.charge_work(key.len(), Utf16::default())?;
                charge_value_output(value, ctx)?;
            }
            Ok(())
        }
    }
}

fn then_failure_path(error: &crate::schema::StructuralError) -> Option<Utf16> {
    let schema_segments = error
        .schema_path
        .units()
        .split(|unit| *unit == 0x2f)
        .collect::<Vec<_>>();
    let then_index = schema_segments
        .iter()
        .position(|segment| *segment == "then".encode_utf16().collect::<Vec<_>>().as_slice())?;
    let descended = schema_segments[then_index + 1..]
        .iter()
        .filter(|segment| {
            **segment == "properties".encode_utf16().collect::<Vec<_>>().as_slice()
                || **segment == "items".encode_utf16().collect::<Vec<_>>().as_slice()
        })
        .count();
    let instance_segments = error
        .instance_path
        .units()
        .split(|unit| *unit == 0x2f)
        .collect::<Vec<_>>();
    if instance_segments.len().saturating_sub(1) < descended {
        return Some(Utf16::default());
    }
    let keep = instance_segments.len() - descended;
    let mut path = Vec::new();
    for (index, segment) in instance_segments[..keep].iter().enumerate() {
        if index > 0 {
            path.push(0x2f);
        }
        path.extend(*segment);
    }
    Some(Utf16::new(path))
}

fn normalized_structural_message(
    error: &crate::schema::StructuralError,
    fallback: &Utf16,
) -> Utf16 {
    let param_text = |name: &str| -> Option<String> {
        match &error.params {
            Value::Object(m) => m
                .iter()
                .find(|(k, _)| k.to_utf8().ok().as_deref() == Some(name))
                .and_then(|(_, v)| match v {
                    Value::String(s) => s.to_utf8().ok(),
                    Value::Number(n) => Some(crate::ecma_number_to_string(*n)),
                    _ => None,
                }),
            _ => None,
        }
    };
    let text = match error.keyword.as_str() {
        "enum" => Some("must pass \"enum\" keyword validation".to_owned()),
        "const" => Some("must pass \"const\" keyword validation".to_owned()),
        "anyOf" => Some("must match a schema in anyOf".to_owned()),
        "minItems" => param_text("limit").map(|n| format!("must NOT have fewer than {n} items")),
        "minLength" => {
            param_text("limit").map(|n| format!("must NOT have fewer than {n} characters"))
        }
        "minimum" => param_text("limit").map(|n| format!("must be >= {n}")),
        "maximum" => param_text("limit").map(|n| format!("must be <= {n}")),
        "minProperties" => {
            param_text("limit").map(|n| format!("must NOT have fewer than {n} properties"))
        }
        "pattern" => param_text("pattern").map(|n| format!("must match pattern '{n}'")),
        _ => None,
    };
    text.map(Utf16::from).unwrap_or_else(|| {
        if error.message.is_empty() {
            fallback.clone()
        } else {
            error.message.clone()
        }
    })
}

#[cfg(test)]
mod wire_lookup_budget_tests {
    use super::*;
    use crate::serialization::{read_json_value, Format};

    fn json(text: &str, ctx: &mut Context<'_>) -> Value {
        read_json_value(&text.encode_utf16().collect::<Vec<_>>(), Format::Json, ctx).unwrap()
    }

    #[test]
    fn retained_registry_applies_schema_lookup_budget() {
        let ctx = &mut Context::catalog();
        let inputs = ResourceSet::new(
            json(include_str!("../../../spec/core/schema.json"), ctx),
            json(
                include_str!("../../../spec/core/semantic-type-reference.schema.json"),
                ctx,
            ),
            json(
                include_str!("../../../spec/core/extension-package.schema.json"),
                ctx,
            ),
            json(
                include_str!("../../../spec/metamodel/generated/core-constraints.json"),
                ctx,
            ),
            json(
                include_str!("../../../spec/metamodel/generated/domain-policy.json"),
                ctx,
            ),
        );
        let engine = Engine::new(inputs, ctx).unwrap();
        let mut registry = engine.registry(ctx).unwrap();
        registry
            .register_extension_owned(
                Utf16::from("inventory"),
                Utf16::from("1.0.0"),
                vec![Utf16::from("document")],
                json(
                    r##"{"$id":"urn:umf:test:inventory","$defs":{"quantity":{"type":"integer"}},"properties":{"available":{"$ref":"#/$defs/quantity"}}}"##,
                    ctx,
                ),
                false,
                None,
                engine.package_schema(),
                &engine.schema_resources_with_context(ctx).unwrap(),
                ctx,
            )
            .unwrap();
        assert_eq!(registry.entries()[0].schema().lookup_cache_limit(), None);

        let registry = Arc::new(WireRegistry {
            registry,
            native_tokens: BTreeSet::new(),
            admission_work: 0,
        });
        engine.cache_wire_registry("inventory", &registry, 1024);
        let retained = engine.cached_wire_registry("inventory").unwrap();
        let schema = retained.registry.entries()[0].schema();
        let ctx = &mut Context::ordinary_construction();
        let document = json(r#"{"available":4}"#, ctx);
        assert!(schema.validate(&document, ctx).unwrap().is_empty());
        assert_eq!(
            schema.lookup_cache_limit(),
            Some(Engine::WIRE_SCHEMA_LOOKUP_BUDGET)
        );
        assert!(schema.lookup_caches_fit(Engine::WIRE_SCHEMA_LOOKUP_BUDGET));
    }
}
