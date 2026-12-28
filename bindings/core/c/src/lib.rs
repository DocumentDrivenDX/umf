// SPDX-License-Identifier: MIT OR Apache-2.0
//! The C ABI over the one dispatch: three symbols and nothing else. SD-039 section 3.
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::slice;

use umf_core_wire::json_face::{execute_json, Status};

/// The ABI shape version: these symbols, the status codes and the envelope profile.
pub const ABI_VERSION: u32 = 1;

/// The request that makes a `test-panic` build panic inside the dispatch.
#[cfg(feature = "test-panic")]
pub const TEST_PANIC_REQUEST: &str = r#"{"op":"umf/test-panic"}"#;

fn error_text(code: &str, message: &str) -> String {
    format!(
        "{{\"profile\":\"umf.core-json/1\",\"status\":\"error\",\"code\":\"{code}\",\"path\":\"\",\"message\":\"{message}\"}}"
    )
}

#[no_mangle]
pub extern "C" fn umf_abi_version() -> u32 {
    ABI_VERSION
}

/// # Safety
/// `request` must point to `request_len` readable bytes or be null; `result` and
/// `result_len` must be valid for writes or null.
#[no_mangle]
pub unsafe extern "C" fn umf_call(
    request: *const u8,
    request_len: usize,
    result: *mut *mut u8,
    result_len: *mut usize,
) -> i32 {
    if result.is_null() || result_len.is_null() {
        return Status::BadCall as i32;
    }
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        if request.is_null() || request_len == 0 {
            return (Status::BadCall, error_text("ABI_REQUEST", "Request is null or empty"));
        }
        // SAFETY: the caller guarantees `request` points to `request_len` readable bytes
        // for the duration of the call, and it is not null here.
        let bytes = unsafe { slice::from_raw_parts(request, request_len) };
        match std::str::from_utf8(bytes) {
            Ok(text) => {
                #[cfg(feature = "test-panic")]
                if text == TEST_PANIC_REQUEST {
                    umf_core_wire::process_engine_cache::raise_test_panic();
                }
                execute_json(text)
            }
            Err(_) => (Status::BadCall, error_text("ABI_REQUEST", "Request is not UTF-8")),
        }
    }));
    let (status, text) = outcome
        .unwrap_or_else(|_| (Status::Internal, error_text("INTERNAL", "A panic was caught in the library")));
    let boxed = text.into_bytes().into_boxed_slice();
    let length = boxed.len();
    let pointer = Box::into_raw(boxed) as *mut u8;
    // SAFETY: both output pointers were checked non-null above and the caller guarantees
    // they are valid for writes.
    unsafe {
        *result = pointer;
        *result_len = length;
    }
    status as i32
}

/// # Safety
/// `result` and `result_len` must be exactly a pair returned by `umf_call`, released once, or
/// `result` is null.
#[no_mangle]
pub unsafe extern "C" fn umf_free(result: *mut u8, result_len: usize) {
    if result.is_null() {
        return;
    }
    // SAFETY: the pair came from a boxed slice of this length made in `umf_call`.
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(result, result_len)) });
}

#[cfg(test)]
mod tests {
    use super::*;

    const REQUEST_DEPTH: usize = 256;

    fn call(request: &[u8]) -> (i32, String) {
        let (mut out, mut len) = (std::ptr::null_mut(), 0usize);
        // SAFETY: the pointers are valid locals and the request slice is live.
        let status = unsafe { umf_call(request.as_ptr(), request.len(), &mut out, &mut len) };
        // SAFETY: umf_call wrote a buffer of `len` bytes at `out`.
        let text = unsafe { String::from_utf8(slice::from_raw_parts(out, len).to_vec()).unwrap() };
        // SAFETY: the pair is released once.
        unsafe { umf_free(out, len) };
        (status, text)
    }

    fn code(text: &str) -> String {
        let envelope: serde_json::Value = serde_json::from_str(text).unwrap();
        envelope["code"].as_str().unwrap_or_default().to_string()
    }

    #[test]
    fn hello_round_trip() {
        assert_eq!(umf_abi_version(), 1);
        let (status, text) = call(br#"{"op":"core/hello"}"#);
        assert_eq!(status, 0);
        assert!(text.contains("\"status\":\"ok\""));
    }

    #[test]
    fn refused_is_status_one() {
        let (status, text) = call(br#"{"op":"nope"}"#);
        assert_eq!(status, 1);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&text).unwrap()["status"], "error");
    }

    #[test]
    fn null_request_and_zero_length_are_bad_calls() {
        let (mut out, mut len) = (std::ptr::null_mut(), 0usize);
        // SAFETY: a null request is the documented bad call; the outputs are valid locals.
        let status = unsafe { umf_call(std::ptr::null(), 5, &mut out, &mut len) };
        assert_eq!(status, 2);
        // SAFETY: the library wrote a buffer of `len` bytes at `out`, released once.
        let text = unsafe { String::from_utf8(slice::from_raw_parts(out, len).to_vec()).unwrap() };
        // SAFETY: the pair is released once.
        unsafe { umf_free(out, len) };
        assert_eq!(code(&text), "ABI_REQUEST");
        let (status, text) = call(b"");
        assert_eq!(status, 2);
        assert_eq!(code(&text), "ABI_REQUEST");
    }

    #[test]
    fn null_outputs_are_bad_calls_and_write_nothing() {
        let (mut out, mut len) = (std::ptr::null_mut(), 0usize);
        let request = b"{}";
        // SAFETY: a null output pointer is the documented bad call; nothing is written.
        unsafe {
            assert_eq!(umf_call(request.as_ptr(), 2, std::ptr::null_mut(), &mut len), 2);
            assert_eq!(umf_call(request.as_ptr(), 2, &mut out, std::ptr::null_mut()), 2);
        }
        assert!(out.is_null());
        assert_eq!(len, 0);
    }

    #[test]
    fn free_accepts_null() {
        // SAFETY: a null result is documented as accepted.
        unsafe { umf_free(std::ptr::null_mut(), 0) };
    }

    #[test]
    fn invalid_utf8_and_non_json_are_bad_calls() {
        for request in [&[0xff, 0xfe][..], b"\xc3\x28", b"not json", b"{", br#"{"op":"core/hello"} x"#] {
            let (status, text) = call(request);
            assert_eq!(status, 2, "{request:?}");
            assert_eq!(code(&text), "ABI_REQUEST");
        }
    }

    #[test]
    fn over_limit_request_is_a_bad_call() {
        let request = vec![b' '; umf_core_wire::json_face::MAX_REQUEST_BYTES + 1];
        let (status, text) = call(&request);
        assert_eq!(status, 2);
        assert_eq!(code(&text), "ABI_REQUEST");
    }

    #[test]
    fn depth_limit_is_exact() {
        // The request object is level 1; `x` nests arrays below it.
        let nest = |arrays: usize| format!("{{\"op\":\"core/hello\",\"x\":{}1{}}}", "[".repeat(arrays), "]".repeat(arrays));
        let accepted = call(nest(REQUEST_DEPTH - 1).as_bytes());
        assert_eq!(accepted.0, 0);
        let refused = call(nest(REQUEST_DEPTH).as_bytes());
        assert_eq!(refused.0, 1);
        assert_eq!(code(&refused.1), "LIMIT");
    }

    #[test]
    fn header_matches_the_exports() {
        let header = include_str!("../../go/umf.h");
        for prototype in [
            "uint32_t umf_abi_version(void);",
            "int32_t umf_call(const uint8_t *request, size_t request_len,\n                 uint8_t **result, size_t *result_len);",
            "void umf_free(uint8_t *result, size_t result_len);",
        ] {
            assert!(header.contains(prototype), "header lacks {prototype}");
        }
        let _: extern "C" fn() -> u32 = umf_abi_version;
        let _: unsafe extern "C" fn(*const u8, usize, *mut *mut u8, *mut usize) -> i32 = umf_call;
        let _: unsafe extern "C" fn(*mut u8, usize) = umf_free;
        for (name, status) in [
            ("UMF_STATUS_OK", Status::Ok),
            ("UMF_STATUS_REFUSED", Status::Refused),
            ("UMF_STATUS_BAD_CALL", Status::BadCall),
            ("UMF_STATUS_INTERNAL", Status::Internal),
        ] {
            let line = header.lines().find(|line| line.starts_with(&format!("#define {name} "))).unwrap();
            let value: i32 = line.split_whitespace().last().unwrap().parse().unwrap();
            assert_eq!(value, status as i32, "{name}");
        }
        assert!(header.contains(&format!("{ABI_VERSION} for this design")));
    }

    #[cfg(feature = "test-panic")]
    #[test]
    fn a_panic_is_internal_and_the_library_stays_usable() {
        assert_eq!(call(br#"{"op":"core/hello"}"#).0, 0);
        assert_eq!(call(br#"{"op":"nope"}"#).0, 1);
        let (status, text) = call(TEST_PANIC_REQUEST.as_bytes());
        assert_eq!(status, 3);
        assert_eq!(code(&text), "INTERNAL");
        assert_eq!(call(br#"{"op":"core/hello"}"#).0, 0);
        assert_eq!(call(br#"{"op":"nope"}"#).0, 1);
    }

    #[test]
    fn calls_from_many_threads_agree() {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                std::thread::spawn(|| {
                    for _ in 0..200 {
                        assert_eq!(call(br#"{"op":"core/hello"}"#).0, 0);
                        assert_eq!(call(b"not json").0, 2);
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
    }
}
