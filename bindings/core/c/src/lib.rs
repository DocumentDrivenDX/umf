// SPDX-License-Identifier: MIT OR Apache-2.0
//! The C ABI over the one dispatch: three symbols and nothing else. SD-039 section 3.
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::slice;

use umf_core_wire::json_face::{execute_json, Status};

/// The ABI shape version: these symbols, the status codes and the envelope profile.
pub const ABI_VERSION: u32 = 1;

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
            Ok(text) => execute_json(text),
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

    #[test]
    fn hello_round_trip() {
        assert_eq!(umf_abi_version(), 1);
        let (status, text) = call(br#"{"op":"core/hello"}"#);
        assert_eq!(status, 0);
        assert!(text.contains("\"status\":\"ok\""));
    }

    #[test]
    fn bad_calls() {
        assert_eq!(call(&[0xff, 0xfe]).0, 2);
        // SAFETY: a null result pointer is the documented bad call and nothing is written.
        assert_eq!(unsafe { umf_call(b"{}".as_ptr(), 2, std::ptr::null_mut(), std::ptr::null_mut()) }, 2);
    }
}
