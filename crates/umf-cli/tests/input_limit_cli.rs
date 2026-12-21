// SPDX-License-Identifier: MIT OR Apache-2.0
use std::io::Write;
use std::process::{Command, Stdio};

// One byte over the 32 MiB transport cap used by the core and metamodel reads.
const OVERSIZE: usize = 32 * 1024 * 1024 + 1;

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