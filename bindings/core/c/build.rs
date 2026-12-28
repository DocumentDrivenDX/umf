// SPDX-License-Identifier: MIT OR Apache-2.0
// The test-panic operation exists only in builds that are not release builds.
fn main() {
    let release = std::env::var("PROFILE").is_ok_and(|profile| profile == "release");
    let injected = std::env::var_os("CARGO_FEATURE_TEST_PANIC").is_some();
    assert!(!(release && injected), "the test-panic feature is refused in release builds");
}
