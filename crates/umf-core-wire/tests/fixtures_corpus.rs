// SPDX-License-Identifier: MIT OR Apache-2.0
//! The Rust interface's generic fixture loop: it reads every `*.cases.json`
//! file under `fixtures/`, calls each operation case's operation through the
//! shared request dispatch, and asks the core `fixtures/compare` for the verdict.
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
        Value::Object(members) => members
            .iter()
            .find(|(key, _)| key == &Utf16::from(name))
            .map(|(_, value)| value),
        _ => None,
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.to_utf8().unwrap(),
        _ => panic!("expected a string"),
    }
}

fn object(members: Vec<(&str, Value)>) -> Value {
    Value::Object(
        members
            .into_iter()
            .map(|(name, value)| (Utf16::from(name), value))
            .collect(),
    )
}

fn call(request: &Value) -> String {
    let wire = encode(request, &mut transport_context()).unwrap();
    execute_request(&wire, ResourceProfile::Cooperative, &mut NoCapabilities)
}

fn corpus_files(directory: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            corpus_files(&path, out);
        } else if path.to_string_lossy().ends_with(".cases.json") {
            out.push(path);
        }
    }
}

#[test]
fn every_operation_case_passes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut files = Vec::new();
    corpus_files(&root, &mut files);
    files.sort();
    assert!(!files.is_empty(), "no fixture files found");
    let mut failures = Vec::new();
    let mut ran = 0;
    for file in &files {
        let source = std::fs::read_to_string(file).unwrap();
        let document = parse(&source);
        let Some(Value::Array(cases)) = member(&document, "cases").cloned() else {
            panic!("{} has no cases", file.display());
        };
        for case in &cases {
            if text(member(case, "kind").unwrap()) != "operation" {
                continue;
            }
            let mut request = vec![(
                Utf16::from("op"),
                member(case, "operation").unwrap().clone(),
            )];
            if let Some(Value::Object(input)) = member(case, "input") {
                request.extend(input.iter().cloned());
            }
            if let Some(Value::Object(paths)) =
                member(case, "resources").or(member(&document, "resources"))
            {
                let resources = paths
                    .iter()
                    .map(|(name, path)| {
                        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                            .join("../..")
                            .join(text(path));
                        (name.clone(), parse(&std::fs::read_to_string(path).unwrap()))
                    })
                    .collect();
                request.push((Utf16::from("resources"), Value::Object(resources)));
            }
            let observed = call(&Value::Object(request));
            let verdict = call(&object(vec![
                ("op", Value::string_utf8("fixtures/compare")),
                ("case", case.clone()),
                ("observed", Value::string_utf8(observed)),
            ]));
            let envelope: serde_json::Value = serde_json::from_str(&verdict).unwrap();
            let id = format!("{}#{}", file.display(), text(member(case, "id").unwrap()));
            ran += 1;
            if envelope["status"] != "ok" {
                failures.push(format!("{id}: comparison refused {verdict}"));
                continue;
            }
            let report =
                decode(envelope["wire"].as_str().unwrap(), &mut transport_context()).unwrap();
            if member(&report, "pass") != Some(&Value::Bool(true)) {
                failures.push(format!("{id}: {:?}", member(&report, "differences")));
            }
        }
    }
    assert!(ran > 0, "no operation cases ran");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
