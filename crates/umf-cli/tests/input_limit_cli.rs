// SPDX-License-Identifier: MIT OR Apache-2.0
use std::io::Write;
use std::process::{Command, Stdio};

use umf_core::{Context, Utf16, Value};

// One byte over the 32 MiB transport cap used by the core and metamodel reads.
const OVERSIZE: usize = 32 * 1024 * 1024 + 1;
// The reviewed large-batch wire volume, expressed in decimal megabytes.
const BATCH_TOTAL_BYTES: usize = 36_700_000;

fn parse(text: &str) -> Value {
    umf_core::serialization::read_json_value(
        &text.encode_utf16().collect::<Vec<_>>(),
        umf_core::serialization::Format::Json,
        &mut Context::ordinary(),
    )
    .unwrap()
}

/// Encodes one admitted core request line with the explicit resource set the
/// shared request engine requires.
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
                    parse(include_str!("../../../spec/core/extension-package.schema.json")),
                ),
                (
                    Utf16::from("constraints"),
                    parse(include_str!("../../../spec/metamodel/generated/core-constraints.json")),
                ),
                (
                    Utf16::from("domainPolicy"),
                    parse(include_str!("../../../spec/metamodel/generated/domain-policy.json")),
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
    vec![b'x'; OVERSIZE]
}

fn feed_and_wait(command: &mut Command, payload: Vec<u8>) -> std::process::Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The reader may stop at its cap before draining the stream; a broken pipe
    // on our side is an acceptable outcome, so ignore write errors here.
    let mut stdin = child.stdin.take().unwrap();
    std::thread::spawn(move || {
        let _ = stdin.write_all(&payload);
    });
    child.wait_with_output().unwrap()
}

#[test]
fn core_and_metamodel_reads_refuse_oversize_transport() {
    // `umf core` admits batched request lines in one stream; a single line above
    // the cap refuses with the coded transport-limit error.
    let mut core_command = Command::new(env!("CARGO_BIN_EXE_umf"));
    core_command.args(["core", "--stdin-wire"]);
    let output = feed_and_wait(&mut core_command, oversize_payload());
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    // The refusal arrives as a coded core-wire error envelope.
    assert!(stdout.contains("\"code\":\"RESOURCE_LIMIT\""), "{stdout}");
    assert!(stdout.contains("\"status\":\"error\""), "{stdout}");

    // The metamodel stdin reads are capped for the whole input.
    let mut parse_command = Command::new(env!("CARGO_BIN_EXE_umf"));
    parse_command.args(["metamodel", "parse", "--stdin-wire"]);
    let output = feed_and_wait(&mut parse_command, oversize_payload());
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("transport limit"), "{stderr}");

    // The metamodel --input file reads carry the same cap.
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
    // An oversized request line receives its own coded refusal; the responses
    // before and after it stay aligned with their request lines.
    let mut payload = Vec::new();
    payload.extend_from_slice(request_line("list-kinds").as_bytes());
    payload.push(b'\n');
    payload.extend_from_slice(&oversize_payload());
    payload.push(b'\n');
    payload.extend_from_slice(b"second\n");
    let mut command = Command::new(env!("CARGO_BIN_EXE_umf"));
    command.args(["core", "--stdin-wire"]);
    let output = feed_and_wait(&mut command, payload);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let envelopes: Vec<&str> = stdout.lines().collect();
    assert_eq!(envelopes.len(), 3, "{stdout}");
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
    assert!(
        !envelopes[2].contains("RESOURCE_LIMIT"),
        "{}",
        envelopes[2]
    );
}

#[test]
fn core_request_line_cap_excludes_the_newline() {
    // A line of exactly the cap is admitted even when its newline follows; one
    // byte more than the cap is refused.
    let mut payload = Vec::new();
    payload.extend(std::iter::repeat(b'x').take(32 * 1024 * 1024));
    payload.push(b'\n');
    payload.extend(std::iter::repeat(b'x').take(OVERSIZE));
    payload.push(b'\n');
    let mut command = Command::new(env!("CARGO_BIN_EXE_umf"));
    command.args(["core", "--stdin-wire"]);
    let output = feed_and_wait(&mut command, payload);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let envelopes: Vec<&str> = stdout.lines().collect();
    assert_eq!(envelopes.len(), 2, "{stdout}");
    assert!(
        !envelopes[0].contains("RESOURCE_LIMIT"),
        "{}",
        envelopes[0]
    );
    assert!(
        envelopes[1].contains("\"code\":\"RESOURCE_LIMIT\""),
        "{}",
        envelopes[1]
    );
}

#[test]
fn core_batch_of_small_lines_totals_more_than_36_megabytes() {
    // A batch whose total wire volume exceeds 36.7 MB is still answered in full
    // as long as every request line fits under the per-line cap.
    let padding = vec![b'x'; 64 * 1024];
    let mut lines: Vec<Vec<u8>> = vec![request_line("list-kinds").into_bytes()];
    let mut total: usize = lines.iter().map(|line| line.len() + 1).sum();
    while total < BATCH_TOTAL_BYTES {
        lines.push(padding.clone());
        total += padding.len() + 1;
    }
    let mut payload = Vec::new();
    for line in &lines {
        payload.extend_from_slice(line);
        payload.push(b'\n');
    }
    assert!(payload.len() >= BATCH_TOTAL_BYTES, "{}", payload.len());
    let mut command = Command::new(env!("CARGO_BIN_EXE_umf"));
    command.args(["core", "--stdin-wire"]);
    let output = feed_and_wait(&mut command, payload);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    let envelopes: Vec<&str> = stdout.lines().collect();
    assert_eq!(envelopes.len(), lines.len(), "{stdout}");
    assert!(
        envelopes[0].contains("\"status\":\"ok\""),
        "{}",
        envelopes[0]
    );
    assert!(
        !stdout.contains("RESOURCE_LIMIT"),
        "no request line reached the transport cap"
    );
}