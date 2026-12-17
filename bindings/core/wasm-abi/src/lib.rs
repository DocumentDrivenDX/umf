// SPDX-License-Identifier: MIT OR Apache-2.0
//! Runtime-neutral raw WASM ABI over UMF prepared state.
//!
//! # Scope
//!
//! This crate exposes the G1a prepared surface of [`umf-core`] through a raw
//! `extern "C"` WASM ABI that any WebAssembly host (wazero, Wasmtime, wasmer,
//! a browser, or the JS SDKs' own runtime) can instantiate. It deliberately
//! avoids wasm-bindgen so the artifact imports no JavaScript: every export is
//! a plain C-signature function over linear-memory spans.
//!
//! The semantic work is not reimplemented here. Every entry point delegates to
//! the same UMF implementation the other SDKs use:
//!
//! * record values evaluate through [`PreparedCoreRecordValues`],
//! * key tuples encode through [`umf_core::core_key_tuple::PreparedCoreKeyTuples`],
//!   the existing prepared key-tuple encoder (profile `v1`),
//! * documents are parsed and serialized by `umf-core`'s metered JSON reader
//!   and writer, under the ordinary resource profile.
//!
//! Carriers are exact: identity, values, results, diagnostics, codes, paths
//! and messages cross the boundary as the same UTF-8 JSON text carriers the
//! core produces. Nothing is renamed, coerced, or lossily transformed.
//!
//! # Profile and revisions
//!
//! * Envelope profile: `umf.prepared-abi/1`.
//! * Source format: the guest reports the core document format it understands
//!   (`0.10.0`) via `umf_prepared_revisions`; prepare rejects any document
//!   whose `umf` member differs with the core's named source errors.
//! * Key tuple encoding profile: `v1` (reported by `umf_prepared_revisions`).
//!
//! # Calling convention
//!
//! All exports return an `i32` status:
//!
//! | Status | Name            | Meaning                                                     |
//! |--------|-----------------|-------------------------------------------------------------|
//! | 0      | OK              | Success; the output span holds an envelope.                 |
//! | 1      | BAD_ARGUMENT    | Null pointer, bad span, oversized span, or bad digest hex.  |
//! | 2      | DIGEST_MISMATCH | A supplied SHA-256 digest did not match its bytes.          |
//! | 3      | OUT_OF_SPACE    | The envelope does not fit `out_cap`; nothing was written.   |
//! | 4      | ENGINE_ERROR    | A named UMF outcome refused the operation.                  |
//! | 5      | INVALID_HANDLE  | Handle unknown, zero, or already dropped.                   |
//!
//! Every non-OK status from an export that takes an output span still writes a
//! named error envelope when it fits, so hosts always receive machine-readable
//! `code`, `path`, and `message`. When the envelope cannot fit, the call
//! returns `OUT_OF_SPACE` and leaves the output span untouched (writes are
//! all-or-nothing).
//!
//! Input spans are `(ptr: *const u8, len: u32)` pairs holding UTF-8 JSON text.
//! A zero-length span with a null pointer reads as empty text; a nonzero length
//! with a null pointer is `BAD_ARGUMENT`. Output spans are `(out: *mut u8,
//! out_cap: u32)`; a nonzero capacity requires a non-null pointer. Individual
//! input spans are capped at [`MAX_SPAN_BYTES`] (32 MiB) so a hostile caller
//! cannot force unbounded allocation; larger spans are refused as
//! `BAD_ARGUMENT` before any copy happens.
//!
//! # Output reading and allocation
//!
//! Each export writes its compact JSON envelope into the output span as one
//! all-or-nothing write and returns its status separately; there is no
//! written-length channel because the status decides what happened: `OK` means
//! the full envelope was written, every other status means the span holds
//! either the named error envelope or nothing this call wrote at all. Hosts
//! that pass zero-filled memory may read the envelope as the prefix up to the
//! first NUL byte (compact JSON never contains a raw NUL); hosts that track
//! their own buffers may instead parse the self-terminating JSON value directly.
//!
//! This ABI deliberately exports no allocator: the guest retains no
//! host-visible allocations. Input spans describe memory the host already
//! placed in the guest linear memory, prepared state is owned by opaque
//! handles inside the guest, and envelopes are written only into host-provided
//! spans, so nothing escapes that the host cannot release on its own schedule.
//!
//! # Failure modes and panics
//!
//! Every input path validates explicitly and reports a named status/envelope
//! instead of panicking, and the finish/drop paths apply the same span and
//! handle validation as the exports themselves. On native builds (host tests),
//! [`guard`] converts an unexpected panic into `PREPARED_ABI_INTERNAL`. On
//! wasm32-unknown-unknown guests built with the default `panic = "abort"`,
//! unwinding across the FFI boundary is unavailable, so a residual guest bug
//! traps the instance: hosts must treat a trap as the failure signal for that
//! call, discard the instance, and recreate it to continue. No known input can
//! reach that state.
//!
//! # Handles and ownership
//!
//! `umf_prepared_prepare` validates caller-supplied resources against their
//! SHA-256 digests, constructs a metered engine, and prepares both the record
//! evaluator and the key-tuple encoder from one verified source document. It
//! returns an opaque `handle` (an integer >= 1; handle 0 is never valid) that
//! borrows the prepared state inside the guest. The guest owns the buffers:
//! callers keep no ownership of guest memory, and handles become invalid only
//! through `umf_prepared_drop` (or guest teardown). Handles are unique per
//! guest instance and are never reused after drop. Evaluating or encoding
//! through an unknown, zero, or dropped handle returns `INVALID_HANDLE`.
//!
//! Prepare accepts caller-supplied, digest-verified resources: the five-resource
//! object text plus its 64-hex-digit SHA-256 digest (either case), verified
//! before use. Bundled exact qualified resources may instead be compiled into
//! a downstream guest build; the resource object must carry `coreSchema`,
//! `referenceSchema`, `packageSchema`, `constraints`, and `domainPolicy` as
//! objects, and no unexpected members are accepted.
//!
//! A handle becomes visible to the host only together with its receipt: the
//! prepare implementation commits the table entry after the receipt envelope
//! has been written successfully, so a refused (`BAD_ARGUMENT`,
//! `DIGEST_MISMATCH`, engine errors) or undeliverable (`OUT_OF_SPACE`) prepare
//! never leaves an unreachable engine registered.
//!
//! A single source document may be evaluated many times; each evaluate/encode
//! call parses fresh identity/values text through the metered admission path,
//! so per-call work stays charged exactly as in the native engines.
//!
//! # Thread safety
//!
//! The handle table is internally synchronized, but the underlying `Engine`
//! and prepared evaluators are single-threaded by design (UMF contexts are not
//! `Send`). Hosts should treat one guest instance as single-threaded, which is
//! the natural model for wazero and browser runtimes.
#![deny(missing_docs)]

use sha2::{Digest as _, Sha256};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use umf_core::{
    core_key_tuple::{self, PreparedCoreKeyTuples},
    serialization::{read_json_value, write_json_value, Format},
    Capabilities, Context, Diagnostic, Engine, EngineError, PreparedCoreRecordValues, Registry,
    ResourceSet, SemanticContext, Utf16, Value,
};

/// Envelope profile reported by every response and by `umf_prepared_revisions`.
pub const PROFILE: &str = "umf.prepared-abi/1";
/// Core document format understood by this guest, reported by `umf_prepared_revisions`.
pub const SOURCE_FORMAT: &str = "0.10.0";
/// Key-tuple encoding profile produced by the prepared encoder, reported by `umf_prepared_revisions`.
pub const KEY_TUPLE_PROFILE: &str = "v1";
/// Largest accepted individual input span, in bytes. Bounds guest allocation.
pub const MAX_SPAN_BYTES: u32 = 32 * 1024 * 1024;

const STATUS_OK: i32 = 0;
const STATUS_BAD_ARGUMENT: i32 = 1;
const STATUS_DIGEST_MISMATCH: i32 = 2;
const STATUS_OUT_OF_SPACE: i32 = 3;
const STATUS_ENGINE_ERROR: i32 = 4;
const STATUS_INVALID_HANDLE: i32 = 5;

const CODE_ARGUMENT: &str = "PREPARED_ABI_ARGUMENT";
const CODE_DIGEST: &str = "PREPARED_ABI_DIGEST";
const CODE_HANDLE: &str = "PREPARED_ABI_HANDLE";
const CODE_RESOURCES: &str = "PREPARED_ABI_RESOURCES";
const CODE_INTERNAL: &str = "PREPARED_ABI_INTERNAL";

struct PreparedEntry {
    engine: Engine,
    registry: Registry,
    values: PreparedCoreRecordValues,
    keys: PreparedCoreKeyTuples,
}

static TABLE: OnceLock<Mutex<HashMap<u64, Arc<PreparedEntry>>>> = OnceLock::new();
static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

fn table() -> &'static Mutex<HashMap<u64, Arc<PreparedEntry>>> {
    TABLE.get_or_init(Default::default)
}

fn lock_table() -> std::sync::MutexGuard<'static, HashMap<u64, Arc<PreparedEntry>>> {
    table().lock().unwrap_or_else(PoisonError::into_inner)
}

/// Capability host installed by this ABI: the prepared surface carries no
/// extension tokens, so any extension validation attempt is refused by name.
struct NoExtensionHost;

impl Capabilities for NoExtensionHost {
    fn validate_extension(
        &mut self,
        _token: u64,
        _payload: &Value,
        _context: &SemanticContext,
    ) -> Result<Vec<Diagnostic>, Utf16> {
        Err(Utf16::from(
            "The prepared WASM ABI installs no extension capability host",
        ))
    }
}

fn abi_error(code: &str, message: &str) -> EngineError {
    EngineError::new(code, Utf16::default(), message)
}

/// Runs an ABI body, converting any guest panic into the named internal error
/// instead of trapping across the FFI boundary. Native hosts support unwinding;
/// wasm32-unknown-unknown release guests use `panic = "abort"`, where the
/// guard is inert and a panic traps the instance (see the module's failure-mode
/// contract). All known input paths validate explicitly and return named errors.
#[cfg(not(target_arch = "wasm32"))]
fn guard<T>(body: impl FnOnce() -> Result<T, EngineError>) -> Result<T, EngineError> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)) {
        Ok(inner) => inner,
        Err(_) => Err(abi_error(CODE_INTERNAL, "guest panicked")),
    }
}

/// wasm32-unknown-unknown builds with `panic = "abort"` cannot unwind, so the
/// guard documents the trap-as-failure contract and stays transparent.
#[cfg(target_arch = "wasm32")]
fn guard<T>(body: impl FnOnce() -> Result<T, EngineError>) -> Result<T, EngineError> {
    body()
}

/// Reads a UTF-8 span into owned text. Zero length with a null pointer reads
/// as empty; nonzero length requires a live pointer within the bound.
fn read_span(ptr: *const u8, len: u32, what: &str) -> Result<String, EngineError> {
    if len == 0 {
        return Ok(String::new());
    }
    if ptr.is_null() {
        return Err(abi_error(
            CODE_ARGUMENT,
            &format!("{what} span pointer was null"),
        ));
    }
    if len > MAX_SPAN_BYTES {
        return Err(abi_error(
            CODE_ARGUMENT,
            &format!("{what} span exceeds the {MAX_SPAN_BYTES}-byte bound"),
        ));
    }
    // SAFETY: the caller contract guarantees `len` readable bytes at `ptr`
    // inside the guest linear memory for the duration of the call.
    let slice = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    std::str::from_utf8(slice)
        .map(str::to_owned)
        .map_err(|_| abi_error(CODE_ARGUMENT, &format!("{what} span is not valid UTF-8")))
}

fn require_nonempty(text: &str, what: &str) -> Result<(), EngineError> {
    if text.is_empty() {
        return Err(abi_error(CODE_ARGUMENT, &format!("{what} span was empty")));
    }
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Verifies a caller-supplied SHA-256 digest (64 hex digits, either case)
/// against the exact bytes it claims.
fn verify_digest(bytes: &[u8], digest_ptr: *const u8, digest_len: u32) -> Result<(), EngineError> {
    let text = read_span(digest_ptr, digest_len, "digest")?;
    require_nonempty(&text, "digest")?;
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(abi_error(
            CODE_ARGUMENT,
            "digest must be exactly 64 ASCII hex digits",
        ));
    }
    if text.to_ascii_lowercase() != sha256_hex(bytes) {
        return Err(abi_error(
            CODE_DIGEST,
            "SHA-256 digest did not match the supplied bytes",
        ));
    }
    Ok(())
}

fn parse_document(text: &str, ctx: &mut Context<'_>) -> Result<Value, EngineError> {
    read_json_value(&text.encode_utf16().collect::<Vec<_>>(), Format::Json, ctx)
}

fn obj(fields: Vec<(&'static str, Value)>) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(name, value)| (Utf16::from(name), value))
            .collect(),
    )
}

fn text(value: &str) -> Value {
    Value::String(Utf16::from(value))
}

fn ok_envelope(result: Value, ctx: &mut Context<'_>) -> Result<String, EngineError> {
    let envelope = obj(vec![
        ("profile", text(PROFILE)),
        ("status", text("ok")),
        ("result", result),
    ]);
    serialize_text(&envelope, ctx)
}

/// Converts engine text lossily: unpaired surrogates become U+FFFD instead of
/// blanking the field, so named diagnostics always carry their content rather
/// than silently losing meaning.
fn text_lossy(value: &Utf16) -> String {
    String::from_utf16_lossy(value.units())
}

fn error_envelope(error: &EngineError, ctx: &mut Context<'_>) -> Result<String, EngineError> {
    let envelope = obj(vec![
        ("profile", text(PROFILE)),
        ("status", text("error")),
        ("code", text(&error.code)),
        ("path", text(&text_lossy(&error.path))),
        ("message", text(&text_lossy(&error.message))),
    ]);
    serialize_text(&envelope, ctx)
}

/// Serializes a value through the metered UMF writer and decodes it back to
/// owned UTF-8. The serializer escapes lone surrogates, so the round trip is
/// lossless for every value the engine can produce.
fn serialize_text(value: &Value, ctx: &mut Context<'_>) -> Result<String, EngineError> {
    let utf16 = write_json_value(value, Format::Json, ctx)?;
    utf16
        .to_utf8()
        .map_err(|_| abi_error(CODE_INTERNAL, "serialized envelope is not valid UTF-8"))
}

/// Writes `bytes` into the output span all-or-nothing. Returns false when the
/// bytes do not fit or no writable destination exists; the span is then left
/// untouched. Empty bytes with any capacity succeed without writing.
fn write_output(out: *mut u8, out_cap: u32, bytes: &[u8]) -> bool {
    if bytes.len() > out_cap as usize {
        return false;
    }
    if bytes.is_empty() {
        return true;
    }
    if out.is_null() {
        // A nonzero contract with no writable destination cannot accept bytes.
        return false;
    }
    // SAFETY: the caller contract guarantees `out_cap` writable bytes at
    // `out` for the duration of the call, and `bytes.len() <= out_cap`.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
    }
    true
}

fn status_for(error: &EngineError) -> i32 {
    match error.code.as_str() {
        CODE_ARGUMENT => STATUS_BAD_ARGUMENT,
        CODE_DIGEST => STATUS_DIGEST_MISMATCH,
        CODE_HANDLE => STATUS_INVALID_HANDLE,
        _ => STATUS_ENGINE_ERROR,
    }
}

/// Validates the output span: a capacity above zero requires a live pointer.
fn output_span_valid(out: *mut u8, out_cap: u32) -> bool {
    out_cap == 0 || !out.is_null()
}

/// Emits an already-computed result — or the named error envelope — into the
/// output span. Span validation applies to every branch, including errors, so
/// a null destination is never reported as a successful write.
fn emit(result: Result<String, EngineError>, out: *mut u8, out_cap: u32) -> i32 {
    if !output_span_valid(out, out_cap) {
        return STATUS_BAD_ARGUMENT;
    }
    let body = match result {
        Ok(body) => body,
        Err(error) => {
            let status = status_for(&error);
            // ABI-level refusals still carry named envelopes.
            match error_envelope(&error, &mut Context::ordinary_construction()) {
                Ok(envelope) if write_output(out, out_cap, envelope.as_bytes()) => return status,
                _ => return STATUS_OUT_OF_SPACE,
            }
        }
    };
    if write_output(out, out_cap, body.as_bytes()) {
        STATUS_OK
    } else {
        STATUS_OUT_OF_SPACE
    }
}

/// Finishes a call: writes the success envelope, or the named error envelope,
/// into the output span and maps the outcome to its status.
fn finish(result: Result<String, EngineError>, out: *mut u8, out_cap: u32) -> i32 {
    emit(result, out, out_cap)
}

fn lookup(handle: u64) -> Result<Arc<PreparedEntry>, EngineError> {
    if handle == 0 {
        return Err(abi_error(CODE_HANDLE, "handle 0 is never valid"));
    }
    lock_table()
        .get(&handle)
        .cloned()
        .ok_or_else(|| abi_error(CODE_HANDLE, "prepared handle is unknown or dropped"))
}

fn take_resource(
    fields: &mut Vec<(Utf16, Value)>,
    name: &str,
    ctx: &mut Context<'_>,
) -> Result<Value, EngineError> {
    ctx.charge_work(1, Utf16::default())?;
    let index = fields.iter().position(|(key, _)| key == &Utf16::from(name));
    let index = match index {
        Some(index) => index,
        None => {
            return Err(abi_error(
                CODE_RESOURCES,
                &format!("resources object is missing {name}"),
            ))
        }
    };
    Ok(fields.remove(index).1)
}

/// Prepares record-value evaluation and key-tuple encoding from one verified
/// source document. Returns the reserved handle number, the prepared entry, and
/// the receipt value; the caller commits the handle only after delivering the
/// receipt, so refusals and undeliverable receipts never retain the engine.
#[allow(clippy::too_many_arguments)] // One (ptr, len, digest-ptr, digest-len) pair per input plus output span.
fn prepare_impl(
    source_ptr: *const u8,
    source_len: u32,
    source_digest_ptr: *const u8,
    source_digest_len: u32,
    resources_ptr: *const u8,
    resources_len: u32,
    resources_digest_ptr: *const u8,
    resources_digest_len: u32,
    ctx: &mut Context<'_>,
) -> Result<(u64, PreparedEntry, Value), EngineError> {
    let source_text = read_span(source_ptr, source_len, "source")?;
    require_nonempty(&source_text, "source")?;
    verify_digest(source_text.as_bytes(), source_digest_ptr, source_digest_len)?;
    let resources_text = read_span(resources_ptr, resources_len, "resources")?;
    require_nonempty(&resources_text, "resources")?;
    verify_digest(
        resources_text.as_bytes(),
        resources_digest_ptr,
        resources_digest_len,
    )?;

    let source = parse_document(&source_text, ctx)?;
    let resources = parse_document(&resources_text, ctx)?;
    let Value::Object(mut fields) = resources else {
        return Err(abi_error(
            CODE_RESOURCES,
            "resources must be an object carrying coreSchema, referenceSchema, packageSchema, constraints and domainPolicy",
        ));
    };
    let core_schema = take_resource(&mut fields, "coreSchema", ctx)?;
    let reference_schema = take_resource(&mut fields, "referenceSchema", ctx)?;
    let package_schema = take_resource(&mut fields, "packageSchema", ctx)?;
    let constraints = take_resource(&mut fields, "constraints", ctx)?;
    let domain_policy = take_resource(&mut fields, "domainPolicy", ctx)?;
    if !fields.is_empty() {
        return Err(abi_error(
            CODE_RESOURCES,
            "resources object carries unexpected members",
        ));
    }

    let engine = Engine::new(
        ResourceSet::new(
            core_schema,
            reference_schema,
            package_schema,
            constraints,
            domain_policy,
        ),
        ctx,
    )?;
    let registry = engine.registry(ctx)?;
    let values = PreparedCoreRecordValues::prepare(&engine, source.clone(), ctx)?;
    let keys = core_key_tuple::prepare_core_key_tuples(
        &source,
        &engine,
        &registry,
        &mut NoExtensionHost,
        ctx,
    )?;

    // Reserve the handle number here, but commit the table entry only after
    // the receipt has been delivered (see umf_prepared_prepare): every refusal
    // above propagates before insertion, and an undeliverable receipt cannot
    // strand the engine behind a handle the host never learns.
    let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    Ok((
        handle,
        PreparedEntry {
            engine,
            registry,
            values,
            keys,
        },
        obj(vec![
            ("handle", Value::Number(handle as f64)),
            ("sourceDigest", text(&sha256_hex(source_text.as_bytes()))),
            (
                "resourcesDigest",
                text(&sha256_hex(resources_text.as_bytes())),
            ),
            ("sourceFormat", text(SOURCE_FORMAT)),
            ("keyTupleProfile", text(KEY_TUPLE_PROFILE)),
        ]),
    ))
}

/// Reports guest name/version, ABI profile, source format, and key-tuple
/// profile. Takes no inputs beyond the output span.
#[no_mangle]
pub extern "C" fn umf_prepared_revisions(out: *mut u8, out_cap: u32) -> i32 {
    let result = guard(|| {
        let mut ctx = Context::ordinary_construction();
        ok_envelope(
            obj(vec![
                ("guest", text(env!("CARGO_PKG_NAME"))),
                ("guestVersion", text(env!("CARGO_PKG_VERSION"))),
                ("profile", text(PROFILE)),
                ("sourceFormat", text(SOURCE_FORMAT)),
                ("keyTupleProfile", text(KEY_TUPLE_PROFILE)),
            ]),
            &mut ctx,
        )
    });
    finish(result, out, out_cap)
}

/// Prepares both prepared evaluators from caller-supplied, digest-verified
/// bytes. See the module documentation for span, digest, handle, and ownership
/// contracts.
///
/// # Safety
///
/// Each `(ptr, len)` input pair must point at `len` readable bytes of UTF-8
/// JSON text inside the guest linear memory for the duration of the call, and
/// `(out, out_cap)` must describe `out_cap` writable bytes. Violating these
/// contracts is undefined behavior, exactly as for any C API.
#[no_mangle]
pub unsafe extern "C" fn umf_prepared_prepare(
    source_ptr: *const u8,
    source_len: u32,
    source_digest_ptr: *const u8,
    source_digest_len: u32,
    resources_ptr: *const u8,
    resources_len: u32,
    resources_digest_ptr: *const u8,
    resources_digest_len: u32,
    out: *mut u8,
    out_cap: u32,
) -> i32 {
    let prepared = guard(move || {
        let mut ctx = Context::ordinary_construction();
        let (handle, entry, receipt) = prepare_impl(
            source_ptr,
            source_len,
            source_digest_ptr,
            source_digest_len,
            resources_ptr,
            resources_len,
            resources_digest_ptr,
            resources_digest_len,
            &mut ctx,
        )?;
        let body = ok_envelope(receipt, &mut ctx)?;
        Ok((handle, entry, body))
    });
    match prepared {
        Ok((handle, entry, body)) => {
            // Validate the destination BEFORE committing: a null or undersized
            // span must never leave the prepared engine registered behind a
            // receipt the host never received.
            if !output_span_valid(out, out_cap) {
                return STATUS_BAD_ARGUMENT;
            }
            if write_output(out, out_cap, body.as_bytes()) {
                lock_table().insert(handle, Arc::new(entry));
                STATUS_OK
            } else {
                STATUS_OUT_OF_SPACE
            }
        }
        Err(error) => finish(Err(error), out, out_cap),
    }
}

/// Evaluates one prepared record-values identity through the handle's prepared
/// evaluator. Identity and values are UTF-8 JSON text spans; the result is
/// delivered verbatim inside the OK envelope's `result` member.
///
/// # Safety
///
/// Same span contract as [`umf_prepared_prepare`].
#[no_mangle]
pub unsafe extern "C" fn umf_prepared_evaluate(
    handle: u64,
    identity_ptr: *const u8,
    identity_len: u32,
    values_ptr: *const u8,
    values_len: u32,
    out: *mut u8,
    out_cap: u32,
) -> i32 {
    let result = guard(move || {
        let mut ctx = Context::ordinary_construction();
        let entry = lookup(handle)?;
        let identity_text = read_span(identity_ptr, identity_len, "identity")?;
        require_nonempty(&identity_text, "identity")?;
        let values_text = read_span(values_ptr, values_len, "values")?;
        require_nonempty(&values_text, "values")?;
        let identity = parse_document(&identity_text, &mut ctx)?;
        let values = parse_document(&values_text, &mut ctx)?;
        let evaluated = entry
            .values
            .evaluate(&entry.engine, &identity, &values, &mut ctx)?;
        ok_envelope(evaluated, &mut ctx)
    });
    finish(result, out, out_cap)
}

/// Encodes one identity/values pair through the handle's prepared key-tuple
/// encoder. The OK envelope's `result` is the exact hex string of the v1
/// encoded key-tuple bytes, identical to the native `encode_hex` carrier.
///
/// # Safety
///
/// Same span contract as [`umf_prepared_prepare`].
#[no_mangle]
pub unsafe extern "C" fn umf_prepared_encode_key(
    handle: u64,
    identity_ptr: *const u8,
    identity_len: u32,
    values_ptr: *const u8,
    values_len: u32,
    out: *mut u8,
    out_cap: u32,
) -> i32 {
    let result = guard(move || {
        let mut ctx = Context::ordinary_construction();
        let entry = lookup(handle)?;
        let identity_text = read_span(identity_ptr, identity_len, "identity")?;
        require_nonempty(&identity_text, "identity")?;
        let values_text = read_span(values_ptr, values_len, "values")?;
        require_nonempty(&values_text, "values")?;
        let identity = parse_document(&identity_text, &mut ctx)?;
        let values = parse_document(&values_text, &mut ctx)?;
        let hex = entry.keys.encode_hex(
            &identity,
            &values,
            &entry.engine,
            &entry.registry,
            &mut NoExtensionHost,
            &mut ctx,
        )?;
        ok_envelope(hex, &mut ctx)
    });
    finish(result, out, out_cap)
}

/// Drops a prepared handle, releasing its engine and prepared state. The only
/// input is the handle integer, and every branch is total: the table lock
/// recovers from poison, removal is infallible, and handle 0 was never
/// inserted, so unknown, zero, and already-dropped handles all report
/// `INVALID_HANDLE`. The guard keeps the panic contract uniform with the other
/// exports on native builds.
#[no_mangle]
pub extern "C" fn umf_prepared_drop(handle: u64) -> i32 {
    guard(|| Ok(lock_table().remove(&handle).is_some()))
        .map(|removed| {
            if removed {
                STATUS_OK
            } else {
                STATUS_INVALID_HANDLE
            }
        })
        .unwrap_or_else(|internal| status_for(&internal))
}

#[cfg(test)]
mod tests {
    use super::*;
    use umf_core::serialization::stringify_compact;

    const CORE_SCHEMA: &str = include_str!("../../../../spec/core/schema.json");
    const REFERENCE_SCHEMA: &str =
        include_str!("../../../../spec/core/semantic-type-reference.schema.json");
    const PACKAGE_SCHEMA: &str =
        include_str!("../../../../spec/core/extension-package.schema.json");
    const CONSTRAINTS: &str =
        include_str!("../../../../spec/metamodel/generated/core-constraints.json");
    const DOMAIN_POLICY: &str =
        include_str!("../../../../spec/metamodel/generated/domain-policy.json");
    const FIXTURE_SOURCE: &str =
        include_str!("../../../../fixtures/core/record-values-current.umf.json");

    /// Invented fixture data only.
    const ITEM_IDENTITY: &str = r#"{"module":"fixture","element":"item"}"#;
    const GOOD_RECORD: &str = r#"[{"field":{"module":"fixture","element":"label"},"state":"present","value":{"string":"Cog"}}]"#;
    const BAD_IDENTITY: &str = r#"{"module":"fixture","element":"no-such-element"}"#;

    /// A small exact qualified source with one keyed record, derived from the
    /// repository's frozen key-tuple fixtures (invented data only).
    const KEY_SOURCE: &str = r#"{"umf":"0.10.0","id":"uuid-fixture","vocabularies":{},"modules":[{"id":"m","namespace":"test","elements":[{"id":"record","kind":"record","members":[{"module":"m","element":"value"}],"keys":[{"id":"id","name":"ID","fields":[{"module":"m","element":"value"}]}],"extensions":{}},{"id":"value","kind":"field","cardinality":"one","nullability":"required","scalarType":"string","extensions":{}}]}]}"#;
    const KEY_IDENTITY: &str = r#"{"module":"m","element":"record","key":"id"}"#;
    const KEY_VALUES: &str = r#"[{"string":"cog-0001"}]"#;

    fn resources_blob() -> String {
        format!(
            r#"{{"coreSchema":{CORE_SCHEMA},"referenceSchema":{REFERENCE_SCHEMA},"packageSchema":{PACKAGE_SCHEMA},"constraints":{CONSTRAINTS},"domainPolicy":{DOMAIN_POLICY}}}"#
        )
    }

    /// Serializes tests that mutate the process-wide handle table so count
    /// and leakage assertions stay deterministic under parallel execution.
    fn series_lock() -> std::sync::MutexGuard<'static, ()> {
        static SERIES: std::sync::Mutex<()> = std::sync::Mutex::new(());
        SERIES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    struct AbiOutput {
        status: i32,
        body: String,
    }

    fn call(f: impl FnOnce(*mut u8, u32) -> i32, cap: usize) -> AbiOutput {
        let mut buf = vec![0u8; cap];
        let status = f(buf.as_mut_ptr(), cap as u32);
        let trimmed = String::from_utf8_lossy(&buf)
            .trim_end_matches('\0')
            .trim_end()
            .to_string();
        AbiOutput {
            status,
            body: trimmed,
        }
    }

    fn parse_body(body: &str) -> Value {
        parse_document(body, &mut Context::ordinary()).expect("envelope parses as JSON")
    }

    fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
        match value {
            Value::Object(fields) => fields
                .iter()
                .find(|(key, _)| key == &Utf16::from(name))
                .map(|(_, value)| value),
            _ => None,
        }
    }

    fn as_text(value: &Value) -> String {
        match value {
            Value::String(utf16) => utf16.to_utf8().expect("string carrier is UTF-8"),
            other => panic!("expected string, got {other:?}"),
        }
    }

    fn parse_res(raw: &str, ctx: &mut Context<'_>) -> Value {
        parse_document(raw, ctx).expect("spec resource parses")
    }

    fn native_engine() -> (Engine, Value) {
        let mut ctx = Context::ordinary_construction();
        let engine = Engine::new(
            ResourceSet::new(
                parse_res(CORE_SCHEMA, &mut ctx),
                parse_res(REFERENCE_SCHEMA, &mut ctx),
                parse_res(PACKAGE_SCHEMA, &mut ctx),
                parse_res(CONSTRAINTS, &mut ctx),
                parse_res(DOMAIN_POLICY, &mut ctx),
            ),
            &mut ctx,
        )
        .expect("engine builds");
        let source = parse_res(FIXTURE_SOURCE, &mut ctx);
        (engine, source)
    }

    fn prepare_with(source: &str) -> (u64, Engine, Value) {
        let resources = resources_blob();
        let (engine, _native_source) = native_engine();
        let source_digest = sha256_hex(source.as_bytes());
        let resources_digest = sha256_hex(resources.as_bytes());
        let output = call(
            |out, cap| unsafe {
                umf_prepared_prepare(
                    source.as_ptr(),
                    source.len() as u32,
                    source_digest.as_ptr(),
                    source_digest.len() as u32,
                    resources.as_ptr(),
                    resources.len() as u32,
                    resources_digest.as_ptr(),
                    resources_digest.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(output.status, STATUS_OK, "{}", output.body);
        let envelope = parse_body(&output.body);
        assert_eq!(as_text(field(&envelope, "status").unwrap()), "ok");
        let receipt = field(&envelope, "result").expect("prepare receipt");
        let handle = match field(receipt, "handle").expect("handle member") {
            Value::Number(number) => *number as u64,
            other => panic!("handle must be numeric, got {other:?}"),
        };
        assert_ne!(handle, 0);
        (
            handle,
            engine,
            parse_res(source, &mut Context::ordinary_construction()),
        )
    }

    fn prepare_via_abi() -> (u64, Engine, Value) {
        prepare_with(FIXTURE_SOURCE)
    }

    fn hex_to_bytes(hex: &str) -> Vec<u8> {
        assert!(hex.len().is_multiple_of(2) && hex.bytes().all(|b| b.is_ascii_hexdigit()));
        (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).expect("hex pair"))
            .collect()
    }

    #[test]
    fn prepared_value_abi_parity() {
        let _series = series_lock();
        let (handle, engine, source) = prepare_via_abi();

        // Native prepared evaluation on the same fixture and invented record.
        let mut native_ctx = Context::ordinary_construction();
        let identity = parse_document(ITEM_IDENTITY, &mut native_ctx).expect("identity parses");
        let values = parse_document(GOOD_RECORD, &mut native_ctx).expect("values parse");
        let prepared = PreparedCoreRecordValues::prepare(&engine, source, &mut native_ctx)
            .expect("native prepare succeeds");
        let expected = prepared
            .evaluate(&engine, &identity, &values, &mut native_ctx)
            .expect("native evaluate succeeds");

        // The ABI must deliver the identical carrier through the envelope.
        let output = call(
            |out, cap| unsafe {
                umf_prepared_evaluate(
                    handle,
                    ITEM_IDENTITY.as_ptr(),
                    ITEM_IDENTITY.len() as u32,
                    GOOD_RECORD.as_ptr(),
                    GOOD_RECORD.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(output.status, STATUS_OK, "{}", output.body);
        let envelope = parse_body(&output.body);
        assert_eq!(as_text(field(&envelope, "status").unwrap()), "ok");
        let actual = field(&envelope, "result").expect("evaluated result");
        let expected_text = stringify_compact(&expected).expect("native result serializes");
        let actual_text = stringify_compact(actual).expect("ABI result serializes");
        assert_eq!(
            expected_text.to_utf8().expect("native text"),
            actual_text.to_utf8().expect("ABI text"),
            "ABI and native prepared evaluation must agree exactly"
        );

        // Named-error parity: an unknown element refuses both paths identically.
        let bad_identity =
            parse_document(BAD_IDENTITY, &mut native_ctx).expect("bad identity parses");
        let native_error = prepared
            .evaluate(&engine, &bad_identity, &values, &mut native_ctx)
            .expect_err("unknown element must refuse");
        let output = call(
            |out, cap| unsafe {
                umf_prepared_evaluate(
                    handle,
                    BAD_IDENTITY.as_ptr(),
                    BAD_IDENTITY.len() as u32,
                    GOOD_RECORD.as_ptr(),
                    GOOD_RECORD.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(output.status, STATUS_ENGINE_ERROR, "{}", output.body);
        let envelope = parse_body(&output.body);
        assert_eq!(as_text(field(&envelope, "status").unwrap()), "error");
        assert_eq!(
            as_text(field(&envelope, "code").unwrap()),
            native_error.code,
            "named code must survive the boundary"
        );
        assert_eq!(
            as_text(field(&envelope, "path").unwrap()),
            native_error.path.to_utf8().expect("native path text"),
            "named path must survive the boundary"
        );
        assert_eq!(
            as_text(field(&envelope, "message").unwrap()),
            native_error.message.to_utf8().expect("native message text"),
            "named message must survive the boundary"
        );

        assert_eq!(umf_prepared_drop(handle), STATUS_OK);
    }

    #[test]
    fn prepared_key_abi_exact_bytes() {
        let _series = series_lock();
        let (handle, engine, source) = prepare_with(KEY_SOURCE);

        // Native prepared key-tuple encoding is the reference carrier.
        let mut native_ctx = Context::ordinary_construction();
        let registry = engine.registry(&mut native_ctx).expect("registry builds");
        let identity = parse_document(KEY_IDENTITY, &mut native_ctx).expect("identity parses");
        let values = parse_document(KEY_VALUES, &mut native_ctx).expect("values parse");
        let prepared = core_key_tuple::prepare_core_key_tuples(
            &source,
            &engine,
            &registry,
            &mut NoExtensionHost,
            &mut native_ctx,
        )
        .expect("native key prepare succeeds");
        let expected_hex = match prepared
            .encode_hex(
                &identity,
                &values,
                &engine,
                &registry,
                &mut NoExtensionHost,
                &mut native_ctx,
            )
            .expect("native encode succeeds")
        {
            Value::String(utf16) => utf16.to_utf8().expect("native hex is UTF-8"),
            other => panic!("expected hex string, got {other:?}"),
        };

        let output = call(
            |out, cap| unsafe {
                umf_prepared_encode_key(
                    handle,
                    KEY_IDENTITY.as_ptr(),
                    KEY_IDENTITY.len() as u32,
                    KEY_VALUES.as_ptr(),
                    KEY_VALUES.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(output.status, STATUS_OK, "{}", output.body);
        let envelope = parse_body(&output.body);
        assert_eq!(as_text(field(&envelope, "status").unwrap()), "ok");
        let actual_hex = as_text(field(&envelope, "result").expect("encoded hex"));
        assert_eq!(
            actual_hex, expected_hex,
            "ABI key tuple must be byte-exact against the native encoder"
        );

        // Exact bytes, decoded independently, and deterministic across calls.
        let abi_bytes = hex_to_bytes(&actual_hex);
        let native_bytes = hex_to_bytes(&expected_hex);
        assert_eq!(abi_bytes, native_bytes);
        assert!(!abi_bytes.is_empty());
        let repeat = call(
            |out, cap| unsafe {
                umf_prepared_encode_key(
                    handle,
                    KEY_IDENTITY.as_ptr(),
                    KEY_IDENTITY.len() as u32,
                    KEY_VALUES.as_ptr(),
                    KEY_VALUES.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(repeat.status, STATUS_OK);
        let repeat_envelope = parse_body(&repeat.body);
        assert_eq!(
            as_text(field(&repeat_envelope, "result").unwrap()),
            actual_hex,
            "encoding must be deterministic"
        );

        assert_eq!(umf_prepared_drop(handle), STATUS_OK);
    }

    #[test]
    fn invalid_handle_is_refused() {
        let _series = series_lock();
        let (handle, _engine, _source) = prepare_via_abi();

        // Handle zero and never-issued handles are refused by name.
        let output = call(
            |out, cap| unsafe {
                umf_prepared_evaluate(
                    0,
                    ITEM_IDENTITY.as_ptr(),
                    ITEM_IDENTITY.len() as u32,
                    GOOD_RECORD.as_ptr(),
                    GOOD_RECORD.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(output.status, STATUS_INVALID_HANDLE, "{}", output.body);
        let envelope = parse_body(&output.body);
        assert_eq!(as_text(field(&envelope, "code").unwrap()), CODE_HANDLE);

        let output = call(
            |out, cap| unsafe {
                umf_prepared_evaluate(
                    u64::MAX,
                    ITEM_IDENTITY.as_ptr(),
                    ITEM_IDENTITY.len() as u32,
                    GOOD_RECORD.as_ptr(),
                    GOOD_RECORD.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(output.status, STATUS_INVALID_HANDLE);

        // A null input pointer with nonzero length is refused as a bad argument.
        let output = call(
            |out, cap| unsafe {
                umf_prepared_evaluate(
                    handle,
                    std::ptr::null(),
                    4,
                    GOOD_RECORD.as_ptr(),
                    GOOD_RECORD.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(output.status, STATUS_BAD_ARGUMENT, "{}", output.body);

        // Drop releases the handle exactly once; reuse is refused.
        assert_eq!(umf_prepared_drop(handle), STATUS_OK);
        assert_eq!(umf_prepared_drop(handle), STATUS_INVALID_HANDLE);
        let output = call(
            |out, cap| unsafe {
                umf_prepared_evaluate(
                    handle,
                    ITEM_IDENTITY.as_ptr(),
                    ITEM_IDENTITY.len() as u32,
                    GOOD_RECORD.as_ptr(),
                    GOOD_RECORD.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(output.status, STATUS_INVALID_HANDLE, "{}", output.body);
        let envelope = parse_body(&output.body);
        assert_eq!(as_text(field(&envelope, "code").unwrap()), CODE_HANDLE);

        // Encoding through a dropped handle is refused the same way.
        let output = call(
            |out, cap| unsafe {
                umf_prepared_encode_key(
                    handle,
                    ITEM_IDENTITY.as_ptr(),
                    ITEM_IDENTITY.len() as u32,
                    GOOD_RECORD.as_ptr(),
                    GOOD_RECORD.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(output.status, STATUS_INVALID_HANDLE);
    }

    #[test]
    #[allow(clippy::redundant_closure)] // extern "C" fn items do not implement Fn*.
    fn revisions_and_out_of_space_are_reported() {
        let _series = series_lock();
        let output = call(|out, cap| umf_prepared_revisions(out, cap), 1 << 16);
        assert_eq!(output.status, STATUS_OK, "{}", output.body);
        let envelope = parse_body(&output.body);
        assert_eq!(as_text(field(&envelope, "profile").unwrap()), PROFILE);
        assert_eq!(
            as_text(
                field(&envelope, "result")
                    .and_then(|r| field(r, "sourceFormat"))
                    .unwrap()
            ),
            SOURCE_FORMAT
        );

        // An undersized output span refuses all-or-nothing.
        let (handle, _engine, _source) = prepare_via_abi();
        let output = call(
            |out, cap| unsafe {
                umf_prepared_evaluate(
                    handle,
                    ITEM_IDENTITY.as_ptr(),
                    ITEM_IDENTITY.len() as u32,
                    GOOD_RECORD.as_ptr(),
                    GOOD_RECORD.len() as u32,
                    out,
                    cap,
                )
            },
            1,
        );
        assert_eq!(output.status, STATUS_OUT_OF_SPACE);
        assert_eq!(umf_prepared_drop(handle), STATUS_OK);
    }

    /// Refused or undeliverable prepares must not register the engine: the
    /// handle commits only together with a delivered receipt.
    #[test]
    fn refused_prepares_do_not_leak_handles() {
        let _series = series_lock();
        let resources = resources_blob();
        let source_digest = sha256_hex(FIXTURE_SOURCE.as_bytes());
        let resources_digest = sha256_hex(resources.as_bytes());
        let table_len = || lock_table().len();
        let baseline = table_len();

        // Undersized output: OUT_OF_SPACE, and the engine is not registered.
        let output = call(
            |out, cap| unsafe {
                umf_prepared_prepare(
                    FIXTURE_SOURCE.as_ptr(),
                    FIXTURE_SOURCE.len() as u32,
                    source_digest.as_ptr(),
                    source_digest.len() as u32,
                    resources.as_ptr(),
                    resources.len() as u32,
                    resources_digest.as_ptr(),
                    resources_digest.len() as u32,
                    out,
                    cap,
                )
            },
            8,
        );
        assert_eq!(output.status, STATUS_OUT_OF_SPACE);
        assert_eq!(
            table_len(),
            baseline,
            "OUT_OF_SPACE must not retain the handle"
        );

        // Null destination with nonzero capacity: BAD_ARGUMENT, still no leak.
        let status = unsafe {
            umf_prepared_prepare(
                FIXTURE_SOURCE.as_ptr(),
                FIXTURE_SOURCE.len() as u32,
                source_digest.as_ptr(),
                source_digest.len() as u32,
                resources.as_ptr(),
                resources.len() as u32,
                resources_digest.as_ptr(),
                resources_digest.len() as u32,
                std::ptr::null_mut(),
                1 << 20,
            )
        };
        assert_eq!(status, STATUS_BAD_ARGUMENT);
        assert_eq!(
            table_len(),
            baseline,
            "null output must not retain the handle"
        );

        // Digest mismatch refuses before any state exists.
        let wrong_digest = "0".repeat(64);
        let output = call(
            |out, cap| unsafe {
                umf_prepared_prepare(
                    FIXTURE_SOURCE.as_ptr(),
                    FIXTURE_SOURCE.len() as u32,
                    wrong_digest.as_ptr(),
                    wrong_digest.len() as u32,
                    resources.as_ptr(),
                    resources.len() as u32,
                    resources_digest.as_ptr(),
                    resources_digest.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(output.status, STATUS_DIGEST_MISMATCH);
        assert_eq!(
            table_len(),
            baseline,
            "digest refusal must not retain the handle"
        );

        // A successful prepare still registers exactly one handle.
        let good = call(
            |out, cap| unsafe {
                umf_prepared_prepare(
                    FIXTURE_SOURCE.as_ptr(),
                    FIXTURE_SOURCE.len() as u32,
                    source_digest.as_ptr(),
                    source_digest.len() as u32,
                    resources.as_ptr(),
                    resources.len() as u32,
                    resources_digest.as_ptr(),
                    resources_digest.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(good.status, STATUS_OK, "{}", good.body);
        assert_eq!(table_len(), baseline + 1);
        let good_envelope = parse_body(&good.body);
        let receipt = field(&good_envelope, "result").expect("prepare receipt");
        let handle = match field(receipt, "handle").expect("handle member") {
            Value::Number(number) => *number as u64,
            other => panic!("handle must be numeric, got {other:?}"),
        };
        assert_eq!(umf_prepared_drop(handle), STATUS_OK);
        assert_eq!(table_len(), baseline);
    }

    /// Every export enforces the same output-span rule: a null destination
    /// with nonzero capacity is BAD_ARGUMENT, on success and error alike.
    #[test]
    fn null_output_is_refused_on_every_export() {
        let _series = series_lock();
        let (handle, _engine, _source) = prepare_via_abi();

        let status = unsafe {
            umf_prepared_evaluate(
                handle,
                ITEM_IDENTITY.as_ptr(),
                ITEM_IDENTITY.len() as u32,
                GOOD_RECORD.as_ptr(),
                GOOD_RECORD.len() as u32,
                std::ptr::null_mut(),
                1 << 20,
            )
        };
        assert_eq!(status, STATUS_BAD_ARGUMENT, "null out on evaluate");

        let status = umf_prepared_revisions(std::ptr::null_mut(), 1 << 16);
        assert_eq!(status, STATUS_BAD_ARGUMENT, "null out on revisions");

        // Zero capacity cannot hold an envelope even with a null pointer.
        let status = umf_prepared_revisions(std::ptr::null_mut(), 0);
        assert_eq!(
            status, STATUS_OUT_OF_SPACE,
            "zero capacity cannot hold an envelope"
        );

        assert_eq!(umf_prepared_drop(handle), STATUS_OK);
    }

    /// One handle serves many evaluations and encodings: a second invented
    /// record and a second key tuple stay exact against the native engines.
    #[test]
    fn second_record_and_key_tuple_on_same_handle() {
        let _series = series_lock();
        const SECOND_RECORD: &str = r#"[{"field":{"module":"fixture","element":"label"},"state":"present","value":{"string":"Sprocket"}}]"#;
        const KEY_VALUES_2: &str = r#"[{"string":"cog-0002"}]"#;

        let (handle, engine, source) = prepare_via_abi();
        let mut native_ctx = Context::ordinary_construction();
        let identity = parse_document(ITEM_IDENTITY, &mut native_ctx).expect("identity parses");
        let prepared = PreparedCoreRecordValues::prepare(&engine, source, &mut native_ctx)
            .expect("native prepare succeeds");
        let second_values =
            parse_document(SECOND_RECORD, &mut native_ctx).expect("second record parses");
        let expected = prepared
            .evaluate(&engine, &identity, &second_values, &mut native_ctx)
            .expect("native second evaluation succeeds");
        let output = call(
            |out, cap| unsafe {
                umf_prepared_evaluate(
                    handle,
                    ITEM_IDENTITY.as_ptr(),
                    ITEM_IDENTITY.len() as u32,
                    SECOND_RECORD.as_ptr(),
                    SECOND_RECORD.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(output.status, STATUS_OK, "{}", output.body);
        let envelope = parse_body(&output.body);
        let actual = field(&envelope, "result")
            .expect("second evaluation result")
            .clone();
        let expected_text = stringify_compact(&expected).expect("native serializes");
        let actual_text = stringify_compact(&actual).expect("ABI serializes");
        assert_eq!(
            expected_text.to_utf8().expect("native text"),
            actual_text.to_utf8().expect("ABI text"),
            "second record must agree exactly with the native evaluator"
        );
        assert_eq!(umf_prepared_drop(handle), STATUS_OK);

        // A second, distinct key tuple encodes byte-exactly as well.
        let (key_handle, key_engine, key_source) = prepare_with(KEY_SOURCE);
        let registry = key_engine
            .registry(&mut native_ctx)
            .expect("registry builds");
        let key_identity = parse_document(KEY_IDENTITY, &mut native_ctx).expect("key identity");
        let key_values_2 = parse_document(KEY_VALUES_2, &mut native_ctx).expect("key values 2");
        let prepared_keys = core_key_tuple::prepare_core_key_tuples(
            &key_source,
            &key_engine,
            &registry,
            &mut NoExtensionHost,
            &mut native_ctx,
        )
        .expect("native key prepare succeeds");
        let expected_hex = match prepared_keys
            .encode_hex(
                &key_identity,
                &key_values_2,
                &key_engine,
                &registry,
                &mut NoExtensionHost,
                &mut native_ctx,
            )
            .expect("native key encode succeeds")
        {
            Value::String(utf16) => utf16.to_utf8().expect("native hex is UTF-8"),
            other => panic!("expected hex string, got {other:?}"),
        };
        let output = call(
            |out, cap| unsafe {
                umf_prepared_encode_key(
                    key_handle,
                    KEY_IDENTITY.as_ptr(),
                    KEY_IDENTITY.len() as u32,
                    KEY_VALUES_2.as_ptr(),
                    KEY_VALUES_2.len() as u32,
                    out,
                    cap,
                )
            },
            1 << 20,
        );
        assert_eq!(output.status, STATUS_OK, "{}", output.body);
        let actual_hex = as_text(field(&parse_body(&output.body), "result").expect("encoded hex"));
        assert_eq!(actual_hex, expected_hex, "second tuple must be byte-exact");
        assert_eq!(umf_prepared_drop(key_handle), STATUS_OK);
    }

    /// Unpaired surrogates in named diagnostics degrade lossily to U+FFFD
    /// instead of blanking the field, preserving meaning across the boundary.
    #[test]
    fn odd_surrogates_in_error_text_are_lossy_not_blank() {
        // Invented diagnostic text carrying lone surrogates.
        let odd_message = Utf16::new(vec![0x63u16, 0x6Fu16, 0x67u16, 0xD800, 0x21]);
        let odd_path = Utf16::new(vec![0x2Fu16, 0xDFFF]);
        let error = EngineError::new("TEST_ODD", odd_path, odd_message);
        let envelope = error_envelope(&error, &mut Context::ordinary_construction())
            .expect("odd diagnostics still serialize");
        let parsed = parse_body(&envelope);
        let message = as_text(field(&parsed, "message").unwrap());
        assert!(!message.trim().is_empty(), "message must not blank out");
        assert!(
            message.contains('\u{fffd}'),
            "lone surrogate must degrade to U+FFFD, got {message:?}"
        );
        let path = as_text(field(&parsed, "path").unwrap());
        assert!(
            path.contains('\u{fffd}'),
            "lone low surrogate must degrade to U+FFFD, got {path:?}"
        );
    }
}
