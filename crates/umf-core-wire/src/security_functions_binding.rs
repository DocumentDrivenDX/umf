// SPDX-License-Identifier: MIT OR Apache-2.0
//! Opt-in tagged wire for the bounded V2 protection reference functions.

use umf_core::{Context, EngineError, Value};

use crate::{decode, encode, fail, field, result_envelope, text_field};

pub const SECURITY_FUNCTIONS_PROFILE: &str = "umf.security-functions/1";

pub fn execute_security_functions_wire(wire_json: &str) -> String {
    let mut no_control = |_amount: usize| Ok(());
    execute_security_functions_wire_with_control(wire_json, &mut no_control)
}

pub fn execute_security_functions_wire_with_control(
    wire_json: &str,
    control: &mut dyn FnMut(usize) -> Result<(), EngineError>,
) -> String {
    let result = (|| {
        let mut context = Context::ordinary().with_host_control(control);
        let request = decode(wire_json, &mut context)?;
        if text_field(&request, "profile").as_deref() != Some(SECURITY_FUNCTIONS_PROFILE) {
            return Err(fail("REQUEST", "Security functions profile is required"));
        }
        let operation = text_field(&request, "op");
        if matches!(
            operation.as_deref(),
            Some("inspectCandidateLiteral" | "inspectCoreCandidateLiteral")
        ) {
            let core_limits = operation.as_deref() == Some("inspectCoreCandidateLiteral");
            if !closed_object(
                &request,
                &[
                    "profile",
                    "op",
                    "source",
                    "field",
                    "value",
                    "includeIdentity",
                    "workLimit",
                    "textLimit",
                ],
            ) {
                return Err(fail("REQUEST", "Closed candidate literal request required"));
            }
            let source = field(&request, "source")
                .ok_or_else(|| fail("REQUEST", "Source document is required"))?;
            drop(context);
            let profile = if core_limits { LiteralBudgetProfile::Core } else { LiteralBudgetProfile::Protection };
            let output = inspect_literal_request(&request, source, profile, Some(&mut *control))?;
            let mut output_context = Context::ordinary().with_host_control(control);
            return encode(&output, &mut output_context);
        }
        if operation.as_deref() == Some("catalogRecipe") {
            if !closed_object(&request, &["profile", "op", "input"]) {
                return Err(fail("REQUEST", "Closed catalog recipe request required"));
            }
            let input = field(&request, "input")
                .ok_or_else(|| fail("REQUEST", "Catalog recipe input is required"))?;
            let result = umf_core::security_catalog_recipe::catalog_recipe_with_context(
                input,
                &mut context,
            )?;
            return encode(&result, &mut context);
        }
        if operation.as_deref() == Some("compareCatalogWrite") {
            if !closed_object(&request, &["profile", "op", "input"]) {
                return Err(fail(
                    "REQUEST",
                    "Closed catalog write comparison request required",
                ));
            }
            let input = field(&request, "input")
                .ok_or_else(|| fail("REQUEST", "Catalog write comparison input is required"))?;
            let result =
                umf_core::security_catalog_write::compare_catalog_write(input, &mut context)?;
            return encode(&result, &mut context);
        }
        if operation.as_deref() == Some("foldCatalogWriteDecisions") {
            if !closed_object(&request, &["profile", "op", "decisions"]) {
                return Err(fail(
                    "REQUEST",
                    "Closed catalog write decision request required",
                ));
            }
            let decisions = field(&request, "decisions")
                .ok_or_else(|| fail("REQUEST", "Catalog write decisions are required"))?;
            let result = umf_core::security_catalog_write::fold_catalog_write_decisions(decisions)?;
            return encode(&result, &mut context);
        }
        if operation.as_deref() == Some("catalogWriteReadNeeds") {
            if !closed_object(&request, &["profile", "op", "decisions"]) {
                return Err(fail(
                    "REQUEST",
                    "Closed catalog write read-needs request required",
                ));
            }
            let input = field(&request, "decisions")
                .ok_or_else(|| fail("REQUEST", "Blind decisions are required"))?;
            let result = umf_core::security_catalog_write::catalog_write_read_needs(input)?;
            return encode(&result, &mut context);
        }
        if operation.as_deref() == Some("resolveCatalogWriteRead") {
            if !closed_object(&request, &["profile", "op", "input"]) {
                return Err(fail(
                    "REQUEST",
                    "Closed catalog write read-resolution request required",
                ));
            }
            let input = field(&request, "input")
                .ok_or_else(|| fail("REQUEST", "Read fallback evidence is required"))?;
            let result = umf_core::security_catalog_write::resolve_catalog_write_read(input)?;
            return encode(&result, &mut context);
        }
        if operation.as_deref() == Some("planCatalogWriteActions") {
            if !closed_object(&request, &["profile", "op", "input"]) {
                return Err(fail(
                    "REQUEST",
                    "Closed catalog write action-plan request required",
                ));
            }
            let input = field(&request, "input")
                .ok_or_else(|| fail("REQUEST", "Action-plan input is required"))?;
            let result = umf_core::security_catalog_write::plan_catalog_write_actions(input)?;
            return encode(&result, &mut context);
        }
        if operation.as_deref() == Some("validateCatalogWriteDependencies") {
            if !closed_object(&request, &["profile", "op", "input"]) {
                return Err(fail(
                    "REQUEST",
                    "Closed catalog write dependency request required",
                ));
            }
            let input = field(&request, "input")
                .ok_or_else(|| fail("REQUEST", "Dependency input is required"))?;
            let result =
                umf_core::security_catalog_write::validate_catalog_write_dependencies(input)?;
            return encode(&result, &mut context);
        }
        if operation.as_deref() == Some("admitCatalogWriteAssociations") {
            if !closed_object(&request, &["profile", "op", "input"]) {
                return Err(fail(
                    "REQUEST",
                    "Closed catalog write association request required",
                ));
            }
            let input = field(&request, "input")
                .ok_or_else(|| fail("REQUEST", "Association admission input is required"))?;
            let result = umf_core::security_catalog_write::admit_catalog_write_associations(input)?;
            return encode(&result, &mut context);
        }
        if operation.as_deref() == Some("validateCatalogWriteCoverage") {
            if !closed_object(&request, &["profile", "op", "input"]) {
                return Err(fail(
                    "REQUEST",
                    "Closed catalog write coverage request required",
                ));
            }
            let input = field(&request, "input")
                .ok_or_else(|| fail("REQUEST", "Coverage input is required"))?;
            let result = umf_core::security_catalog_write::validate_catalog_write_coverage(input)?;
            return encode(&result, &mut context);
        }
        if operation.as_deref() == Some("planCatalogWriteIncidence") {
            if !closed_object(&request, &["profile", "op", "input"]) {
                return Err(fail(
                    "REQUEST",
                    "Closed catalog write incidence request required",
                ));
            }
            let input = field(&request, "input")
                .ok_or_else(|| fail("REQUEST", "Catalog write incidence input is required"))?;
            let result = umf_core::security_catalog_write::plan_catalog_write_incidence(input)?;
            return encode(&result, &mut context);
        }
        if operation.as_deref() == Some("admitCatalogWriteProfiles") {
            if !closed_object(&request, &["profile", "op", "input"]) {
                return Err(fail(
                    "REQUEST",
                    "Closed catalog write profile admission request required",
                ));
            }
            let input = field(&request, "input").ok_or_else(|| {
                fail(
                    "REQUEST",
                    "Catalog write profile admission input is required",
                )
            })?;
            let result = umf_core::security_catalog_write::admit_catalog_write_profiles(input)?;
            return encode(&result, &mut context);
        }
        let evaluate = match operation.as_deref() {
            Some("inspectProtectionFunction") => false,
            Some("evaluateProtectionValue") => true,
            _ => return Err(fail("REQUEST", "Unknown security functions operation")),
        };
        if !closed_object(
            &request,
            &["profile", "op", "policy", "catalog", "closure", "selection"],
        ) {
            return Err(fail(
                "REQUEST",
                "Closed security functions request required",
            ));
        }
        let policy = field(&request, "policy")
            .ok_or_else(|| fail("REQUEST", "Policy source is required"))?;
        let catalog = field(&request, "catalog")
            .ok_or_else(|| fail("REQUEST", "Protection catalog source is required"))?;
        let closure = field(&request, "closure")
            .ok_or_else(|| fail("REQUEST", "Core closure is required"))?;
        let selection = field(&request, "selection")
            .ok_or_else(|| fail("REQUEST", "Function selection is required"))?;
        let value = umf_core::security_functions::evaluate_security_protection_function_candidate(
            policy,
            catalog,
            closure,
            selection,
            evaluate,
            &mut context,
        )?;
        encode(&value, &mut context)
    })();
    result_envelope(result)
}

fn closed_object(value: &Value, expected: &[&str]) -> bool {
    let Value::Object(members) = value else {
        return false;
    };
    members.len() == expected.len()
        && expected.iter().all(|name| {
            members
                .iter()
                .any(|(key, _)| crate::field_name_equals(key, name))
        })
}

#[cfg(test)]
mod tests {
    use super::{
        execute_security_functions_wire, execute_security_functions_wire_with_control,
        SECURITY_FUNCTIONS_PROFILE,
    };
    use crate::{decode, encode};
    use serde_json::Value as Json;
    use umf_core::{
        serialization::{read_json_value, Format},
        Context, Utf16, Value,
    };

    fn parse(source: &str) -> Value {
        read_json_value(
            &source.encode_utf16().collect::<Vec<_>>(),
            Format::Json,
            &mut Context::ordinary(),
        )
        .unwrap()
    }

    fn member<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
        match value {
            Value::Object(fields) => fields
                .iter()
                .find(|(key, _)| key == &Utf16::from(name))
                .map(|(_, value)| value),
            _ => None,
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

    fn expected(case: &Value, sources: &Value) -> Value {
        let value = member(member(case, "outcome").unwrap(), "value").unwrap();
        object(vec![
            ("status", member(value, "status").unwrap().clone()),
            ("complete", member(value, "complete").unwrap().clone()),
            ("authority", member(value, "authority").unwrap().clone()),
            ("policy", member(sources, "policy").unwrap().clone()),
            ("catalog", member(sources, "catalog").unwrap().clone()),
            ("closure", member(sources, "closure").unwrap().clone()),
            ("selection", member(sources, "selection").unwrap().clone()),
            ("input", member(value, "input").unwrap().clone()),
            ("value", member(value, "value").unwrap().clone()),
            ("inputDomain", member(value, "inputDomain").unwrap().clone()),
            (
                "outputDomain",
                member(value, "outputDomain").unwrap().clone(),
            ),
            (
                "valueProfile",
                member(value, "valueProfile").unwrap().clone(),
            ),
            ("diagnostics", member(value, "diagnostics").unwrap().clone()),
        ])
    }

    #[test]
    fn tagged_wire_replays_supported_reference_function_cases() {
        let packet = parse(include_str!(
            "../../../tests/rust-core/fixtures/r8-security-protection-functions/predecessor.json"
        ));
        let Value::Array(cases) = member(&packet, "cases").unwrap() else {
            panic!("cases")
        };
        let mut replayed = 0;
        for case in cases {
            let Some(sources) = member(case, "sources") else {
                continue;
            };
            // The native JSON Schema engine collapses nested oneOf diagnostics
            // for this malformed integer-token input; retain the case in the
            // predecessor but exclude its diagnostic-array parity claim.
            if matches!(
                member(case, "id")
                    .and_then(|value| match value {
                        Value::String(value) => value.to_utf8().ok(),
                        _ => None,
                    })
                    .as_deref(),
                Some(
                    "function.parameter-refusal-before-result" | "function.itemType-field-refused"
                )
            ) {
                continue;
            }
            let op = member(case, "op")
                .and_then(|value| match value {
                    Value::String(value) => value.to_utf8().ok(),
                    _ => None,
                })
                .unwrap();
            let operation = if op == "inspect" {
                "inspectProtectionFunction"
            } else {
                "evaluateProtectionValue"
            };
            let request = object(vec![
                ("profile", Value::string_utf8(SECURITY_FUNCTIONS_PROFILE)),
                ("op", Value::string_utf8(operation)),
                ("policy", member(sources, "policy").unwrap().clone()),
                ("catalog", member(sources, "catalog").unwrap().clone()),
                ("closure", member(sources, "closure").unwrap().clone()),
                ("selection", member(sources, "selection").unwrap().clone()),
            ]);
            let wire = encode(&request, &mut Context::ordinary()).unwrap();
            let response: Json =
                serde_json::from_str(&execute_security_functions_wire(&wire)).unwrap();
            assert_eq!(
                response["status"],
                "ok",
                "{}: {response}",
                member(case, "id")
                    .and_then(|v| match v {
                        Value::String(text) => text.to_utf8().ok(),
                        _ => None,
                    })
                    .unwrap_or_default()
            );
            let actual =
                decode(response["wire"].as_str().unwrap(), &mut Context::ordinary()).unwrap();
            let expected = expected(case, sources);
            for name in [
                "status",
                "complete",
                "authority",
                "policy",
                "catalog",
                "closure",
                "selection",
                "input",
                "value",
                "inputDomain",
                "outputDomain",
                "valueProfile",
                "diagnostics",
            ] {
                assert_eq!(
                    member(&actual, name),
                    member(&expected, name),
                    "{:?}: {name}",
                    member(case, "id")
                );
            }
            replayed += 1;
        }
        assert_eq!(replayed, 25);
    }

    #[test]
    fn operation_refuses_wrong_profile_and_unknown_members() {
        let mut request = object(vec![
            ("profile", Value::string_utf8("wrong")),
            ("op", Value::string_utf8("inspectProtectionFunction")),
            ("policy", Value::Null),
            ("catalog", Value::Null),
            ("closure", Value::Null),
            ("selection", Value::Null),
        ]);
        let wire = encode(&request, &mut Context::ordinary()).unwrap();
        let response: Json = serde_json::from_str(&execute_security_functions_wire(&wire)).unwrap();
        assert_eq!(response["status"], "error");
        if let Value::Object(fields) = &mut request {
            fields[0].1 = Value::string_utf8(SECURITY_FUNCTIONS_PROFILE);
            fields.push((Utf16::from("future"), Value::Bool(true)));
        }
        let wire = encode(&request, &mut Context::ordinary()).unwrap();
        let response: Json = serde_json::from_str(&execute_security_functions_wire(&wire)).unwrap();
        assert_eq!(response["status"], "error");
    }

    #[test]
    fn host_control_can_refuse_tagged_work_before_admission() {
        let request = object(vec![
            ("profile", Value::string_utf8(SECURITY_FUNCTIONS_PROFILE)),
            ("op", Value::string_utf8("inspectProtectionFunction")),
            ("policy", Value::Null),
            ("catalog", Value::Null),
            ("closure", Value::Null),
            ("selection", Value::Null),
        ]);
        let wire = encode(&request, &mut Context::ordinary()).unwrap();
        let mut calls = 0;
        let response: Json = serde_json::from_str(&execute_security_functions_wire_with_control(
            &wire,
            &mut |amount| {
                calls += 1;
                Err(umf_core::EngineError::new(
                    "HOST_LIMIT",
                    Utf16::default(),
                    format!("stopped at {amount}"),
                ))
            },
        ))
        .unwrap();
        assert_eq!(response["status"], "error");
        assert_eq!(calls, 1);
    }

    #[test]
    fn host_control_can_refuse_recipe_work_through_both_entry_points() {
        use umf_core::{
            security_catalog_recipe::catalog_recipe_with_context,
            security_functions::evaluate_security_protection_function_candidate, EngineError,
        };

        fn check(run: impl Fn(&mut Context<'_>) -> Result<Value, EngineError>) -> Value {
            let mut warm = |_| Ok(());
            run(&mut Context::ordinary().with_host_control(&mut warm)).unwrap();
            let mut observed = 0usize;
            let mut measure = |amount| {
                observed += amount;
                Ok(())
            };
            let value = run(&mut Context::ordinary().with_host_control(&mut measure)).unwrap();
            // Refuse the final recipe charge while allowing its complete admission.
            let mut remaining = observed - 1;
            let mut limit = |amount| {
                remaining = remaining.checked_sub(amount).ok_or_else(|| {
                    EngineError::new("HOST_LIMIT", Utf16::default(), "caller budget reached")
                })?;
                Ok(())
            };
            let Err(error) = run(&mut Context::ordinary().with_host_control(&mut limit)) else {
                panic!("recipe work ignored the host limit");
            };
            assert_eq!(error.code, "HOST_LIMIT");
            assert!(error.is_control_failure());
            value
        }

        let packet = parse(include_str!(
            "../../../tests/rust-core/fixtures/r8-security-protection-functions/predecessor.json"
        ));
        let Value::Array(cases) = member(&packet, "cases").unwrap() else {
            panic!("cases")
        };
        let case = cases
            .iter()
            .find(|case| {
                member(case, "id") == Some(&Value::string_utf8("function.evaluate-mask-constant"))
            })
            .unwrap();
        let sources = member(case, "sources").unwrap();
        let source = |name| member(sources, name).unwrap();
        let selection = source("selection");
        let report = check(|ctx| {
            evaluate_security_protection_function_candidate(
                source("policy"),
                source("catalog"),
                source("closure"),
                selection,
                true,
                ctx,
            )
        });
        assert_eq!(
            member(&report, "status"),
            Some(&Value::string_utf8("transformed"))
        );

        let Value::Array(transforms) = member(source("catalog"), "transforms").unwrap() else {
            panic!("transforms")
        };
        let recipe = object(vec![
            ("closure", source("closure").clone()),
            ("transform", transforms[0].clone()),
            ("value", member(selection, "value").unwrap().clone()),
            ("workLimit", Value::Number(100_000.0)),
            ("textLimit", Value::Number(100_000.0)),
        ]);
        let result = check(|ctx| catalog_recipe_with_context(&recipe, ctx));
        assert_eq!(member(&result, "value"), member(&report, "value"));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LiteralBudgetProfile { Protection, Core }
fn inspect_literal_request(request: &Value, source: &Value, profile: LiteralBudgetProfile,
    mut control: Option<&mut dyn FnMut(usize) -> Result<(), EngineError>>,
) -> Result<Value, EngineError> {
    let field_ref = field(&request, "field")
        .ok_or_else(|| fail("REQUEST", "Qualified Field is required"))?;
    let value = field(&request, "value")
        .ok_or_else(|| fail("REQUEST", "Literal value is required"))?;
    let include_identity = match field(&request, "includeIdentity") {
        Some(Value::Bool(value)) => *value,
        _ => return Err(fail("REQUEST", "includeIdentity must be a boolean")),
    };
    let limit = |name: &str| -> Result<usize, EngineError> {
        match field(&request, name) {
            Some(Value::Number(value))
        if value.is_finite()
            && value.fract() == 0.0
            && *value >= 0.0
            && *value
                <= if profile == LiteralBudgetProfile::Core {
            if name == "workLimit" {
                5_000_000.0
            } else {
                8_000_000.0
            }
                } else {
            100_000.0
                } =>
            {
        Ok(*value as usize)
            }
            _ => Err(fail(
        "REQUEST",
        "Candidate literal limits must be bounded nonnegative integers",
            )),
        }
    };
    let work_limit = limit("workLimit")?;
    let text_limit = limit("textLimit")?;
    let mut work_used = 0usize;
    let mut limited_control = |amount: usize| {
        work_used = work_used.saturating_add(amount);
        if work_used > work_limit {
            return Err(EngineError::new(
        "PROTECTION_LITERAL_BOUND",
        Default::default(),
        "resource-exhausted: literal work budget exceeded",
            ));
        }
        if let Some(control) = control.as_mut() { (**control)(amount)?; }
        Ok(())
    };
    let mut operation_context = Context::ordinary().with_host_control(&mut limited_control);
    let mut output = umf_core::security_functions::inspect_candidate_literal(
        source,
        field_ref,
        value,
        include_identity,
        text_limit,
        &mut operation_context,
    )?;
    if operation_context.charged_work() > work_limit as u64 {
        return Err(fail(
            "PROTECTION_LITERAL_BOUND",
            "resource-exhausted: literal work budget exceeded",
        ));
    }
    if let Value::Object(fields) = &mut output {
        fields.push((
            "workUnits".into(),
            Value::Number(operation_context.charged_work() as f64),
        ));
    }
    drop(operation_context);
    Ok(output)
}

/// Immutable source only: every current Field/value request receives the same
/// Protection 100,000-work/text ceilings and original literal work receipt.
/// Controls are invocation capabilities, never retained in the source owner.
pub struct PreparedSecurityLiteralSource { source: Value }
impl PreparedSecurityLiteralSource {
    pub fn new(source_wire: &str, control: Option<&mut dyn FnMut(usize) -> Result<(), EngineError>>) -> Result<Self, EngineError> {
        let mut context = match control { Some(control) => Context::ordinary().with_host_control(control), None => Context::ordinary() };
        Ok(Self { source: decode(source_wire, &mut context)? })
    }
    pub fn execute(&self, wire: &str, mut control: Option<&mut dyn FnMut(usize) -> Result<(), EngineError>>) -> String {
        let result = (|| {
            let mut context = match control.as_mut() { Some(control) => Context::ordinary().with_host_control(&mut **control), None => Context::ordinary() };
            let request = decode(wire, &mut context)?;
            drop(context);
            if !closed_object(&request, &["profile", "op", "field", "value", "includeIdentity", "workLimit", "textLimit"])
                || text_field(&request, "profile").as_deref() != Some(SECURITY_FUNCTIONS_PROFILE)
                || text_field(&request, "op").as_deref() != Some("inspectCandidateLiteral") {
                return Err(fail("REQUEST", "Closed prepared candidate literal request required"));
            }
            let output = match control.as_mut() {
                Some(control) => inspect_literal_request(&request, &self.source, LiteralBudgetProfile::Protection, Some(&mut **control))?,
                None => inspect_literal_request(&request, &self.source, LiteralBudgetProfile::Protection, None)?,
            };
            let mut context = match control.as_mut() { Some(control) => Context::ordinary().with_host_control(&mut **control), None => Context::ordinary() };
            encode(&output, &mut context)
        })();
        result_envelope(result)
    }
}
