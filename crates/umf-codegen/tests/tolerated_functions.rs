// SPDX-License-Identifier: MIT OR Apache-2.0
//! Operator-named tolerated platform functions in the table deployment configuration (CONTRACT-081, #201).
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
    (text.to_utf8().unwrap(), member(next, "configuration").unwrap().clone())
}

fn with_tolerated(mut configuration: Value, names: Option<Vec<Value>>) -> Value {
    let Value::Object(fields) = &mut configuration else { panic!("object") };
    fields.retain(|(key, _)| key != &Utf16::from("toleratedFunctions"));
    if let Some(names) = names {
        fields.push((Utf16::from("toleratedFunctions"), Value::Array(names)));
    }
    configuration
}

fn names(list: &[&str]) -> Option<Vec<Value>> {
    Some(list.iter().map(|n| Value::string_utf8(n)).collect())
}

const LAKEBASE: [&str; 3] = [
    "public.grant_all_on_new_sequences()",
    "public.grant_select_on_new_objects()",
    "public.grant_usage_on_new_schema()",
];

fn compile(
    engine: &CodegenEngine<'_>,
    text: &str,
    configuration: &Value,
) -> Value {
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

#[test]
fn tolerated_functions_are_exact_digest_bound_and_refused_otherwise() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let (text, base) = fixture();

    let plain = compile(&engine, &text, &with_tolerated(base.clone(), None));
    assert!(compiled(&plain), "{plain:?}");
    let plain_bundle = member(&plain, "bundle").unwrap();
    assert!(member(member(plain_bundle, "configuration").unwrap(), "toleratedFunctions").is_none());

    let full = compile(&engine, &text, &with_tolerated(base.clone(), names(&LAKEBASE)));
    assert!(compiled(&full), "{full:?}");
    let full_bundle = member(&full, "bundle").unwrap();
    let partial = compile(&engine, &text, &with_tolerated(base.clone(), names(&LAKEBASE[..2])));
    let partial_bundle = member(&partial, "bundle").unwrap();
    for field in ["configurationDigest", "bundleDigest"] {
        let digests = [plain_bundle, full_bundle, partial_bundle]
            .map(|bundle| member(bundle, field).unwrap().clone());
        assert!(
            digests[0] != digests[1] && digests[1] != digests[2] && digests[0] != digests[2],
            "{field} must change with the list"
        );
    }
    assert_eq!(
        member(member(full_bundle, "configuration").unwrap(), "toleratedFunctions"),
        Some(&Value::Array(LAKEBASE.iter().map(|n| Value::string_utf8(n)).collect()))
    );
    let verified = engine
        .verify_table_deployment(full_bundle, &mut Context::ordinary())
        .unwrap();
    assert_eq!(member(&verified, "bundleDigest"), member(full_bundle, "bundleDigest"));
    let mut tampered = full_bundle.clone();
    let Value::Object(fields) = &mut tampered else { panic!("object") };
    let (_, configuration) = fields.iter_mut().find(|(k, _)| k == &Utf16::from("configuration")).unwrap();
    let Value::Object(configuration) = configuration else { panic!("object") };
    configuration.retain(|(k, _)| k != &Utf16::from("toleratedFunctions"));
    assert!(
        engine.verify_table_deployment(&tampered, &mut Context::ordinary()).is_err(),
        "dropping the list from a retained bundle must not verify"
    );

    let refused: [(&str, Option<Vec<Value>>); 11] = [
        ("empty", Some(vec![])),
        ("not an array of strings", Some(vec![Value::Bool(true)])),
        ("unsorted", names(&[LAKEBASE[1], LAKEBASE[0]])),
        ("duplicate", names(&[LAKEBASE[0], LAKEBASE[0]])),
        ("name without signature", names(&["public.grant_all_on_new_sequences"])),
        ("schema wildcard", names(&["public.*"])),
        ("pattern", names(&["public.grant_%()"])),
        ("unqualified", names(&["grant_all_on_new_sequences()"])),
        ("system schema", names(&["pg_catalog.now()"])),
        ("install schema", names(&["note_inventory.helper()"])),
        ("information_schema", names(&["information_schema.f()"])),
    ];
    for (label, list) in refused {
        let result = compile(&engine, &text, &with_tolerated(base.clone(), list));
        assert!(!compiled(&result), "{label} must be refused: {result:?}");
    }
}

#[test]
fn name_grammar_and_length_follow_canonical_postgresql_text() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let (text, base) = fixture();
    let accepted = |list: &[String]| {
        let list: Vec<&str> = list.iter().map(String::as_str).collect();
        compiled(&compile(&engine, &text, &with_tolerated(base.clone(), names(&list))))
    };
    // PostgreSQL prints quoted identifiers with embedded dots, parentheses and quotes.
    assert!(accepted(&["\"review(test\".\"Odd.Name\"()".to_string()]));
    assert!(accepted(&["\"a\"\"b\".f(integer)".to_string()]));
    // The limit counts characters, as the JSON Schema `maxLength` does, not UTF-8 bytes.
    let args = |n: usize| format!("public.f(\"{}\")", "é".repeat(n));
    let head = "public.f(\"\")".chars().count();
    assert!(accepted(&[args(512 - head)]), "512 characters (more than 512 bytes) are accepted");
    assert!(!accepted(&[args(513 - head)]), "513 characters are refused");
    // Not the canonical shape.
    for bad in ["public.f", "public..f()", ".f()", "\"\".f()", "Public.f()", "public.F()", "1a.f()", "public.f()x", "(public.f)", "public f()"] {
        assert!(!accepted(&[bad.to_string()]), "{bad} must be refused");
    }
    // The install schema is refused even when written quoted.
    assert!(!accepted(&["\"note_inventory\".f()".to_string()]));
}

fn set(value: &mut Value, key: &str, replacement: Value) {
    let Value::Object(fields) = value else { panic!("object") };
    fields.retain(|(name, _)| name != &Utf16::from(key));
    fields.push((Utf16::from(key), replacement));
}

fn change(add: &[&str], remove: &[&str]) -> Value {
    obj(vec![
        ("version", Value::string_utf8("umf.table-migration-options/0.8")),
        (
            "toleratedFunctions",
            obj(vec![
                ("add", Value::Array(names(add).unwrap())),
                ("remove", Value::Array(names(remove).unwrap())),
            ]),
        ),
    ])
}

#[test]
fn an_explicit_change_plan_is_the_only_way_to_change_the_list() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let (text, base) = fixture();
    let bundle = |text: &str, configuration: &Value| {
        let result = compile(&engine, text, configuration);
        assert!(compiled(&result), "{result:?}");
        member(&result, "bundle").unwrap().clone()
    };
    let listed = |list: &[&str]| {
        bundle(&text, &with_tolerated(base.clone(), if list.is_empty() { None } else { names(list) }))
    };
    let request = |previous: &Value, next: &Value, options: Option<Value>| {
        let predecessor = obj(vec![
            ("id", Value::string_utf8("001")),
            ("digest", Value::string_utf8(&"a".repeat(64))),
        ]);
        let mut fields = vec![
            ("id", Value::string_utf8("002")),
            ("predecessor", if previous == &Value::Null { Value::Null } else { predecessor }),
            ("previous", previous.clone()),
            ("next", next.clone()),
        ];
        fields.extend(options.map(|options| ("options", options)));
        engine
            .compile_table_migration(&obj(fields), &mut Context::ordinary())
            .unwrap()
    };
    let [a, b, c] = LAKEBASE;
    let (two, three) = (listed(&[a, b]), listed(&LAKEBASE));

    for (previous, next, options) in [
        (&two, &three, change(&[c], &[])),
        (&three, &two, change(&[], &[c])),
        (&two, &listed(&[b, c]), change(&[c], &[a])),
        (&listed(&[]), &three, change(&LAKEBASE, &[])),
        (&three, &listed(&[]), change(&[], &LAKEBASE)),
    ] {
        let result = request(previous, next, Some(options.clone()));
        assert!(compiled(&result), "{result:?}");
        let plan = member(&result, "plan").unwrap();
        assert_eq!(member(plan, "version"), Some(&Value::string_utf8("umf.table-migration/0.8")));
        assert_eq!(member(plan, "steps"), Some(&Value::Array(vec![])));
        assert_eq!(member(plan, "options"), Some(&options));
        assert_eq!(member(plan, "requiresApproval"), Some(&Value::Bool(true)));
        assert_eq!(&engine.verify_table_migration(plan, &mut Context::ordinary()).unwrap(), plan);
        let mut edited = plan.clone();
        set(&mut edited, "options", change(&[], &[]));
        assert!(engine.verify_table_migration(&edited, &mut Context::ordinary()).is_err());
    }

    // Without the explicit change, a different list is still another installation.
    let ordinary = obj(vec![
        ("version", Value::string_utf8("umf.table-migration-options/0.1")),
        ("backfills", Value::Array(vec![])),
        ("concurrentIndexes", Value::Array(vec![])),
    ]);
    for options in [None, Some(ordinary)] {
        assert!(!compiled(&request(&two, &three, options)));
    }

    let mut other_role = with_tolerated(base.clone(), names(&LAKEBASE));
    set(&mut other_role, "ownerRole", Value::string_utf8("another_owner"));
    let mut extra = change(&[c], &[]);
    set(&mut extra, "backfills", Value::Array(vec![]));
    let one = listed(&[a]);
    let refused = [
        ("omitted name", &two, three.clone(), change(&[], &[])),
        ("another name", &two, three.clone(), change(&["public.other()"], &[])),
        ("wildcard", &two, three.clone(), change(&["public.*"], &[])),
        ("reversed direction", &two, three.clone(), change(&[], &[c])),
        ("unsorted addition", &one, three.clone(), change(&[c, b], &[])),
        ("unsorted removal", &three, one.clone(), change(&[], &[c, b])),
        ("unchanged list", &two, two.clone(), change(&[], &[])),
        ("no predecessor", &Value::Null, three.clone(), change(&LAKEBASE, &[])),
        ("another role", &two, bundle(&text, &other_role), change(&[c], &[])),
        (
            "other source bytes",
            &two,
            bundle(&format!("{text} "), &with_tolerated(base.clone(), names(&LAKEBASE))),
            change(&[c], &[]),
        ),
        ("another option", &two, three.clone(), extra),
    ];
    for (label, previous, next, options) in refused {
        let result = request(previous, &next, Some(options));
        assert!(!compiled(&result), "{label} must be refused: {result:?}");
    }
}

#[test]
fn tolerated_grantees_are_exact_digest_bound_and_refused_otherwise() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let (text, base) = fixture();
    let with = |list: Option<Value>| {
        let mut configuration = base.clone();
        let Value::Object(fields) = &mut configuration else { panic!("object") };
        fields.extend(list.map(|list| (Utf16::from("toleratedGrantees"), list)));
        compile(&engine, &text, &configuration)
    };
    let roles = |list: &[&str]| Some(Value::Array(names(list).unwrap()));
    let digest = |result: &Value, key: &str| {
        assert!(compiled(result), "{result:?}");
        member(member(result, "bundle").unwrap(), key).unwrap().clone()
    };
    let plain = with(None);
    let named = with(roles(&["platform_reader_16408", "platform_superuser"]));
    for key in ["configurationDigest", "bundleDigest"] {
        assert_ne!(digest(&plain, key), digest(&named, key), "{key}");
    }
    assert_eq!(digest(&plain, "steps"), digest(&named, "steps"));
    engine
        .verify_table_deployment(member(&named, "bundle").unwrap(), &mut Context::ordinary())
        .unwrap();
    assert!(compiled(&with(roles(&["Odd role.\"name\""]))));
    assert!(compiled(&with(roles(&["é".repeat(31).as_str()]))));

    let many: Vec<String> = (0..33).map(|i| format!("role_{i:02}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert!(compiled(&with(roles(&many[..32]))));
    for (label, list) in [
        ("empty", Some(Value::Array(vec![]))),
        ("not an array", Some(Value::string_utf8("platform"))),
        ("not a string", Some(Value::Array(vec![Value::Bool(true)]))),
        ("too many", roles(&many)),
        ("unsorted", roles(&["b", "a"])),
        ("duplicate", roles(&["a", "a"])),
        ("empty name", roles(&[""])),
        ("over 63 bytes", roles(&["é".repeat(32).as_str()])),
        ("wildcard", roles(&["platform_*"])),
        ("pattern", roles(&["platform_%"])),
        ("control character", roles(&["a\n"])),
        ("public", roles(&["public"])),
        ("PUBLIC", roles(&["PUBLIC"])),
        ("system role", roles(&["pg_read_all_data"])),
        ("owner role", roles(&["note_owner"])),
        ("person role", roles(&["note_person"])),
        ("batch role", roles(&["note_batch"])),
        ("group role", roles(&["note_billing_admin"])),
    ] {
        assert!(!compiled(&with(list)), "{label} must be refused");
    }
}

#[test]
fn tolerated_extensions_are_exact_digest_bound_and_refused_otherwise() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let (text, base) = fixture();
    let with = |list: Option<Value>| {
        let mut configuration = base.clone();
        if let Some(list) = list {
            set(&mut configuration, "toleratedExtensions", list);
        }
        compile(&engine, &text, &configuration)
    };
    let listed = |list: &[&str]| Some(Value::Array(names(list).unwrap()));
    let digest = |result: &Value| {
        assert!(compiled(result), "{result:?}");
        member(member(result, "bundle").unwrap(), "configurationDigest").unwrap().clone()
    };
    assert_ne!(digest(&with(None)), digest(&with(listed(&["pg_trgm", "vector"]))));
    for (label, list) in [
        ("empty", Some(Value::Array(vec![]))),
        ("not a string", Some(Value::Array(vec![Value::Bool(true)]))),
        ("unsorted", listed(&["vector", "pg_trgm"])),
        ("duplicate", listed(&["vector", "vector"])),
        ("empty name", listed(&[""])),
        ("wildcard", listed(&["*"])),
        ("pattern", listed(&["vec%"])),
        ("over 63 bytes", listed(&["é".repeat(32).as_str()])),
    ] {
        assert!(!compiled(&with(list)), "{label} must be refused");
    }
}

#[test]
fn one_change_plan_carries_any_of_the_tolerated_lists() {
    let resources = resources();
    let engine = CodegenEngine::new(&resources);
    let (text, base) = fixture();
    let listed = |functions: &[&str], grantees: &[&str]| {
        let mut configuration = base.clone();
        for (key, list) in [("toleratedFunctions", functions), ("toleratedGrantees", grantees)] {
            if !list.is_empty() {
                set(&mut configuration, key, Value::Array(names(list).unwrap()));
            }
        }
        let result = compile(&engine, &text, &configuration);
        assert!(compiled(&result), "{result:?}");
        member(&result, "bundle").unwrap().clone()
    };
    let options = |functions: Option<[&[&str]; 2]>, grantees: Option<[&[&str]; 2]>| {
        let mut fields = vec![("version", Value::string_utf8("umf.table-migration-options/0.8"))];
        for (key, change) in [("toleratedFunctions", functions), ("toleratedGrantees", grantees)] {
            fields.extend(change.map(|[add, remove]| {
                (key, obj(vec![
                    ("add", Value::Array(names(add).unwrap())),
                    ("remove", Value::Array(names(remove).unwrap())),
                ]))
            }));
        }
        obj(fields)
    };
    let request = |previous: &Value, next: &Value, options: Option<&Value>| {
        let mut fields = vec![
            ("id", Value::string_utf8("002")),
            ("predecessor", obj(vec![
                ("id", Value::string_utf8("001")),
                ("digest", Value::string_utf8(&"a".repeat(64))),
            ])),
            ("previous", previous.clone()),
            ("next", next.clone()),
        ];
        fields.extend(options.map(|options| ("options", options.clone())));
        engine
            .compile_table_migration(&obj(fields), &mut Context::ordinary())
            .unwrap()
    };
    let f = LAKEBASE[0];
    let (none, role, both) = (listed(&[], &[]), listed(&[], &["plat_a"]), listed(&[f], &["plat_a"]));
    for (previous, next, options) in [
        (&none, &role, options(None, Some([&["plat_a"], &[]]))),
        (&role, &none, options(None, Some([&[], &["plat_a"]]))),
        (&role, &listed(&[], &["plat_b"]), options(None, Some([&["plat_b"], &["plat_a"]]))),
        (&role, &both, options(Some([&[f], &[]]), None)),
        (&none, &both, options(Some([&[f], &[]]), Some([&["plat_a"], &[]]))),
    ] {
        let result = request(previous, next, Some(&options));
        assert!(compiled(&result), "{result:?}");
        let plan = member(&result, "plan").unwrap();
        assert_eq!(member(plan, "options"), Some(&options));
        assert_eq!(&engine.verify_table_migration(plan, &mut Context::ordinary()).unwrap(), plan);
        assert!(!compiled(&request(previous, next, None)), "an ordinary migration must not change the list");
    }
    let mut vector = base.clone();
    set(&mut vector, "toleratedExtensions", Value::Array(names(&["vector"]).unwrap()));
    let vector = compile(&engine, &text, &vector);
    let vector = member(&vector, "bundle").unwrap();
    let add = obj(vec![
        ("version", Value::string_utf8("umf.table-migration-options/0.8")),
        ("toleratedExtensions", obj(vec![
            ("add", Value::Array(names(&["vector"]).unwrap())),
            ("remove", Value::Array(vec![])),
        ])),
    ]);
    assert!(compiled(&request(&none, vector, Some(&add))));
    assert!(!compiled(&request(&none, vector, None)));
    for (label, previous, next, options) in [
        ("undeclared list", &none, &both, options(Some([&[f], &[]]), None)),
        ("unchanged list declared", &role, &both, options(Some([&[f], &[]]), Some([&[], &[]]))),
        ("another role", &none, &role, options(None, Some([&["plat_b"], &[]]))),
        ("nothing declared", &none, &role, options(None, None)),
        ("nothing changed", &role, &role, options(None, None)),
    ] {
        assert!(!compiled(&request(previous, next, Some(&options))), "{label} must be refused");
    }
}
