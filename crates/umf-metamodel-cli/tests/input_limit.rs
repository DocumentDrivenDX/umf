// SPDX-License-Identifier: MIT OR Apache-2.0
use std::process::{Command, Stdio};

// The workspace lib package `umf-metamodel` shares its name with this binary,
// so cargo does not expose a usable `CARGO_BIN_EXE_` value. Search upward from
// the compiled test executable for the sibling bin instead.
fn metamodel_bin() -> std::path::PathBuf {
    if let Ok(path) = std::env::var("CARGO_BIN_EXE_umf_metamodel") {
        return std::path::PathBuf::from(path);
    }
    let mut dir = std::env::current_exe().expect("test executable");
    for _ in 0..8 {
        dir.pop();
        let candidate = dir.join("umf-metamodel");
        if candidate.is_file() {
            return candidate;
        }
    }
    panic!("umf-metamodel executable not found near {:?}", std::env::current_exe());
}

// One byte over the 32 MiB transport cap that already bounds stdin reads.
const OVERSIZE: usize = 32 * 1024 * 1024 + 1;

fn feed_and_wait(command: &mut Command) -> std::process::Output {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
        .wait_with_output()
        .unwrap()
}

#[test]
fn metamodel_input_files_are_refused_above_the_transport_cap() {
    let path =
        std::env::temp_dir().join(format!("umf-metamodel-input-limit-{}.yaml", std::process::id()));
    std::fs::write(&path, vec![b'x'; OVERSIZE]).unwrap();

    // `parse --input` refuses the oversize file with the capped transport error.
    let mut parse_command = Command::new(metamodel_bin());
    parse_command.args(["metamodel", "parse", "--input"]).arg(&path);
    let output = feed_and_wait(&mut parse_command);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("transport limit"), "{stderr}");

    // `outputs --input` carries the same cap.
    let mut outputs_command = Command::new(metamodel_bin());
    outputs_command
        .args(["metamodel", "outputs", "--input"])
        .arg(&path)
        .args(["--compiler-sha256", &"0".repeat(64)]);
    let output = feed_and_wait(&mut outputs_command);
    let _ = std::fs::remove_file(&path);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("transport limit"), "{stderr}");
}