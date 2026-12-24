// SPDX-License-Identifier: MIT OR Apache-2.0
use std::path::{Path, PathBuf};

use umf_core::{
    serialization::{read_json_value, Format},
    Capabilities, Context, Diagnostic, ResourceProfile, SemanticContext, Utf16, Value,
};
use umf_core_wire::{decode, encode, execute_request, transport_context};

struct NoCapabilities;
impl Capabilities for NoCapabilities {
    fn validate_extension(
        &mut self,
        _: u64,
        _: &Value,
        _: &SemanticContext,
    ) -> Result<Vec<Diagnostic>, Utf16> {
        Ok(Vec::new())
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap()
}

fn call(request: &serde_json::Value) -> String {
    let value = read_json_value(
        &request.to_string().encode_utf16().collect::<Vec<_>>(),
        Format::Json,
        &mut Context::catalog(),
    )
    .unwrap();
    let wire = encode(&value, &mut transport_context()).unwrap();
    execute_request(&wire, ResourceProfile::Cooperative, &mut NoCapabilities)
}

fn resources() -> serde_json::Value {
    let load = |path: &str| serde_json::from_str::<serde_json::Value>(&read(path)).unwrap();
    serde_json::json!({
        "coreSchema": load("spec/core/schema.json"),
        "referenceSchema": load("spec/core/semantic-type-reference.schema.json"),
        "packageSchema": load("spec/core/extension-package.schema.json"),
        "constraints": load("spec/metamodel/generated/core-constraints.json"),
        "domainPolicy": load("spec/metamodel/generated/domain-policy.json"),
        "tablesPackage": load("spec/extensions/tables/package.json"),
        "actionsPackage": load("spec/extensions/actions/package.json"),
        "bindingPackage": load("spec/extensions/binding/package.json"),
        "stableBindingPackage": load("spec/extensions/binding-stable/package.json"),
    })
}

fn row_rules_files() -> Vec<PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir(root().join("fixtures/table-lifecycle/row-rules"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    files
}

fn cases(path: &Path) -> Vec<serde_json::Value> {
    let file: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    file["cases"].as_array().cloned().unwrap_or_default()
}

#[test]
fn every_operation_case_passes_with_the_resource_cohort() {
    let resources = resources();
    let mut failures = Vec::new();
    let mut ran = 0;
    for file in row_rules_files() {
        for case in cases(&file) {
            if case["kind"] != "operation" {
                continue;
            }
            let mut request = serde_json::json!({"op": case["operation"], "resources": resources});
            for (name, value) in case["input"].as_object().unwrap() {
                request[name] = value.clone();
            }
            let observed = call(&request);
            let verdict = call(&serde_json::json!({
                "op": "fixtures/compare", "case": case, "observed": observed,
            }));
            let envelope: serde_json::Value = serde_json::from_str(&verdict).unwrap();
            let id = format!("{}#{}", file.display(), case["id"].as_str().unwrap());
            ran += 1;
            if envelope["status"] != "ok" {
                failures.push(format!("{id}: comparison refused {verdict}"));
                continue;
            }
            let report = decode(envelope["wire"].as_str().unwrap(), &mut transport_context()).unwrap();
            let report = umf_core::serialization::stringify_compact(&report).unwrap().to_utf8().unwrap();
            let report: serde_json::Value = serde_json::from_str(&report).unwrap();
            if report["pass"] != true {
                failures.push(format!("{id}: {}", report["differences"]));
            }
        }
    }
    assert!(ran > 0, "no operation cases ran");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn native_cases_install_exactly_the_compiled_vectors() {
    let root = root().join("fixtures/table-lifecycle/row-rules");
    let vectors = cases(&root.join("vectors-0.1.json"));
    let steps = |id: &str| -> Vec<String> {
        let vector = vectors.iter().find(|case| case["id"] == id).unwrap();
        vector["expect"]["result"]["result"]["bundle"]["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|step| step["sql"].as_str().unwrap().to_owned())
            .collect()
    };
    let per_person = steps("per-person-roles");
    let signed = steps("signed-identity");
    let native = cases(&root.join("native.cases.json"));
    assert!(!native.is_empty());
    for case in native {
        let installed: Vec<String> = case["statements"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|statement| statement["role"] == "teams_owner")
            .map(|statement| statement["sql"].as_str().unwrap().to_owned())
            .collect();
        let id = case["id"].as_str().unwrap();
        let wanted = if installed.iter().any(|sql| sql.contains("umf_identity_keys")) {
            &signed
        } else {
            &per_person
        };
        assert_eq!(&installed, wanted, "{id} installs something other than the compiled bundle");
    }
}
