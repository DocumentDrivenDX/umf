// SPDX-License-Identifier: MIT OR Apache-2.0
use std::path::{Path, PathBuf};

fn root(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/table-lifecycle").join(name)
}

fn cases(directory: &str, name: &str) -> Vec<serde_json::Value> {
    let file: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root(directory).join(name)).unwrap(),
    )
    .unwrap();
    file["cases"].as_array().cloned().unwrap_or_default()
}

fn native_cases_install_exactly_the_compiled_vectors(directory: &str) {
    let vectors = cases(directory, "vectors-0.1.cases.json");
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
    let native = cases(directory, "native.cases.json");
    assert!(!native.is_empty());
    let mut installing = 0;
    for case in native {
        let installed: Vec<String> = case["statements"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|statement| statement["role"] == "teams_owner")
            .map(|statement| statement["sql"].as_str().unwrap().to_owned())
            .collect();
        if installed.is_empty() {
            continue;
        }
        installing += 1;
        let id = case["id"].as_str().unwrap();
        let wanted = if installed.iter().any(|sql| sql.contains("umf_identity_keys")) {
            &signed
        } else {
            &per_person
        };
        assert_eq!(&installed, wanted, "{id} installs something other than the compiled bundle");
    }
    assert!(installing > 0);
}

#[test]
fn row_rule_cases_install_exactly_the_compiled_vectors() {
    native_cases_install_exactly_the_compiled_vectors("row-rules");
}

#[test]
fn membership_cases_install_exactly_the_compiled_vectors() {
    native_cases_install_exactly_the_compiled_vectors("memberships");
}
