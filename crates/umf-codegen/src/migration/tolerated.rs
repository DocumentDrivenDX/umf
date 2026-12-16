// SPDX-License-Identifier: MIT OR Apache-2.0
//! Operator change of an installation's `toleratedFunctions`, `toleratedGrantees` and
//! `toleratedExtensions` lists (CONTRACT-081, options 0.8).
//!
//! The plan has no DDL, seeds or other effects. It is admitted only when the two verified
//! bundles are equal apart from those lists, and the options name that exact difference.
use super::*;

pub(super) const OPTIONS: &str = "umf.table-migration-options/0.8";
pub(super) const PLAN: &str = "umf.table-migration/0.8";
const LISTS: [&str; 3] = [
    "toleratedFunctions",
    "toleratedGrantees",
    "toleratedExtensions",
];

/// The bundle without the lists and the two digests that cover them.
fn without_lists(bundle: &Value) -> Value {
    let mut rest = without(bundle, &["configurationDigest", "bundleDigest"]);
    if let Some(configuration) = member_mut(&mut rest, "configuration") {
        for key in LISTS {
            remove_member(configuration, key);
        }
    }
    rest
}

/// Names in `list` that `other` lacks, in order. Verified lists are strictly ascending.
fn difference(list: &[Value], other: &[Value]) -> Value {
    array(
        list.iter()
            .filter(|name| !other.contains(name))
            .cloned()
            .collect(),
    )
}

pub(super) fn compile(
    input: &Value,
    previous: Option<&Value>,
    next: &Value,
    ctx: &mut Context<'_>,
) -> Result<Value, EngineError> {
    let fail = |path: &str, message: &str| Err(error("TABLE_MIGRATION_OPTIONS", path, message));
    let Some(previous) = previous else {
        return fail(
            "/previous",
            "A tolerated-list change requires an installed predecessor",
        );
    };
    // Four walks of each bundle: copy, strip, compare and emit.
    for _ in 0..4 {
        charge_tree(previous, ctx)?;
        charge_tree(next, ctx)?;
    }
    if !eq(&without_lists(previous), &without_lists(next), ctx)? {
        return fail(
            "/next",
            "A tolerated-list change may differ from the installed bundle only in toleratedFunctions, toleratedGrantees and toleratedExtensions",
        );
    }
    let list = |bundle, key| {
        items(get(bundle, "configuration").and_then(|value| get(value, key)))
    };
    let mut expected = vec![("version", s(OPTIONS))];
    for key in LISTS {
        let (old, new) = (list(previous, key), list(next, key));
        if old != new {
            let changed = vec![
                ("add", difference(new, old)),
                ("remove", difference(old, new)),
            ];
            expected.push((key, object(changed)));
        }
    }
    if expected.len() == 1 {
        return fail("/next/configuration", "The tolerated lists are unchanged");
    }
    let expected = object(expected);
    if !eq(
        get(input, "options").unwrap_or(&Value::Null),
        &expected,
        ctx,
    )? {
        return fail(
            "/options",
            "Expected, for each changed list only, the exact names added to and removed from the installed list, in ascending order",
        );
    }
    let mut body = object(vec![
        ("version", s(PLAN)),
        ("canonicalization", s("RFC8785")),
        ("id", copy_field(input, "id", ctx)?),
        ("predecessor", copy_field(input, "predecessor", ctx)?),
        ("previous", previous.clone()),
        ("next", next.clone()),
        (
            "fromBundleDigest",
            copy_field(previous, "bundleDigest", ctx)?,
        ),
        ("toBundleDigest", copy_field(next, "bundleDigest", ctx)?),
        ("steps", array(vec![])),
        ("seedExecution", s("none")),
        ("options", expected),
        ("review", array(vec![])),
        ("requiresApproval", Value::Bool(true)),
        ("nativeQualified", Value::Bool(false)),
    ]);
    if canonical_json_admitted(&body, ctx)?.len() > 24_000_000 {
        return Err(error(
            "TABLE_MIGRATION_UNSUPPORTED",
            "",
            "Migration plan exceeds 24MB",
        ));
    }
    let plan_digest = digest(&body, ctx)?;
    if let Value::Object(fields) = &mut body {
        fields.push((Utf16::from("digest"), plan_digest));
    }
    Ok(object(vec![
        ("status", s("compiled")),
        ("plan", body),
        ("diagnostics", array(vec![])),
    ]))
}
