// SPDX-License-Identifier: MIT OR Apache-2.0
//! Bounded candidate for pure V2 protection reference recipes.
//!
//! This module composes source/domain/parameter candidates. It makes no policy,
//! authorization, native-custody, or canonical-write decision.

use crate::{
    context::Context,
    error::EngineError,
    value::{Utf16, Value, copy_json},
};

fn member<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    match value {
        Value::Object(fields) => fields
            .iter()
            .find(|(key, _)| key.equals_str(name))
            .map(|(_, value)| value),
        _ => None,
    }
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => value.to_utf8().ok(),
        _ => None,
    }
}

/// Private candidate-only bridge for source-typed literals. The SDK does not
/// export this operation; it shares Rust validation and identity semantics
/// with the current core evaluator.
pub fn inspect_candidate_literal(
    source: &Value,
    field_ref: &Value,
    value: &Value,
    include_identity: bool,
    text_limit: usize,
    context: &mut Context<'_>,
) -> Result<Value, EngineError> {
    fn literal_text_units(
        root: &Value,
        total: &mut usize,
        limit: usize,
        context: &mut Context<'_>,
    ) -> Result<(), EngineError> {
        let mut pending = vec![root];
        while let Some(value) = pending.pop() {
            context.charge_work(1, Utf16::default())?;
            match value {
                Value::String(value) => *total = total.saturating_add(value.units().len()),
                Value::Array(values) => {
                    for value in values {
                        context.charge_work(1, Utf16::default())?;
                        pending.push(value);
                    }
                }
                Value::Object(values) => {
                    for (key, value) in values {
                        context.charge_work(1, Utf16::default())?;
                        *total = total.saturating_add(key.units().len());
                        pending.push(value);
                    }
                }
                _ => {}
            }
            if *total > limit {
                return Err(EngineError::new(
                    "PROTECTION_LITERAL_BOUND",
                    Utf16::default(),
                    "resource-exhausted: literal text budget exceeded",
                ));
            }
        }
        Ok(())
    }
    let invalid_ref = || {
        EngineError::new(
            "PROTECTION_LITERAL_FIELD",
            Utf16::default(),
            "Invalid closed qualified Field reference",
        )
    };
    context.charge_work(1, Utf16::default())?;
    let Value::Object(reference) = field_ref else {
        return Err(invalid_ref());
    };
    if reference.len() != 3 {
        return Err(invalid_ref());
    }
    let mut document_id: Option<&Utf16> = None;
    let mut module_id: Option<&Utf16> = None;
    let mut element_id: Option<&Utf16> = None;
    for (key, value) in reference {
        let Value::String(value) = value else {
            return Err(invalid_ref());
        };
        if value.units().is_empty() {
            return Err(invalid_ref());
        }
        let slot = if key == &Utf16::from("documentId") {
            &mut document_id
        } else if key == &Utf16::from("moduleId") {
            &mut module_id
        } else if key == &Utf16::from("elementId") {
            &mut element_id
        } else {
            return Err(invalid_ref());
        };
        if slot.replace(value).is_some() {
            return Err(invalid_ref());
        }
    }
    let (Some(document_id), Some(module_id), Some(element_id)) =
        (document_id, module_id, element_id)
    else {
        return Err(invalid_ref());
    };
    if !matches!(member(source, "id"), Some(Value::String(id)) if id == document_id) {
        return Err(EngineError::new(
            "PROTECTION_LITERAL_FIELD",
            Utf16::default(),
            "Field document does not match source",
        ));
    }
    context.charge_work(1, Utf16::default())?;
    let modules = match member(source, "modules") {
        Some(Value::Array(modules)) => modules,
        _ => {
            return Err(EngineError::new(
                "PROTECTION_LITERAL_FIELD",
                Utf16::default(),
                "Source modules are required",
            ));
        }
    };
    let mut selected_field = None;
    for module in modules {
        context.charge_work(1, Utf16::default())?;
        if !matches!(member(module, "id"), Some(Value::String(id)) if id == module_id) {
            continue;
        }
        let Some(Value::Array(elements)) = member(module, "elements") else {
            continue;
        };
        for element in elements {
            context.charge_work(1, Utf16::default())?;
            if matches!(member(element, "id"), Some(Value::String(id)) if id == element_id) {
                selected_field = Some(element);
                break;
            }
        }
        if selected_field.is_some() {
            break;
        }
    }
    let field = selected_field.ok_or_else(|| {
        EngineError::new(
            "PROTECTION_LITERAL_FIELD",
            Utf16::default(),
            "Field is missing from source",
        )
    })?;
    if !matches!(member(field, "kind"), Some(Value::String(kind)) if kind == &Utf16::from("field"))
    {
        return Err(EngineError::new(
            "PROTECTION_LITERAL_FIELD",
            Utf16::default(),
            "Selected element is not a Field",
        ));
    }
    // Field definitions belong to the admitted source. Charge the lookup and
    // traversal as work, and reserve the shared text ledger for literal data.
    let source_text_limit = context.limits().max_text_units;
    let mut source_text_units = 0;
    literal_text_units(field, &mut source_text_units, source_text_limit, context)?;
    let mut input_text_units = 0usize;
    literal_text_units(value, &mut input_text_units, text_limit, context)?;
    let engine = crate::security_parameters::core_engine_ref()?;
    engine.check_schema_literal_public(source, field, value, context)?;
    let identity = if include_identity {
        Some(
            crate::literal::literal_identity(field, value, engine.policy(), context)?.ok_or_else(
                || {
                    EngineError::new(
                        "PROTECTION_LITERAL_IDENTITY",
                        Utf16::default(),
                        "Typed literal identity is unavailable",
                    )
                },
            )?,
        )
    } else {
        None
    };
    let mut identity_text = Value::Null;
    if let Some(identity) = identity {
        identity_text = Value::String(identity);
    }
    let identity_units = match &identity_text {
        Value::String(identity) => identity.units().len(),
        _ => 0,
    };
    let text_units = input_text_units.saturating_add(identity_units);
    if text_units > text_limit {
        return Err(EngineError::new(
            "PROTECTION_LITERAL_BOUND",
            Utf16::default(),
            "resource-exhausted: literal text budget exceeded",
        ));
    }
    Ok(Value::Object(vec![
        ("identity".into(), identity_text),
        ("identityUnits".into(), Value::Number(identity_units as f64)),
        ("textUnits".into(), Value::Number(text_units as f64)),
    ]))
}

fn item(value: Option<&Value>, index: usize) -> Option<&Value> {
    match value? {
        Value::Array(values) => values.get(index),
        _ => None,
    }
}

fn diagnostic(code: &str, path: &str, message: &str, severity: &str) -> Value {
    Value::Object(vec![
        ("code".into(), Value::string_utf8(code)),
        ("path".into(), Value::string_utf8(path)),
        ("message".into(), Value::string_utf8(message)),
        ("severity".into(), Value::string_utf8(severity)),
    ])
}

fn reference_warning() -> Value {
    Value::Object(vec![
        (
            "code".into(),
            Value::string_utf8("PROTECTION_REFERENCE_ONLY"),
        ),
        ("path".into(), Value::string_utf8("")),
        ("severity".into(), Value::string_utf8("warning")),
        (
            "message".into(),
            Value::string_utf8(
                "Pure reference recipe only; no policy decision, property-fact proof, actual compiler lineage or native authority",
            ),
        ),
    ])
}

fn error_diagnostic(error: &EngineError) -> Value {
    Value::Object(vec![
        ("code".into(), Value::string_utf8(&error.code)),
        ("path".into(), Value::String(error.path.clone())),
        ("message".into(), Value::String(error.message.clone())),
        ("severity".into(), Value::string_utf8("error")),
    ])
}

fn has_errors(diagnostics: &[Value]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| member(diagnostic, "severity").and_then(text).as_deref() == Some("error"))
}

fn finish(
    status: &str,
    policy: &Value,
    catalog: &Value,
    closure: &Value,
    selection: &Value,
    input: &Value,
    value: &Value,
    input_domain: &Value,
    output_domain: &Value,
    diagnostics: Vec<Value>,
) -> Value {
    Value::Object(vec![
        ("status".into(), Value::string_utf8(status)),
        ("complete".into(), Value::Bool(false)),
        ("authority".into(), Value::Bool(false)),
        ("policy".into(), policy.clone()),
        ("catalog".into(), catalog.clone()),
        ("closure".into(), closure.clone()),
        ("selection".into(), selection.clone()),
        ("input".into(), input.clone()),
        (
            "value".into(),
            if status == "transformed" {
                value.clone()
            } else {
                Value::Null
            },
        ),
        ("inputDomain".into(), input_domain.clone()),
        ("outputDomain".into(), output_domain.clone()),
        ("valueProfile".into(), Value::Null),
        ("diagnostics".into(), Value::Array(diagnostics)),
    ])
}

fn index(value: &Value) -> Option<usize> {
    match value {
        Value::Number(number)
            if number.is_finite()
                && number.fract() == 0.0
                && *number >= 0.0
                && *number <= 9_007_199_254_740_991.0
                && *number < usize::MAX as f64 =>
        {
            Some(*number as usize)
        }
        _ => None,
    }
}

fn closed_selection(selection: &Value, evaluate: bool) -> bool {
    let Value::Object(fields) = selection else {
        return false;
    };
    let names: &[&str] = if evaluate {
        &["ruleIndex", "disclosureIndex", "value"]
    } else {
        &["ruleIndex", "disclosureIndex"]
    };
    fields.len() == names.len()
        && names
            .iter()
            .all(|name| fields.iter().any(|(key, _)| key == &Utf16::from(*name)))
        && index(member(selection, "ruleIndex").unwrap()).is_some()
        && index(member(selection, "disclosureIndex").unwrap()).is_some()
}

fn same_reference(left: &Value, right: &Value) -> bool {
    ["documentId", "moduleId", "elementId"]
        .iter()
        .all(|name| member(left, name) == member(right, name))
}

fn fail(diagnostics: &mut Vec<Value>, code: &str, message: &str) {
    diagnostics.push(diagnostic(code, "", message, "error"));
}

/// Evaluate or inspect only the exact `mask/constant` and `mask/null-out`
/// signatures over the already admitted source/domain/parameter candidate.
pub fn evaluate_security_protection_function_candidate(
    policy_input: &Value,
    catalog_input: &Value,
    closure_input: &Value,
    selection_input: &Value,
    evaluate: bool,
    context: &mut Context<'_>,
) -> Result<Value, EngineError> {
    let parameters = crate::security_parameters::validate_security_protection_parameters_candidate(
        policy_input,
        catalog_input,
        closure_input,
        context,
    )?;
    let policy = member(&parameters, "policy")
        .cloned()
        .unwrap_or(Value::Null);
    let catalog = member(&parameters, "catalog")
        .cloned()
        .unwrap_or(Value::Null);
    let closure = member(&parameters, "closure")
        .cloned()
        .unwrap_or(Value::Null);
    let mut diagnostics = match member(&parameters, "diagnostics") {
        Some(Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    };
    let mut selection = Value::Null;
    let mut input = Value::Null;
    let mut value = Value::Null;
    let input_domain = Value::Null;
    let output_domain = Value::Null;
    match copy_json(selection_input, context) {
        Ok(copy) => selection = copy,
        Err(error) if error.is_control_failure() => return Err(error),
        Err(error) => {
            diagnostics.push(error_diagnostic(&error));
            return Ok(finish(
                "refused",
                &policy,
                &catalog,
                &closure,
                &selection,
                &input,
                &value,
                &input_domain,
                &output_domain,
                diagnostics,
            ));
        }
    }
    if !closed_selection(&selection, evaluate) {
        fail(
            &mut diagnostics,
            "PROTECTION_FUNCTION",
            "Closed selection with nonnegative safe indices and explicit present value required",
        );
    } else if evaluate {
        input = member(&selection, "value").cloned().unwrap_or(Value::Null);
    }
    if has_errors(&diagnostics)
        || member(&parameters, "status").and_then(text).as_deref() != Some("validated-parameters")
    {
        return Ok(finish(
            "refused",
            &policy,
            &catalog,
            &closure,
            &selection,
            &input,
            &value,
            &input_domain,
            &output_domain,
            diagnostics,
        ));
    }

    let rule_index = index(member(&selection, "ruleIndex").unwrap()).unwrap();
    let disclosure_index = index(member(&selection, "disclosureIndex").unwrap()).unwrap();
    let rule = item(member(&policy, "rules"), rule_index).unwrap_or(&Value::Null);
    let disclosure = item(member(rule, "disclosure"), disclosure_index).unwrap_or(&Value::Null);
    let Some(disposition) = member(disclosure, "disposition") else {
        fail(
            &mut diagnostics,
            "PROTECTION_FUNCTION",
            "Actual selected catalog disposition required",
        );
        return Ok(finish(
            "refused",
            &policy,
            &catalog,
            &closure,
            &selection,
            &input,
            &value,
            &input_domain,
            &output_domain,
            diagnostics,
        ));
    };
    if member(disposition, "kind").and_then(text).as_deref() != Some("transformed")
        || member(disposition, "vocabulary").and_then(text).as_deref()
            != Some("umf.security.protection")
    {
        fail(
            &mut diagnostics,
            "PROTECTION_FUNCTION",
            "Actual selected catalog disposition required",
        );
        return Ok(finish(
            "refused",
            &policy,
            &catalog,
            &closure,
            &selection,
            &input,
            &value,
            &input_domain,
            &output_domain,
            diagnostics,
        ));
    }
    let transform = match member(&catalog, "transforms") {
        Some(Value::Array(transforms)) => transforms.iter().find(|transform| {
            member(transform, "id") == member(disposition, "transform")
                && member(transform, "version") == member(disposition, "version")
        }),
        _ => None,
    };
    let Some(transform) = transform else {
        fail(
            &mut diagnostics,
            "PROTECTION_FUNCTION",
            "Exact selected transform missing",
        );
        return Ok(finish(
            "refused",
            &policy,
            &catalog,
            &closure,
            &selection,
            &input,
            &value,
            &input_domain,
            &output_domain,
            diagnostics,
        ));
    };
    let operation = format!(
        "{}/{}",
        member(transform, "kind").and_then(text).unwrap_or_default(),
        member(transform, "function")
            .and_then(text)
            .unwrap_or_default()
    );
    let input_ref = member(transform, "inputDomain").unwrap_or(&Value::Null);
    let output_ref = member(transform, "outputDomain").unwrap_or(&Value::Null);
    let disclosure = item(
        member(
            item(member(&policy, "rules"), rule_index).unwrap_or(&Value::Null),
            "disclosure",
        ),
        disclosure_index,
    )
    .unwrap_or(&Value::Null);
    if !same_reference(
        member(disclosure, "field").unwrap_or(&Value::Null),
        input_ref,
    ) || !same_reference(disposition_field(disposition), output_ref)
    {
        fail(
            &mut diagnostics,
            "PROTECTION_FUNCTION",
            "Selected policy input/output Fields must equal the exact transform domains; no inferred domain inclusion",
        );
        return Ok(finish(
            "refused",
            &policy,
            &catalog,
            &closure,
            &selection,
            &input,
            &value,
            &input_domain,
            &output_domain,
            diagnostics,
        ));
    }
    if !matches!(
        operation.as_str(),
        "mask/constant"
            | "mask/null-out"
            | "mask/partial"
            | "mask/fixed-length-redact"
            | "generalize/prefix-only"
            | "generalize/range-bucket"
            | "generalize/truncate-date"
    ) {
        fail(
            &mut diagnostics,
            "PROTECTION_FUNCTION",
            "Transform has no qualified pure reference recipe; native/keyed/vault code is never executed",
        );
        return Ok(finish(
            "refused",
            &policy,
            &catalog,
            &closure,
            &selection,
            &input,
            &value,
            &input_domain,
            &output_domain,
            diagnostics,
        ));
    }
    if member(transform, "determinism").and_then(text).as_deref() != Some("deterministic")
        || member(transform, "reversibility").and_then(text).as_deref() != Some("none")
    {
        fail(
            &mut diagnostics,
            "PROTECTION_FUNCTION",
            "Pure reference function requires deterministic/non-reversing declaration",
        );
        return Ok(finish(
            "refused",
            &policy,
            &catalog,
            &closure,
            &selection,
            &input,
            &value,
            &input_domain,
            &output_domain,
            diagnostics,
        ));
    }
    let recipe = match crate::security_catalog_recipe::run_catalog_recipe(
        &closure,
        transform,
        evaluate.then_some(&input),
        100_000,
        100_000,
        context,
        || diagnostics.push(reference_warning()),
    ) {
        Ok(recipe) => recipe,
        Err(error) if error.is_control_failure() => return Err(error),
        Err(error) => {
            diagnostics.push(error_diagnostic(&error));
            return Ok(finish(
                "refused",
                &policy,
                &catalog,
                &closure,
                &selection,
                &input,
                &value,
                input_ref,
                output_ref,
                diagnostics,
            ));
        }
    };
    value = member(&recipe, "value").cloned().unwrap_or(Value::Null);
    let mut result = finish(
        if evaluate {
            "transformed"
        } else {
            "reference-ready"
        },
        &policy,
        &catalog,
        &closure,
        &selection,
        &input,
        &value,
        input_ref,
        output_ref,
        diagnostics,
    );
    if let Value::Object(fields) = &mut result {
        if let Some((_, profile)) = fields
            .iter_mut()
            .find(|(name, _)| name.equals_str("valueProfile"))
        {
            *profile = member(&recipe, "valueProfile")
                .cloned()
                .unwrap_or(Value::Null);
        }
    }
    Ok(result)
}

fn disposition_field(disposition: &Value) -> &Value {
    member(disposition, "field").unwrap_or(&Value::Null)
}
