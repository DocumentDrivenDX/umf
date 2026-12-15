// SPDX-License-Identifier: MIT OR Apache-2.0
//! Field-default conformance for the Avro carrier profile (CONTRACT-007).
//!
//! The bounded avsc 5.7.9 validation profile compiles a field default only
//! when it agrees with the declared carrier: primitives accept their JSON kind
//! (int and long additionally require an integer value inside the carrier
//! range), enums accept one of their symbols, array defaults check every
//! element against `items`, map defaults check every value against `values`,
//! record and error defaults check every retained member against its declared
//! field and reject a declared field the default omits without a default of its
//! own, fixed defaults must be strings of exactly `size` characters, and union
//! defaults must agree with the FIRST union branch (also for unions nested
//! inside array items, map values and record members). Named references
//! resolve through the collected registry. Anything the profile rejects or
//! cannot interpret — including unresolved names — is reported as
//! `AVRO_VALIDATOR_LIMIT` data rather than silently accepted, so a document
//! can never stay inspection-complete with a present default left unchecked.
//! The structural inspector still reports retention notices separately.

use crate::{
    context::Context,
    error::EngineError,
    native_json::{NativeJsonNode as N, NativeJsonTree},
    value::Utf16,
};
use std::collections::BTreeMap;

/// One default value the qualified profile cannot compile.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefaultFinding {
    /// `None` selects the primary root tree; `Some(index)` selects the ordered
    /// dependency at that index.
    pub dependency: Option<usize>,
    /// RFC 6901 pointer segments (escaped) relative to the selected tree root,
    /// addressing the offending `default` member.
    pub path: Vec<Vec<u16>>,
    pub message: Utf16,
}

enum Mismatch {
    /// The default's JSON kind disagrees with its declared carrier, or a union
    /// default disagrees with its first branch.
    Primitive,
    /// The default string is not one of the enum's symbols.
    EnumSymbols,
    /// A record default omits a declared field that has no default of its own.
    MissingField,
}

/// Outcome of checking one present default against one declared carrier.
enum Verdict {
    /// The default conforms; the bounded profile would compile it.
    Conforms,
    /// The default definitely does not conform; the avsc compiler rejects it.
    Reject(Mismatch),
    /// The bounded profile cannot decide this default (unresolved name, unknown
    /// carrier, malformed declaration); report it instead of dropping it.
    Uninterpretable,
}

/// Check every record and error field default across `root` and the ordered
/// dependencies. Named-type registration follows the same order the structural
/// inspector uses: dependency roots first, then the root tree. Never mutates
/// any source tree.
pub fn check_field_defaults(
    root: &NativeJsonTree,
    dependencies: &[&NativeJsonTree],
    ctx: &mut Context<'_>,
) -> Result<Vec<DefaultFinding>, EngineError> {
    let mut registry: BTreeMap<Vec<u16>, &N> = BTreeMap::new();
    let mut visited = 0usize;
    for tree in dependencies {
        collect_names(tree.root(), &[], &mut registry, &mut visited, ctx)?;
    }
    collect_names(root.root(), &[], &mut registry, &mut visited, ctx)?;
    let mut findings = Vec::new();
    for (index, tree) in dependencies.iter().enumerate() {
        check_node(
            tree.root(),
            &[],
            &mut Vec::new(),
            &registry,
            &mut findings,
            &mut visited,
            0,
            Some(index),
            ctx,
        )?;
    }
    check_node(
        root.root(),
        &[],
        &mut Vec::new(),
        &registry,
        &mut findings,
        &mut visited,
        0,
        None,
        ctx,
    )?;
    Ok(findings)
}

fn charge_visit(
    path: &[Vec<u16>],
    depth: usize,
    visited: &mut usize,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    *visited = visited
        .checked_add(1)
        .ok_or_else(|| limit("Avro default-check node count overflow"))?;
    if depth > ctx.limits().max_depth || *visited > ctx.limits().max_values {
        return Err(limit("Avro default-check limit exceeded"));
    }
    let cost = path.iter().map(|segment| segment.len()).sum::<usize>() + depth + 1;
    ctx.charge_work(cost, Utf16::default())
}

/// Register every named definition's full name, first definition wins, mirroring
/// the structural inspector's dependency-then-root registration order.
fn collect_names<'a>(
    node: &'a N,
    namespace: &[u16],
    registry: &mut BTreeMap<Vec<u16>, &'a N>,
    visited: &mut usize,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    charge_visit(&[], 0, visited, ctx)?;
    match node {
        N::Object(members) => {
            let ty = string(member(members, "type"))
                .map(Utf16::units)
                .unwrap_or(&[]);
            if one_of(ty, &["record", "error", "enum", "fixed"]) {
                if let Some(name) = string(member(members, "name")) {
                    let full = qualify(name.units(), &child_namespace(node, members, namespace));
                    registry.entry(full).or_insert(node);
                }
            }
            let child_namespace = child_namespace(node, members, namespace);
            for (_, value) in members {
                collect_names(value, child_namespace.as_slice(), registry, visited, ctx)?;
            }
        }
        N::Array(items) => {
            for item in items {
                collect_names(item, namespace, registry, visited, ctx)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn check_node(
    node: &N,
    namespace: &[u16],
    path: &mut Vec<Vec<u16>>,
    registry: &BTreeMap<Vec<u16>, &N>,
    out: &mut Vec<DefaultFinding>,
    visited: &mut usize,
    depth: usize,
    dependency: Option<usize>,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    charge_visit(path, depth, visited, ctx)?;
    match node {
        N::Object(members) => {
            let ty = string(member(members, "type"))
                .map(Utf16::units)
                .unwrap_or(&[]);
            // Field type names resolve inside the record's own namespace scope,
            // mirroring the structural inspector.
            let field_namespace = child_namespace(node, members, namespace);
            if one_of(ty, &["record", "error"]) {
                if let Some(N::Array(fields)) = member(members, "fields") {
                    if fields.len() > ctx.limits().max_values.saturating_sub(*visited) {
                        return Err(limit("Avro field count limit exceeded"));
                    }
                    for (index, field) in fields.iter().enumerate() {
                        path.push(seg("fields"));
                        path.push(index.to_string().bytes().map(u16::from).collect());
                        check_field_default(
                            field,
                            field_namespace.as_slice(),
                            path,
                            registry,
                            out,
                            visited,
                            dependency,
                            ctx,
                        )?;
                        path.pop();
                        path.pop();
                    }
                }
            }
            // An enum declaration's own retained default member compiles against
            // its symbols exactly like a field default; report failures instead
            // of dropping them unchecked.
            if eq(ty, b"enum") {
                if let Some(default_value) = member(members, "default") {
                    let verdict = symbols_verdict(default_value, members);
                    if !matches!(verdict, Verdict::Conforms) {
                        let name = string(member(members, "name"))
                            .map(|name| String::from_utf16_lossy(name.units()))
                            .unwrap_or_default();
                        let subject = if name.is_empty() {
                            "Enum".to_string()
                        } else {
                            format!("Enum '{name}'")
                        };
                        emit_default_finding(out, ctx, path, &subject, false, verdict, dependency)?;
                    }
                }
            }
            // Recurse through every retained member so inline records, union
            // branches and container items reach their own field defaults.
            let child_namespace = child_namespace(node, members, namespace);
            for (key, value) in members {
                path.push(escape_segment(key.units()));
                check_node(
                    value,
                    child_namespace.as_slice(),
                    path,
                    registry,
                    out,
                    visited,
                    depth + 1,
                    dependency,
                    ctx,
                )?;
                path.pop();
            }
        }
        N::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                path.push(index.to_string().bytes().map(u16::from).collect());
                check_node(
                    item,
                    namespace,
                    path,
                    registry,
                    out,
                    visited,
                    depth + 1,
                    dependency,
                    ctx,
                )?;
                path.pop();
            }
        }
        _ => {}
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn check_field_default(
    field: &N,
    namespace: &[u16],
    path: &Vec<Vec<u16>>,
    registry: &BTreeMap<Vec<u16>, &N>,
    out: &mut Vec<DefaultFinding>,
    visited: &mut usize,
    dependency: Option<usize>,
    ctx: &mut Context<'_>,
) -> Result<(), EngineError> {
    let N::Object(members) = field else {
        return Ok(());
    };
    let Some(default_value) = member(members, "default") else {
        return Ok(());
    };
    let Some(type_node) = member(members, "type") else {
        return Ok(());
    };
    let verdict = match_type(
        default_value,
        type_node,
        namespace,
        registry,
        path,
        0,
        visited,
        ctx,
    )?;
    if matches!(verdict, Verdict::Conforms) {
        return Ok(());
    }
    let name = string(member(members, "name"))
        .map(|name| String::from_utf16_lossy(name.units()))
        .unwrap_or_else(|| "field".to_string());
    emit_default_finding(
        out,
        ctx,
        path,
        &format!("Field '{name}'"),
        matches!(type_node, N::Array(_)),
        verdict,
        dependency,
    )
}

/// Record one non-conforming default as an `AVRO_VALIDATOR_LIMIT` finding under
/// `<path>/default`; `union_typed` selects the first-branch wording.
#[allow(clippy::too_many_arguments)]
fn emit_default_finding(
    out: &mut Vec<DefaultFinding>,
    ctx: &mut Context<'_>,
    path: &Vec<Vec<u16>>,
    subject: &str,
    union_typed: bool,
    verdict: Verdict,
    dependency: Option<usize>,
) -> Result<(), EngineError> {
    if out.len() >= ctx.limits().max_values {
        return Err(limit("Avro default-check diagnostic limit exceeded"));
    }
    let message = match verdict {
        Verdict::Reject(Mismatch::Primitive) if union_typed => {
            format!("{subject} default does not match the first union branch")
        }
        Verdict::Reject(Mismatch::Primitive) => {
            format!("{subject} default does not match its declared type")
        }
        Verdict::Reject(Mismatch::MissingField) => {
            format!("{subject} default omits a field that has no default of its own")
        }
        Verdict::Reject(Mismatch::EnumSymbols) => {
            format!("{subject} default is not one of the enum symbols")
        }
        Verdict::Uninterpretable => format!(
            "{subject} default could not be interpreted by the bounded validation profile; retained exactly"
        ),
        Verdict::Conforms => return Ok(()),
    };
    let message = Utf16::from(message);
    let cost = path
        .iter()
        .map(|segment| segment.len())
        .sum::<usize>()
        .saturating_add(message.len())
        .saturating_add(1);
    ctx.charge_work(cost, Utf16::default())?;
    let mut segments = path.clone();
    segments.push(seg("default"));
    out.push(DefaultFinding {
        dependency,
        path: segments,
        message,
    });
    Ok(())
}

/// A named definition introduces its own namespace for nested definitions; other
/// nodes inherit the enclosing namespace.
fn child_namespace(node: &N, members: &[(Utf16, N)], namespace: &[u16]) -> Vec<u16> {
    let owned;
    let result = match node {
        N::Object(_) => {
            let ty = string(member(members, "type"))
                .map(Utf16::units)
                .unwrap_or(&[]);
            if !one_of(ty, &["record", "error", "enum", "fixed"]) {
                return namespace.to_vec();
            }
            let Some(name) = string(member(members, "name")) else {
                return namespace.to_vec();
            };
            let own = string(member(members, "namespace"))
                .map(Utf16::units)
                .unwrap_or(namespace);
            owned = namespace_of(&qualify(name.units(), own));
            owned.as_slice()
        }
        _ => namespace,
    };
    result.to_vec()
}

#[allow(clippy::too_many_arguments)]
fn match_type(
    default_value: &N,
    type_node: &N,
    namespace: &[u16],
    registry: &BTreeMap<Vec<u16>, &N>,
    path: &[Vec<u16>],
    depth: usize,
    visited: &mut usize,
    ctx: &mut Context<'_>,
) -> Result<Verdict, EngineError> {
    match type_node {
        N::Array(branches) => {
            // avsc 5.7.9 compiles a union default only against the first branch.
            let Some(first) = branches.first() else {
                return Ok(Verdict::Uninterpretable);
            };
            if matches!(default_value, N::Null) {
                return Ok(match branch_type_name(first) {
                    Some(name) if eq(name, b"null") => Verdict::Conforms,
                    _ => Verdict::Reject(Mismatch::Primitive),
                });
            }
            interpret(
                default_value,
                first,
                namespace,
                registry,
                path,
                depth,
                visited,
                ctx,
            )
        }
        single => interpret(
            default_value,
            single,
            namespace,
            registry,
            path,
            depth,
            visited,
            ctx,
        ),
    }
}

/// Decide one default against one declared carrier. Container and record
/// defaults are interpreted recursively member by member, so no present default
/// escapes inspection inside the bounded profile.
#[allow(clippy::too_many_arguments)]
fn interpret(
    default_value: &N,
    type_node: &N,
    namespace: &[u16],
    registry: &BTreeMap<Vec<u16>, &N>,
    path: &[Vec<u16>],
    depth: usize,
    visited: &mut usize,
    ctx: &mut Context<'_>,
) -> Result<Verdict, EngineError> {
    charge_visit(path, depth, visited, ctx)?;
    match type_node {
        N::String(name) => {
            if primitive(name.units()) {
                return Ok(kind_verdict(default_value, name.units()));
            }
            named_default(
                default_value,
                name,
                namespace,
                registry,
                path,
                depth,
                visited,
                ctx,
            )
        }
        N::Object(members) => {
            let Some(inner) = string(member(members, "type")) else {
                return Ok(Verdict::Uninterpretable);
            };
            if primitive(inner.units()) {
                return Ok(kind_verdict(default_value, inner.units()));
            }
            if eq(inner.units(), b"enum") {
                return Ok(symbols_verdict(default_value, members));
            }
            if eq(inner.units(), b"array") {
                return array_default(
                    default_value,
                    members,
                    namespace,
                    registry,
                    path,
                    depth,
                    visited,
                    ctx,
                );
            }
            if eq(inner.units(), b"map") {
                return map_default(
                    default_value,
                    members,
                    namespace,
                    registry,
                    path,
                    depth,
                    visited,
                    ctx,
                );
            }
            if one_of(inner.units(), &["record", "error"]) {
                return record_default(
                    default_value,
                    type_node,
                    namespace,
                    registry,
                    path,
                    depth,
                    visited,
                    ctx,
                );
            }
            if eq(inner.units(), b"fixed") {
                return Ok(fixed_verdict(default_value, members));
            }
            Ok(Verdict::Uninterpretable)
        }
        _ => Ok(Verdict::Uninterpretable),
    }
}

/// Resolve a named reference through the collected registry. Enum symbols,
/// record and error field defaults and fixed sizes are decidable; unresolved
/// names and other carriers stay explicit findings instead of silent drops.
#[allow(clippy::too_many_arguments)]
fn named_default(
    default_value: &N,
    name: &Utf16,
    namespace: &[u16],
    registry: &BTreeMap<Vec<u16>, &N>,
    path: &[Vec<u16>],
    depth: usize,
    visited: &mut usize,
    ctx: &mut Context<'_>,
) -> Result<Verdict, EngineError> {
    let full = qualify(name.units(), namespace);
    let Some(definition) = registry.get(&full).copied() else {
        return Ok(Verdict::Uninterpretable);
    };
    let N::Object(members) = definition else {
        return Ok(Verdict::Uninterpretable);
    };
    let Some(inner) = string(member(members, "type")) else {
        return Ok(Verdict::Uninterpretable);
    };
    if eq(inner.units(), b"enum") {
        return Ok(symbols_verdict(default_value, members));
    }
    if one_of(inner.units(), &["record", "error"]) {
        // Inner names resolve inside the definition's own namespace scope, not
        // the reference site's; the full registry name carries that scope.
        let definition_namespace = namespace_of(&full);
        return record_default(
            default_value,
            definition,
            definition_namespace.as_slice(),
            registry,
            path,
            depth,
            visited,
            ctx,
        );
    }
    if eq(inner.units(), b"fixed") {
        return Ok(fixed_verdict(default_value, members));
    }
    Ok(Verdict::Uninterpretable)
}

/// Every retained member of a record default must match its declared field;
/// a member without a matching field cannot be interpreted and stays a finding,
/// and a declared field the default omits without a default of its own is an
/// avsc-compiler rejection. Members apply the union first-branch rule too.
#[allow(clippy::too_many_arguments)]
fn record_default(
    default_value: &N,
    definition: &N,
    namespace: &[u16],
    registry: &BTreeMap<Vec<u16>, &N>,
    path: &[Vec<u16>],
    depth: usize,
    visited: &mut usize,
    ctx: &mut Context<'_>,
) -> Result<Verdict, EngineError> {
    let N::Object(members) = default_value else {
        return Ok(Verdict::Reject(Mismatch::Primitive));
    };
    let N::Object(definition_members) = definition else {
        return Ok(Verdict::Uninterpretable);
    };
    let Some(N::Array(fields)) = member(definition_members, "fields") else {
        return Ok(Verdict::Uninterpretable);
    };
    if fields.len() > ctx.limits().max_values.saturating_sub(*visited) {
        return Err(limit("Avro field count limit exceeded"));
    }
    // Field types resolve inside the record's own namespace scope, mirroring
    // the structural inspector.
    let field_namespace = child_namespace(definition, definition_members, namespace);
    let mut rejection: Option<Mismatch> = None;
    let mut uninterpretable = false;
    for (key, value) in members {
        let matched = fields.iter().find(|field| {
            matches!(field, N::Object(field_members)
                if string(member(field_members, "name")) == Some(key))
        });
        let Some(N::Object(field_members)) = matched else {
            return Ok(Verdict::Uninterpretable);
        };
        let Some(type_node) = member(field_members, "type") else {
            return Ok(Verdict::Uninterpretable);
        };
        merge_verdict(
            &mut rejection,
            &mut uninterpretable,
            match_type(
                value,
                type_node,
                field_namespace.as_slice(),
                registry,
                path,
                depth + 1,
                visited,
                ctx,
            )?,
        );
    }
    // avsc 5.7.9 rejects a record default that omits a declared field unless
    // that field carries a default of its own.
    for field in fields {
        let N::Object(field_members) = field else {
            return Ok(Verdict::Uninterpretable);
        };
        let Some(field_name) = string(member(field_members, "name")) else {
            return Ok(Verdict::Uninterpretable);
        };
        let retained = members.iter().any(|(key, _)| key == field_name);
        if !retained && member(field_members, "default").is_none() {
            if rejection.is_none() {
                rejection = Some(Mismatch::MissingField);
            }
        }
    }
    Ok(final_verdict(rejection, uninterpretable))
}

/// Every element of an array default must conform to `items`; containers do not
/// introduce namespaces, so elements resolve in the enclosing scope. A union
/// `items` carrier applies the first-branch rule per element.
#[allow(clippy::too_many_arguments)]
fn array_default(
    default_value: &N,
    members: &[(Utf16, N)],
    namespace: &[u16],
    registry: &BTreeMap<Vec<u16>, &N>,
    path: &[Vec<u16>],
    depth: usize,
    visited: &mut usize,
    ctx: &mut Context<'_>,
) -> Result<Verdict, EngineError> {
    let Some(items_schema) = member(members, "items") else {
        return Ok(Verdict::Uninterpretable);
    };
    let N::Array(items) = default_value else {
        return Ok(Verdict::Reject(Mismatch::Primitive));
    };
    if items.len() > ctx.limits().max_values.saturating_sub(*visited) {
        return Err(limit("Avro default-check element limit exceeded"));
    }
    let mut rejection: Option<Mismatch> = None;
    let mut uninterpretable = false;
    for item in items {
        merge_verdict(
            &mut rejection,
            &mut uninterpretable,
            match_type(
                item,
                items_schema,
                namespace,
                registry,
                path,
                depth + 1,
                visited,
                ctx,
            )?,
        );
    }
    Ok(final_verdict(rejection, uninterpretable))
}

/// Every value of a map default must conform to `values`, resolved in the
/// enclosing namespace scope. A union `values` carrier applies the first-branch
/// rule per value.
#[allow(clippy::too_many_arguments)]
fn map_default(
    default_value: &N,
    members: &[(Utf16, N)],
    namespace: &[u16],
    registry: &BTreeMap<Vec<u16>, &N>,
    path: &[Vec<u16>],
    depth: usize,
    visited: &mut usize,
    ctx: &mut Context<'_>,
) -> Result<Verdict, EngineError> {
    let Some(values_schema) = member(members, "values") else {
        return Ok(Verdict::Uninterpretable);
    };
    let N::Object(entries) = default_value else {
        return Ok(Verdict::Reject(Mismatch::Primitive));
    };
    if entries.len() > ctx.limits().max_values.saturating_sub(*visited) {
        return Err(limit("Avro default-check entry limit exceeded"));
    }
    let mut rejection: Option<Mismatch> = None;
    let mut uninterpretable = false;
    for (_, value) in entries {
        merge_verdict(
            &mut rejection,
            &mut uninterpretable,
            match_type(
                value,
                values_schema,
                namespace,
                registry,
                path,
                depth + 1,
                visited,
                ctx,
            )?,
        );
    }
    Ok(final_verdict(rejection, uninterpretable))
}

/// A fixed default must be a string of exactly `size` characters, each within
/// the 255-code-unit range Avro encodes per character.
fn fixed_verdict(default_value: &N, definition: &[(Utf16, N)]) -> Verdict {
    let Some(N::Number(token)) = member(definition, "size") else {
        return Verdict::Uninterpretable;
    };
    let Ok(size) = token.parse::<usize>() else {
        return Verdict::Uninterpretable;
    };
    let N::String(text) = default_value else {
        return Verdict::Reject(Mismatch::Primitive);
    };
    let units = text.units();
    if units.len() != size || units.iter().any(|unit| *unit > 0xff) {
        Verdict::Reject(Mismatch::Primitive)
    } else {
        Verdict::Conforms
    }
}

fn kind_verdict(default_value: &N, primitive: &[u16]) -> Verdict {
    let conforms = if eq(primitive, b"null") {
        matches!(default_value, N::Null)
    } else if eq(primitive, b"boolean") {
        matches!(default_value, N::Boolean(_))
    } else if eq(primitive, b"int") {
        integer_default(default_value, i32::MIN as i128, i32::MAX as i128)
    } else if eq(primitive, b"long") {
        integer_default(default_value, i64::MIN as i128, i64::MAX as i128)
    } else if one_of(primitive, &["float", "double"]) {
        matches!(default_value, N::Number(_))
    } else if one_of(primitive, &["string", "bytes"]) {
        matches!(default_value, N::String(_))
    } else {
        // Unreachable for registered primitives; conservative retention.
        return Verdict::Uninterpretable;
    };
    if conforms {
        Verdict::Conforms
    } else {
        Verdict::Reject(Mismatch::Primitive)
    }
}

/// An int or long default must be an integer value inside the carrier range;
/// fractional numbers such as `1.5` are avsc-compiler failures, while float and
/// double accept any JSON number.
fn integer_default(default_value: &N, min: i128, max: i128) -> bool {
    let N::Number(token) = default_value else {
        return false;
    };
    integral_value(token).is_some_and(|value| (min..=max).contains(&value))
}

/// Integer value of a JSON number token: bare integers, decimal forms whose
/// fractional digits vanish, and exponent forms such as `1e2` whose scaled
/// value is integral. Fractional results stay non-integer here rather than
/// being silently accepted.
fn integral_value(token: &str) -> Option<i128> {
    if let Ok(value) = token.parse::<i128>() {
        return Some(value);
    }
    let (mantissa, exponent_token) = token.split_once(['e', 'E']).unwrap_or((token, "0"));
    let exponent: i32 = exponent_token.parse().ok()?;
    let (integer_digits, fraction_digits) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let negative = integer_digits.starts_with('-');
    let digits: String = integer_digits
        .trim_start_matches(['-', '+'])
        .chars()
        .chain(fraction_digits.chars())
        .collect();
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let mut value = digits.parse::<i128>().ok()?;
    let shift = exponent - fraction_digits.len() as i32;
    if shift >= 0 {
        value = value.checked_mul(10i128.checked_pow(shift as u32)?)?;
    } else {
        let divisor = 10i128.checked_pow((-shift) as u32)?;
        if value % divisor != 0 {
            return None;
        }
        value /= divisor;
    }
    Some(if negative { -value } else { value })
}

fn symbols_verdict(default_value: &N, definition: &[(Utf16, N)]) -> Verdict {
    let Some(N::Array(symbols)) = member(definition, "symbols") else {
        return Verdict::Uninterpretable;
    };
    if symbols.is_empty() || !symbols.iter().all(|symbol| matches!(symbol, N::String(_))) {
        return Verdict::Uninterpretable;
    }
    let N::String(text) = default_value else {
        return Verdict::Reject(Mismatch::EnumSymbols);
    };
    if symbols
        .iter()
        .any(|symbol| matches!(symbol, N::String(candidate) if candidate == text))
    {
        Verdict::Conforms
    } else {
        Verdict::Reject(Mismatch::EnumSymbols)
    }
}

fn merge_verdict(rejection: &mut Option<Mismatch>, uninterpretable: &mut bool, verdict: Verdict) {
    match verdict {
        Verdict::Conforms => {}
        Verdict::Reject(mismatch) => {
            if rejection.is_none() {
                *rejection = Some(mismatch);
            }
        }
        Verdict::Uninterpretable => *uninterpretable = true,
    }
}

fn final_verdict(rejection: Option<Mismatch>, uninterpretable: bool) -> Verdict {
    if let Some(mismatch) = rejection {
        Verdict::Reject(mismatch)
    } else if uninterpretable {
        Verdict::Uninterpretable
    } else {
        Verdict::Conforms
    }
}

fn branch_type_name(node: &N) -> Option<&[u16]> {
    match node {
        N::Object(members) => string(member(members, "type")).map(Utf16::units),
        N::String(name) => Some(name.units()),
        _ => None,
    }
}

fn seg(s: &str) -> Vec<u16> {
    s.bytes().map(u16::from).collect()
}

fn escape_segment(units: &[u16]) -> Vec<u16> {
    let mut escaped = Vec::with_capacity(units.len());
    for unit in units {
        if *unit == b'~' as u16 {
            escaped.extend_from_slice(&[b'~' as u16, b'0' as u16]);
        } else if *unit == b'/' as u16 {
            escaped.extend_from_slice(&[b'~' as u16, b'1' as u16]);
        } else {
            escaped.push(*unit);
        }
    }
    escaped
}

fn member<'a>(m: &'a [(Utf16, N)], k: &str) -> Option<&'a N> {
    m.iter()
        .find(|(x, _)| eq(x.units(), k.as_bytes()))
        .map(|(_, v)| v)
}

fn string(n: Option<&N>) -> Option<&Utf16> {
    if let Some(N::String(s)) = n {
        Some(s)
    } else {
        None
    }
}

fn primitive(v: &[u16]) -> bool {
    [
        "null", "boolean", "int", "long", "float", "double", "bytes", "string",
    ]
    .iter()
    .any(|x| eq(v, x.as_bytes()))
}

fn eq(v: &[u16], s: &[u8]) -> bool {
    v.len() == s.len() && v.iter().zip(s).all(|(a, b)| *a == *b as u16)
}

fn one_of(v: &[u16], ss: &[&str]) -> bool {
    ss.iter().any(|s| eq(v, s.as_bytes()))
}

fn qualify(n: &[u16], ns: &[u16]) -> Vec<u16> {
    if n.contains(&(b'.' as u16)) || ns.is_empty() {
        n.to_vec()
    } else {
        let mut o = ns.to_vec();
        o.push(b'.' as u16);
        o.extend_from_slice(n);
        o
    }
}

fn namespace_of(n: &[u16]) -> Vec<u16> {
    n.iter()
        .rposition(|x| *x == b'.' as u16)
        .map(|i| n[..i].to_vec())
        .unwrap_or_default()
}

fn limit(m: &'static str) -> EngineError {
    EngineError::new("LIMIT", Utf16::default(), m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(json: &str) -> NativeJsonTree {
        NativeJsonTree::parse_json(
            &json.encode_utf16().collect::<Vec<_>>(),
            &mut Context::ordinary(),
        )
        .unwrap()
    }

    fn check(root: &str, deps: &[&str]) -> Vec<DefaultFinding> {
        let root_tree = tree(root);
        let dep_trees = deps.iter().map(|dep| tree(dep)).collect::<Vec<_>>();
        let dep_refs = dep_trees.iter().collect::<Vec<_>>();
        check_field_defaults(&root_tree, &dep_refs, &mut Context::ordinary()).unwrap()
    }

    #[test]
    fn conforming_union_null_default_is_not_a_violation() {
        let root = r#"{"type":"record","name":"R","fields":[{"name":"id","type":["null","int"],"default":null}]}"#;
        assert!(check(root, &[]).is_empty());
    }

    #[test]
    fn in_range_integer_default_is_not_a_violation() {
        let root = r#"{"type":"record","name":"R","fields":[{"name":"id","type":"int","default":1},{"name":"big","type":"long","default":9223372036854775807}]}"#;
        assert!(check(root, &[]).is_empty());
    }

    #[test]
    fn wrong_primitive_default_is_a_violation() {
        let root = r#"{"type":"record","name":"R","fields":[{"name":"id","type":"int","default":"nope"}]}"#;
        let findings = check(root, &[]);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].dependency, None);
        assert_eq!(
            findings[0].path,
            vec![seg("fields"), seg("0"), seg("default")]
        );
        assert!(findings[0]
            .message
            .to_utf8()
            .unwrap()
            .contains("does not match its declared type"));
    }

    #[test]
    fn boolean_and_bytes_kinds_are_checked() {
        let root = r#"{"type":"record","name":"R","fields":[{"name":"flag","type":"boolean","default":1},{"name":"blob","type":"bytes","default":true},{"name":"text","type":"string","default":"ok"},{"name":"digest","type":"bytes","default":"ZQ=="}]}"#;
        let findings = check(root, &[]);
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].path[1], seg("0"));
        assert_eq!(findings[1].path[1], seg("1"));
    }

    #[test]
    fn enum_symbol_membership_is_checked() {
        let inside = r#"{"type":"record","name":"R","fields":[{"name":"color","type":{"type":"enum","name":"Color","symbols":["RED","BLUE"]},"default":"RED"}]}"#;
        assert!(check(inside, &[]).is_empty());
        let outside = r#"{"type":"record","name":"R","fields":[{"name":"color","type":{"type":"enum","name":"Color","symbols":["RED","BLUE"]},"default":"GREEN"}]}"#;
        let findings = check(outside, &[]);
        assert_eq!(findings.len(), 1);
        assert!(findings[0]
            .message
            .to_utf8()
            .unwrap()
            .contains("not one of the enum symbols"));
        let wrong_kind = r#"{"type":"record","name":"R","fields":[{"name":"color","type":{"type":"enum","name":"Color","symbols":["RED","BLUE"]},"default":7}]}"#;
        assert_eq!(check(wrong_kind, &[]).len(), 1);
    }

    #[test]
    fn named_enum_reference_resolves_across_dependencies() {
        let dep = r#"{"type":"enum","name":"Status","namespace":"shop","symbols":["NEW","OLD"]}"#;
        let root = r#"{"type":"record","name":"Order","namespace":"shop","fields":[{"name":"state","type":"Status","default":"OLD"}]}"#;
        assert!(check(root, &[dep]).is_empty());
        let bad = r#"{"type":"record","name":"Order","namespace":"shop","fields":[{"name":"state","type":"Status","default":"GONE"}]}"#;
        let findings = check(bad, &[dep]);
        assert_eq!(findings.len(), 1);
        // The offending default lives in the primary root tree; resolution used
        // the dependency registry.
        assert_eq!(findings[0].dependency, None);
    }

    #[test]
    fn union_default_must_match_the_first_branch() {
        let bad = r#"{"type":"record","name":"R","fields":[{"name":"id","type":["null","string"],"default":"x"}]}"#;
        let findings = check(bad, &[]);
        assert_eq!(findings.len(), 1);
        assert!(findings[0]
            .message
            .to_utf8()
            .unwrap()
            .contains("first union branch"));
        let reversed = r#"{"type":"record","name":"R","fields":[{"name":"id","type":["string","null"],"default":null}]}"#;
        assert_eq!(check(reversed, &[]).len(), 1);
        let good = r#"{"type":"record","name":"R","fields":[{"name":"id","type":["int","null"],"default":1}]}"#;
        assert!(check(good, &[]).is_empty());
    }

    #[test]
    fn array_defaults_are_interpreted_element_by_element() {
        let good = r#"{"type":"record","name":"R","fields":[{"name":"tags","type":{"type":"array","items":"string"},"default":["a","b"]}]}"#;
        assert!(check(good, &[]).is_empty());
        let bad = r#"{"type":"record","name":"R","fields":[{"name":"tags","type":{"type":"array","items":"string"},"default":[1]}]}"#;
        let findings = check(bad, &[]);
        assert_eq!(findings.len(), 1);
        assert_eq!(
            findings[0].path,
            vec![seg("fields"), seg("0"), seg("default")]
        );
        assert!(findings[0]
            .message
            .to_utf8()
            .unwrap()
            .contains("does not match its declared type"));
        // A wrong-kind element nested through map values also fails.
        let nested = r#"{"type":"record","name":"R","fields":[{"name":"meta","type":{"type":"map","values":{"type":"array","items":"int"}},"default":{"a":[1,"two"]}}]}"#;
        assert_eq!(check(nested, &[]).len(), 1);
    }

    #[test]
    fn map_defaults_check_every_value_against_the_values_schema() {
        let good = r#"{"type":"record","name":"R","fields":[{"name":"meta","type":{"type":"map","values":"int"},"default":{"a":1}}]}"#;
        assert!(check(good, &[]).is_empty());
        let bad = r#"{"type":"record","name":"R","fields":[{"name":"meta","type":{"type":"map","values":"int"},"default":{"a":"one"}}]}"#;
        let findings = check(bad, &[]);
        assert_eq!(findings.len(), 1);
        assert!(findings[0]
            .message
            .to_utf8()
            .unwrap()
            .contains("does not match its declared type"));
    }

    #[test]
    fn record_defaults_recursively_check_retained_field_defaults() {
        let fields = r#"{"type":"record","name":"P","fields":[{"name":"x","type":"int"},{"name":"label","type":"string"}]}"#;
        let good = format!(
            r#"{{"type":"record","name":"R","fields":[{{"name":"point","type":{fields},"default":{{"x":1,"label":"here"}}}}]}}"#
        );
        assert!(check(&good, &[]).is_empty());
        let bad = format!(
            r#"{{"type":"record","name":"R","fields":[{{"name":"point","type":{fields},"default":{{"x":1,"label":7}}}}]}}"#
        );
        let findings = check(&bad, &[]);
        assert_eq!(findings.len(), 1);
        assert!(findings[0]
            .message
            .to_utf8()
            .unwrap()
            .contains("does not match its declared type"));
        // A retained member without a declared field cannot be interpreted.
        let unknown = r#"{"type":"record","name":"R","fields":[{"name":"point","type":{"type":"record","name":"P","fields":[{"name":"x","type":"int"}]},"default":{"extra":1}}]}"#;
        assert_eq!(check(unknown, &[]).len(), 1);
    }

    #[test]
    fn fixed_defaults_must_be_strings_of_exactly_size_characters() {
        let good = r#"{"type":"record","name":"R","fields":[{"name":"md5","type":{"type":"fixed","name":"MD5","size":3},"default":"abc"}]}"#;
        assert!(check(good, &[]).is_empty());
        let short = r#"{"type":"record","name":"R","fields":[{"name":"md5","type":{"type":"fixed","name":"MD5","size":3},"default":"ab"}]}"#;
        assert_eq!(check(short, &[]).len(), 1);
        // One code unit above 255 exceeds the fixed byte budget per character.
        let wide = r#"{"type":"record","name":"R","fields":[{"name":"uid","type":{"type":"fixed","name":"U","size":1},"default":"\u0100"}]}"#;
        assert_eq!(check(wide, &[]).len(), 1);
    }

    #[test]
    fn unresolved_named_defaults_stay_findings_not_silent_drops() {
        let root = r#"{"type":"record","name":"R","fields":[{"name":"ref","type":"shop.Missing","default":"x"}]}"#;
        let findings = check(root, &[]);
        assert_eq!(findings.len(), 1);
        assert!(findings[0]
            .message
            .to_utf8()
            .unwrap()
            .contains("could not be interpreted"));
    }

    #[test]
    fn int_and_long_defaults_must_be_integer_values_in_range() {
        let fractional = r#"{"type":"record","name":"R","fields":[{"name":"n","type":"int","default":1.5},{"name":"big","type":"long","default":2.5}]}"#;
        let findings = check(fractional, &[]);
        assert_eq!(findings.len(), 2);
        assert!(findings.iter().all(|finding| finding
            .message
            .to_utf8()
            .unwrap()
            .contains("does not match its declared type")));
        let out_of_range = r#"{"type":"record","name":"R","fields":[{"name":"n","type":"int","default":2147483648},{"name":"big","type":"long","default":9223372036854775808}]}"#;
        assert_eq!(check(out_of_range, &[]).len(), 2);
        let floats = r#"{"type":"record","name":"R","fields":[{"name":"f","type":"float","default":1.5},{"name":"d","type":"double","default":-0.25}]}"#;
        assert!(check(floats, &[]).is_empty());
        // Decimal forms with zero fractional digits remain integer-valued.
        let integral =
            r#"{"type":"record","name":"R","fields":[{"name":"n","type":"int","default":3.0}]}"#;
        assert!(check(integral, &[]).is_empty());
    }

    #[test]
    fn nested_record_defaults_reach_full_pointers() {
        // The union's first branch is an inline record, so the null default
        // mismatches it; the inline record's own field default is also wrong.
        let root = r#"{"type":"record","name":"R","fields":[{"name":"wrap","type":[{"type":"record","name":"W","fields":[{"name":"inner","type":"int","default":"bad"}]}],"default":null}]}"#;
        let findings = check(root, &[]);
        assert_eq!(findings.len(), 2);
        assert_eq!(
            findings[0].path,
            vec![seg("fields"), seg("0"), seg("default")]
        );
        let deep = r#"{"type":"record","name":"R","fields":[{"name":"wrap","type":{"type":"record","name":"W","fields":[{"name":"inner","type":"int","default":"bad"}]},"default":{}}]}"#;
        let findings = check(deep, &[]);
        assert_eq!(findings.len(), 1);
        assert_eq!(
            findings[0].path,
            vec![
                seg("fields"),
                seg("0"),
                seg("type"),
                seg("fields"),
                seg("0"),
                seg("default")
            ]
        );
    }

    #[test]
    fn pointer_segments_escape_tilde_and_slash() {
        assert_eq!(
            escape_segment(&"a/b~c".encode_utf16().collect::<Vec<u16>>()),
            seg("a~1b~0c")
        );
        let root = r#"{"type":"record","name":"R","fields":[{"name":"we~ird/name","type":"int","default":"bad"}]}"#;
        let findings = check(root, &[]);
        assert_eq!(findings.len(), 1);
        // Field order addresses fields; names never enter the pointer.
        assert_eq!(findings[0].path[1], seg("0"));
    }

    #[test]
    fn record_default_omitting_a_field_without_default_is_a_violation() {
        // avsc 5.7.9 rejects a record default that omits a declared field which
        // has no default of its own; the finding replaces silent completeness.
        let omitting = r#"{"type":"record","name":"R","fields":[{"name":"point","type":{"type":"record","name":"P","fields":[{"name":"x","type":"int"}]},"default":{}}]}"#;
        let findings = check(omitting, &[]);
        assert_eq!(findings.len(), 1);
        assert_eq!(
            findings[0].path,
            vec![seg("fields"), seg("0"), seg("default")]
        );
        assert!(findings[0]
            .message
            .to_utf8()
            .unwrap()
            .contains("omits a field"));
        // A field that carries its own default may be omitted from the record
        // default, while omitting a field that lacks one stays a violation even
        // when other retained members conform.
        let defaulted = r#"{"type":"record","name":"R","fields":[{"name":"point","type":{"type":"record","name":"P","fields":[{"name":"x","type":"int","default":0},{"name":"y","type":"int","default":2}]},"default":{"x":1}}]}"#;
        assert!(check(defaulted, &[]).is_empty());
        let partial = r#"{"type":"record","name":"R","fields":[{"name":"point","type":{"type":"record","name":"P","fields":[{"name":"x","type":"int","default":0},{"name":"y","type":"int"}]},"default":{"x":1}}]}"#;
        assert_eq!(check(partial, &[]).len(), 1);
        let omitting_defaulted = r#"{"type":"record","name":"R","fields":[{"name":"point","type":{"type":"record","name":"P","fields":[{"name":"x","type":"int","default":0}]},"default":{}}]}"#;
        assert!(check(omitting_defaulted, &[]).is_empty());
    }

    #[test]
    fn nested_union_defaults_follow_the_first_branch_rule() {
        // A union inside a record member compiles against its FIRST branch:
        // {"id":null} against ["null","int"] conforms exactly like the top-level
        // case, while array items and map values apply the same rule.
        let good = r#"{"type":"record","name":"R","fields":[{"name":"point","type":{"type":"record","name":"P","fields":[{"name":"id","type":["null","int"],"default":null}]},"default":{"id":null}}]}"#;
        assert!(check(good, &[]).is_empty());
        let bad_member = r#"{"type":"record","name":"R","fields":[{"name":"wrap","type":{"type":"record","name":"W","fields":[{"name":"inner","type":["string","null"],"default":"x"}]},"default":{"inner":null}}]}"#;
        let findings = check(bad_member, &[]);
        assert_eq!(findings.len(), 1);
        assert_eq!(
            findings[0].path,
            vec![seg("fields"), seg("0"), seg("default")]
        );
        let union_items = r#"{"type":"record","name":"R","fields":[{"name":"tags","type":{"type":"array","items":["null","string"]},"default":[null]}]}"#;
        assert!(check(union_items, &[]).is_empty());
        let bad_items = r#"{"type":"record","name":"R","fields":[{"name":"tags","type":{"type":"array","items":["null","string"]},"default":["x"]}]}"#;
        assert_eq!(check(bad_items, &[]).len(), 1);
        let union_values = r#"{"type":"record","name":"R","fields":[{"name":"meta","type":{"type":"map","values":["null","int"]},"default":{"a":null}}]}"#;
        assert!(check(union_values, &[]).is_empty());
    }

    #[test]
    fn enum_declaration_default_outside_symbols_is_a_violation() {
        // An inline enum whose retained default member sits outside its symbols
        // is reported even though the field default itself conforms.
        let root = r#"{"type":"record","name":"R","fields":[{"name":"s","type":{"type":"enum","name":"E","symbols":["A","B"],"default":"C"},"default":"A"}]}"#;
        let findings = check(root, &[]);
        assert_eq!(findings.len(), 1);
        assert_eq!(
            findings[0].path,
            vec![seg("fields"), seg("0"), seg("type"), seg("default")]
        );
        assert!(findings[0]
            .message
            .to_utf8()
            .unwrap()
            .contains("not one of the enum symbols"));
        let inside = r#"{"type":"record","name":"R","fields":[{"name":"s","type":{"type":"enum","name":"E","symbols":["A","B"],"default":"A"},"default":"A"}]}"#;
        assert!(check(inside, &[]).is_empty());
    }

    #[test]
    fn named_record_inner_names_resolve_in_the_definitions_namespace() {
        // P lives in shop and refers to shop.Color; referencing it from another
        // namespace must not drag the reference site's namespace into P's scope.
        let dep = r#"{"type":"record","name":"Shop","namespace":"shop","fields":[{"type":"record","name":"P","fields":[{"name":"c","type":"Color","default":"RED"}]},{"type":"enum","name":"Color","symbols":["RED","BLUE"]}]}"#;
        let root = r#"{"type":"record","name":"R","namespace":"elsewhere","fields":[{"name":"p","type":"shop.P","default":{}}]}"#;
        assert!(check(root, &[dep]).is_empty());
        let wrong_symbol = r#"{"type":"record","name":"R","namespace":"elsewhere","fields":[{"name":"p","type":"shop.P","default":{"c":"GREEN"}}]}"#;
        assert_eq!(check(wrong_symbol, &[dep]).len(), 1);
    }

    #[test]
    fn exponent_integer_tokens_are_accepted_for_int_and_long() {
        // 1e2 is the integer 100 and 1.5e3 the integer 1500 under the avsc
        // profile, while genuinely fractional exponents stay rejections.
        let integral = r#"{"type":"record","name":"R","fields":[{"name":"n","type":"int","default":1e2},{"name":"big","type":"long","default":1.5e3}]}"#;
        assert!(check(integral, &[]).is_empty());
        let fractional =
            r#"{"type":"record","name":"R","fields":[{"name":"n","type":"int","default":1.5e0}]}"#;
        let findings = check(fractional, &[]);
        assert_eq!(findings.len(), 1);
        assert!(findings[0]
            .message
            .to_utf8()
            .unwrap()
            .contains("does not match its declared type"));
        assert_eq!(integral_value("1e2"), Some(100));
        assert_eq!(integral_value("-2E-1"), None);
        assert_eq!(integral_value("3.50e1"), Some(35));
    }
}
