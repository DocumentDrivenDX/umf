// SPDX-License-Identifier: MIT OR Apache-2.0
//! The proposed signed-identity profile in the table deployment configuration (CONTRACT-087).
use std::{fs, path::Path};
use umf_codegen::value::member;
use umf_codegen::{CodegenEngine, CodegenResources};
use umf_core::serialization::{read_json_value, Format};
use umf_core::{Context, ResourceSet, Utf16, Value};

fn root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn load(path: &str) -> Value {
    let text = fs::read_to_string(root().join(path)).unwrap();
    read_json_value(
        &text.encode_utf16().collect::<Vec<_>>(),
        Format::Json,
        &mut Context::catalog(),
    )
    .unwrap()
}
fn obj(fields: Vec<(&str, Value)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(key, value)| (Utf16::from(key), value))
            .collect(),
    )
}
fn resources() -> CodegenResources {
    let tables = load("spec/extensions/tables/package.json");
    let actions = load("spec/extensions/actions/package.json");
    CodegenResources::new(
        ResourceSet::new(
            load("spec/core/schema.json"),
            load("spec/core/semantic-type-reference.schema.json"),
            load("spec/core/extension-package.schema.json"),
            load("spec/metamodel/generated/core-constraints.json"),
            load("spec/metamodel/generated/domain-policy.json"),
        ),
        tables.clone(),
        member(&tables, "schema").unwrap().clone(),
        actions.clone(),
        member(&actions, "schema").unwrap().clone(),
        load("spec/extensions/binding/package.json"),
        load("spec/extensions/binding-stable/package.json"),
        &mut Context::catalog(),
    )
    .unwrap()
}

fn fixture() -> (String, Value) {
    let request = load("crates/umf-codegen/tests/fixtures/inventory-initial-request.json");
    let next = member(&request, "next").unwrap();
    let Value::String(text) = member(member(next, "source").unwrap(), "utf8").unwrap() else {
        panic!("source text")
    };
    (
        text.to_utf8().unwrap(),
        member(next, "configuration").unwrap().clone(),
    )
}

fn with(mut configuration: Value, entries: &[(&str, Value)]) -> Value {
    let Value::Object(fields) = &mut configuration else {
        panic!("object")
    };
    for (key, value) in entries {
        fields.retain(|(name, _)| name != &Utf16::from(*key));
        fields.push((Utf16::from(*key), value.clone()));
    }
    configuration
}

fn shared(base: &Value) -> Value {
    with(
        base.clone(),
        &[
            ("groupRoles", obj(vec![])),
            (
                "identityProfile",
                Value::string_utf8("umf.signed-identity/0.1"),
            ),
            ("identityHostLogin", Value::string_utf8("note_host")),
        ],
    )
}

fn compile(engine: &CodegenEngine<'_>, text: &str, configuration: &Value) -> Value {
    let request = obj(vec![
        ("text", Value::string_utf8(text)),
        ("configuration", configuration.clone()),
    ]);
    engine
        .compile_table_deployment(&request, &mut Context::ordinary())
        .unwrap()
}

fn compiled(result: &Value) -> bool {
    member(result, "status") == Some(&Value::string_utf8("compiled"))
}

fn steps(bundle: &Value, kind: &str) -> Vec<String> {
    let Some(Value::Array(steps)) = member(bundle, "steps") else {
        panic!("steps")
    };
    steps
        .iter()
        .filter(|step| member(step, "kind") == Some(&Value::string_utf8(kind)))
        .map(|step| match member(step, "sql") {
            Some(Value::String(sql)) => sql.to_utf8().unwrap(),
            _ => panic!("sql"),
        })
        .collect()
}

fn refused_with(result: &Value, message: &str) -> bool {
    !compiled(result) && format!("{result:?}").contains(message)
}

const SCHEMA_FN: &str = "(SELECT \"note_inventory\".";

#[test]
fn the_profile_installs_the_functions_first_and_every_rule_verifies() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let (text, base) = fixture();
    let result = compile(&engine, &text, &shared(&base));
    assert!(compiled(&result), "{result:?}");
    let bundle = member(&result, "bundle").unwrap();
    let Some(Value::Array(all)) = member(bundle, "steps") else {
        panic!("steps")
    };
    let identity = steps(bundle, "identity");
    assert_eq!(identity.len(), 21);
    assert!(identity[0].starts_with("CREATE TABLE \"note_inventory\".umf_identity_keys"));
    for step in &all[..identity.len()] {
        assert_eq!(member(step, "kind"), Some(&Value::string_utf8("identity")));
    }
    let policies = steps(bundle, "policy");
    let person_select = policies
        .iter()
        .find(|sql| sql.contains("umf_person_select"))
        .unwrap();
    assert!(person_select.contains(&format!(
        "USING (({SCHEMA_FN}umf_identity_person_verified()) AND "
    )));
    assert!(person_select.contains(&format!("= {SCHEMA_FN}umf_identity_person()) COLLATE")));
    let batch_select = policies
        .iter()
        .find(|sql| sql.contains("umf_batch_select"))
        .unwrap();
    assert!(batch_select.ends_with(&format!(
        "USING (({SCHEMA_FN}umf_identity_batch_verified()) AND TRUE))"
    )));
    let batch_insert = policies
        .iter()
        .find(|sql| sql.contains("umf_batch_insert"))
        .unwrap();
    assert!(
        batch_insert.ends_with("WITH CHECK (FALSE)"),
        "deny stays FALSE: {batch_insert}"
    );
    for sql in &policies {
        assert!(!sql.contains("CURRENT_USER"), "{sql}");
    }
    let verified = engine
        .verify_table_deployment(bundle, &mut Context::ordinary())
        .unwrap();
    assert_eq!(
        member(&verified, "bundleDigest"),
        member(bundle, "bundleDigest")
    );

    let plain = compile(&engine, &text, &base);
    let plain_bundle = member(&plain, "bundle").unwrap();
    assert!(steps(plain_bundle, "identity").is_empty());
    assert_ne!(
        member(plain_bundle, "bundleDigest"),
        member(bundle, "bundleDigest")
    );
}

#[test]
fn identity_key_readers_are_exact_and_need_the_profile() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let (text, base) = fixture();
    let readers =
        |list: &[&str]| Value::Array(list.iter().map(|n| Value::string_utf8(n)).collect());
    let with_readers =
        |list: &[&str]| with(shared(&base), &[("identityKeyReaders", readers(list))]);
    assert!(compiled(&compile(
        &engine,
        &text,
        &with_readers(&["platform_a", "platform_b"])
    )));
    for bad in [
        vec![],
        vec!["platform_b", "platform_a"],
        vec!["note_person"],
        vec!["note_batch"],
        vec!["note_owner"],
        vec!["PUBLIC"],
        vec!["pg_read_all_data"],
    ] {
        let result = compile(&engine, &text, &with_readers(&bad));
        assert!(!compiled(&result), "{bad:?} must be refused");
    }
    let without = with(
        base.clone(),
        &[("identityKeyReaders", readers(&["platform_a"]))],
    );
    assert!(refused_with(
        &compile(&engine, &text, &without),
        "Identity key readers and logins require identityProfile"
    ));
}

#[test]
fn the_profile_names_the_host_login_and_an_optional_batch_login() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let (text, base) = fixture();
    let batch = with(
        shared(&base),
        &[("identityBatchLogin", Value::string_utf8("note_jobs"))],
    );
    assert!(compiled(&compile(&engine, &text, &batch)));
    let mut missing = shared(&base);
    if let Value::Object(members) = &mut missing {
        members.retain(|(key, _)| key != &Utf16::from("identityHostLogin"));
    }
    assert!(refused_with(
        &compile(&engine, &text, &missing),
        "requires the host's login by name"
    ));
    let same = with(
        shared(&base),
        &[("identityBatchLogin", Value::string_utf8("note_host"))],
    );
    assert!(refused_with(
        &compile(&engine, &text, &same),
        "must differ from the host's login"
    ));
    for bad in ["note_person", "note_owner", "PUBLIC", "pg_read_all_data", "note_*", "platform_a"] {
        for key in ["identityHostLogin", "identityBatchLogin"] {
            let configuration = with(
                shared(&base),
                &[
                    (
                        "identityKeyReaders",
                        Value::Array(vec![Value::string_utf8("platform_a")]),
                    ),
                    (key, Value::string_utf8(bad)),
                ],
            );
            assert!(
                refused_with(&compile(&engine, &text, &configuration), "Expected an exact login name"),
                "{key} {bad} must be refused"
            );
        }
    }
    let without = with(
        base.clone(),
        &[("identityHostLogin", Value::string_utf8("note_host"))],
    );
    assert!(refused_with(
        &compile(&engine, &text, &without),
        "Identity key readers and logins require identityProfile"
    ));
}

#[test]
fn unsupported_configurations_and_rules_are_refused() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let (text, base) = fixture();
    let wrong = with(
        shared(&base),
        &[(
            "identityProfile",
            Value::string_utf8("umf.signed-identity/0.2"),
        )],
    );
    assert!(refused_with(
        &compile(&engine, &text, &wrong),
        "Expected exactly umf.signed-identity/0.1"
    ));
    let groups = with(
        base.clone(),
        &[(
            "identityProfile",
            Value::string_utf8("umf.signed-identity/0.1"),
        )],
    );
    assert!(refused_with(
        &compile(&engine, &text, &groups),
        "requires an empty group-role map"
    ));

    let batch_owner = text.replacen(
        r#""batch":{"select":{"kind":"allow"}"#,
        r#""batch":{"select":{"kind":"owner","field":{"module":"demo","element":"owner"}}"#,
        1,
    );
    assert_ne!(batch_owner, text);
    assert!(refused_with(
        &compile(&engine, &batch_owner, &shared(&base)),
        "batch audience has none"
    ));

    let member_of = text.replacen(
        r#""person":{"select":{"kind":"owner""#,
        r#""person":{"select":{"kind":"any","rules":[{"kind":"memberOf","field":{"module":"demo","element":"owner"}}]},"unused":{"kind":"owner""#,
        1,
    );
    let member_of = member_of.replacen(
        r#","unused":{"kind":"owner","field":{"module":"demo","element":"owner"}}"#,
        "",
        1,
    );
    assert_ne!(member_of, text);
    assert!(refused_with(
        &compile(&engine, &member_of, &shared(&base)),
        "Group rules are not supported"
    ));
}
