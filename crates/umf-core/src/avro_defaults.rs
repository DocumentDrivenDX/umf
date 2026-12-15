// SPDX-License-Identifier: MIT OR Apache-2.0
//! Field-default conformance for the Avro carrier profile (CONTRACT-007).
//!
//! The bounded avsc 5.7.9 validation profile compiles a field default only
//! when it agrees with the declared carrier: primitives accept their JSON
//! kind, enums accept one of their symbols, and union defaults must agree
//! with the FIRST union branch. Anything else is an avsc-compiler failure and
//! is reported as `AVRO_VALIDATOR_LIMIT` data rather than silently accepted or
//! treated as invalid Avro 1.12. Container, record and fixed defaults, named
//! references this pass cannot classify, and unresolved names stay uninterpreted
//! here; the structural inspector reports them separately.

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
                            dependency,
                            ctx,
                        )?;
                        path.pop();
                        path.pop();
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
    let Some(mismatch) = match_type(default_value, type_node, namespace, registry) else {
        return Ok(());
    };
    if out.len() >= ctx.limits().max_values {
        return Err(limit("Avro default-check diagnostic limit exceeded"));
    }
    let name = string(member(members, "name"))
        .map(|name| String::from_utf16_lossy(name.units()))
        .unwrap_or_else(|| "field".to_string());
    let message = match mismatch {
        Mismatch::Primitive if matches!(type_node, N::Array(_)) => {
            format!("Field '{name}' default does not match the first union branch")
        }
        Mismatch::Primitive => {
            format!("Field '{name}' default does not match its declared type")
        }
        Mismatch::EnumSymbols => {
            format!("Field '{name}' default is not one of the enum symbols")
        }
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

fn match_type(
    default_value: &N,
    type_node: &N,
    namespace: &[u16],
    registry: &BTreeMap<Vec<u16>, &N>,
) -> Option<Mismatch> {
    match type_node {
        N::Array(branches) => {
            // avsc 5.7.9 compiles a union default only against the first branch.
            let first = branches.first()?;
            if matches!(default_value, N::Null) {
                return match branch_type_name(first) {
                    Some(name) if eq(name, b"null") => None,
                    _ => Some(Mismatch::Primitive),
                };
            }
            interpret(default_value, first, namespace, registry)
        }
        single => interpret(default_value, single, namespace, registry),
    }
}

fn interpret(
    default_value: &N,
    type_node: &N,
    namespace: &[u16],
    registry: &BTreeMap<Vec<u16>, &N>,
) -> Option<Mismatch> {
    match type_node {
        N::String(name) => {
            if primitive(name.units()) {
                return kind_mismatch(default_value, name.units());
            }
            named_default(default_value, name, namespace, registry)
        }
        N::Object(members) => {
            let inner = string(member(members, "type"))?;
            if primitive(inner.units()) {
                return kind_mismatch(default_value, inner.units());
            }
            if eq(inner.units(), b"enum") {
                return symbols_mismatch(default_value, members);
            }
            named_default(default_value, inner, namespace, registry)
        }
        _ => None,
    }
}

/// Resolve a named reference; only enum symbols are decidable here. Records,
/// arrays, maps, fixed carriers and unresolved names stay uninterpreted.
fn named_default(
    default_value: &N,
    name: &Utf16,
    namespace: &[u16],
    registry: &BTreeMap<Vec<u16>, &N>,
) -> Option<Mismatch> {
    let full = qualify(name.units(), namespace);
    let definition = registry.get(&full)?;
    let N::Object(members) = definition else {
        return None;
    };
    let inner = string(member(members, "type"))?;
    if eq(inner.units(), b"enum") {
        return symbols_mismatch(default_value, members);
    }
    None
}

fn kind_mismatch(default_value: &N, primitive: &[u16]) -> Option<Mismatch> {
    let conforms = if eq(primitive, b"null") {
        matches!(default_value, N::Null)
    } else if eq(primitive, b"boolean") {
        matches!(default_value, N::Boolean(_))
    } else if one_of(primitive, &["int", "long", "float", "double"]) {
        matches!(default_value, N::Number(_))
    } else if one_of(primitive, &["string", "bytes"]) {
        matches!(default_value, N::String(_))
    } else {
        // Unreachable for registered primitives; conservative retention.
        return None;
    };
    if conforms {
        None
    } else {
        Some(Mismatch::Primitive)
    }
}

fn symbols_mismatch(default_value: &N, definition: &[(Utf16, N)]) -> Option<Mismatch> {
    let symbols = match member(definition, "symbols") {
        Some(N::Array(symbols)) => symbols,
        _ => return None,
    };
    if symbols.is_empty() || !symbols.iter().all(|symbol| matches!(symbol, N::String(_))) {
        return None;
    }
    let default_value = match default_value {
        N::String(text) => text,
        _ => return Some(Mismatch::EnumSymbols),
    };
    if symbols
        .iter()
        .any(|symbol| matches!(symbol, N::String(text) if text == default_value))
    {
        None
    } else {
        Some(Mismatch::EnumSymbols)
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
    fn container_and_record_defaults_stay_uninterpreted() {
        let root = r#"{"type":"record","name":"R","fields":[{"name":"tags","type":{"type":"array","items":"string"},"default":["a"]},{"name":"meta","type":{"type":"map","values":"int"},"default":{"a":1}},{"name":"point","type":{"type":"record","name":"P","fields":[{"name":"x","type":"int"}]},"default":{}},{"name":"opt","type":[{"type":"array","items":"string"},"null"],"default":["a"]}]}"#;
        assert!(check(root, &[]).is_empty());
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
}
