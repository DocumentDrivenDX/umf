// SPDX-License-Identifier: MIT OR Apache-2.0
use std::io::Write;
use std::process::{Command, Stdio};

use umf_core::{Context, Utf16, Value};

const CORE_LINE_CAP: usize = 256 * 1024 * 1024;
const METAMODEL_CAP: usize = 32 * 1024 * 1024;
const LARGE_REQUEST_BYTES: usize = 36_700_000;

fn parse(text: &str) -> Value {
    umf_core::serialization::read_json_value(
        &text.encode_utf16().collect::<Vec<_>>(),
        umf_core::serialization::Format::Json,
        &mut Context::ordinary(),
    )
    .unwrap()
}

fn request_line(op: &str) -> String {
    let members = vec![
        (Utf16::from("op"), Value::string_utf8(op)),
        (
            Utf16::from("resources"),
            Value::Object(vec![
                (
                    Utf16::from("coreSchema"),
                    parse(include_str!("../../../spec/core/schema.json")),
                ),
                (
                    Utf16::from("referenceSchema"),
                    parse(include_str!(
                        "../../../spec/core/semantic-type-reference.schema.json"
                    )),
                ),
                (
                    Utf16::from("packageSchema"),
                    parse(include_str!(
                        "../../../spec/core/extension-package.schema.json"
                    )),
                ),
                (
                    Utf16::from("constraints"),
                    parse(include_str!(
                        "../../../spec/metamodel/generated/core-constraints.json"
                    )),
                ),
                (
                    Utf16::from("domainPolicy"),
                    parse(include_str!(
                        "../../../spec/metamodel/generated/domain-policy.json"
                    )),
                ),
            ]),
        ),
    ];
    umf_core_wire::encode(
        &Value::Object(members),
        &mut umf_core_wire::transport_context(),
    )
    .unwrap()
}

fn oversize_payload() -> Vec<u8> {
    vec![b'x'; METAMODEL_CAP + 1]
}

fn feed_and_wait(command: &mut Command, payload: Vec<u8>) -> std::process::Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    std::thread::spawn(move || {
        let _ = stdin.write_all(&payload);
    });
    child.wait_with_output().unwrap()
}

#[test]
fn core_and_metamodel_reads_refuse_oversize_transport() {
    let mut core_command = Command::new(env!("CARGO_BIN_EXE_umf"));
    core_command.args(["core", "--stdin-wire"]);
    let output = feed_and_wait(&mut core_command, vec![b'x'; CORE_LINE_CAP + 1]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("\"code\":\"RESOURCE_LIMIT\""), "{stdout}");
    assert!(stdout.contains("\"status\":\"error\""), "{stdout}");

    let mut parse_command = Command::new(env!("CARGO_BIN_EXE_umf"));
    parse_command.args(["metamodel", "parse", "--stdin-wire"]);
    let output = feed_and_wait(&mut parse_command, oversize_payload());
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("transport limit"), "{stderr}");

    let path = std::env::temp_dir().join(format!("umf-input-limit-{}.yaml", std::process::id()));
    std::fs::write(&path, oversize_payload()).unwrap();
    let mut input_command = Command::new(env!("CARGO_BIN_EXE_umf"));
    input_command
        .args(["metamodel", "parse", "--input"])
        .arg(&path);
    let output = feed_and_wait(&mut input_command, Vec::new());
    let _ = std::fs::remove_file(&path);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("transport limit"), "{stderr}");
}

#[test]
fn core_oversize_line_is_refused_without_discarding_the_batch() {
    let mut payload = Vec::new();
    payload.extend_from_slice(request_line("list-kinds").as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(&vec![b'x'; CORE_LINE_CAP + 100_000]);
    payload.push(b'\n');
    for _ in 0..3 {
        payload.extend_from_slice(request_line("list-kinds").as_bytes());
        payload.push(b'\n');
    }
    let mut command = Command::new(env!("CARGO_BIN_EXE_umf"));
    command.args(["core", "--stdin-wire"]);
    let output = feed_and_wait(&mut command, payload);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let envelopes: Vec<&str> = stdout.lines().collect();
    assert_eq!(envelopes.len(), 5, "{stdout}");
    assert!(
        envelopes[0].contains("\"status\":\"ok\""),
        "{}",
        envelopes[0]
    );
    assert!(
        envelopes[1].contains("\"code\":\"RESOURCE_LIMIT\""),
        "{}",
        envelopes[1]
    );
    for envelope in &envelopes[2..] {
        assert!(envelope.contains("\"status\":\"ok\""), "{envelope}");
    }
}

#[test]
fn core_request_line_cap_excludes_the_newline() {
    let mut payload = Vec::new();
    payload.extend(std::iter::repeat(b'x').take(CORE_LINE_CAP));
    payload.push(b'\n');
    payload.extend(std::iter::repeat(b'x').take(CORE_LINE_CAP + 1));
    payload.push(b'\n');
    let mut command = Command::new(env!("CARGO_BIN_EXE_umf"));
    command.args(["core", "--stdin-wire"]);
    let output = feed_and_wait(&mut command, payload);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let envelopes: Vec<&str> = stdout.lines().collect();
    assert_eq!(envelopes.len(), 2, "{stdout}");
    assert!(!envelopes[0].contains("RESOURCE_LIMIT"), "{}", envelopes[0]);
    assert!(
        envelopes[1].contains("\"code\":\"RESOURCE_LIMIT\""),
        "{}",
        envelopes[1]
    );
}

#[test]
fn core_answers_a_single_request_of_more_than_36_megabytes() {
    let mut payload = request_line("list-kinds").into_bytes();
    payload.resize(LARGE_REQUEST_BYTES, b' ');
    payload.push(b'\n');
    let mut command = Command::new(env!("CARGO_BIN_EXE_umf"));
    command.args(["core", "--stdin-wire"]);
    let output = feed_and_wait(&mut command, payload);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("\"status\":\"ok\""), "{stdout}");
}
