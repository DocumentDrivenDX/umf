---
ddx:
  id: SD-039
  type: solution-design
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: ADR-010
      kind: informed_by
    - id: ADR-006
      kind: informed_by
    - id: CONTRACT-072
      kind: references
---

# SD-039: The Go interface, a C ABI over the one dispatch

**Status:** draft, for the owner. Docs only; nothing here is built. It follows
ADR-010 (draft, UMF PR 354): pure functions over one Rust core, one interface per
language, and "Go uses cgo over the C ABI, linked as a static library" with "one
entry-point convention and one C ABI". It answers the Truss request in Truss
ADR-015 (D11, D16, D20) and its plan (`docs/helix/02-design/shared-rust-logic-plan.md`
in the Truss repository, stage 4 and "Upstream requests to UMF"): "C ABI static
libraries per platform, with Weft linked inside, for Go". Section 6 asks the owner
three questions.

## 1. What Go needs

Truss holds its Go host until this interface exists (ADR-015 D16), then moves it in
one change that deletes its wazero copies of Weft and of UMF's prepared evaluator,
its copy of the Python routines and its Python-prepared catalogs (D11). For that
change Go needs:

- every operation the Python wheel reaches, through UMF's one dispatch, with the
  same results, starting with Truss families L0 to L2 (L0 is Weft's Truss code,
  relocated into the Truss storage crate in this workspace, D20);
- Weft linked inside the same library, so a Go program links one Rust library
  (D11: two Rust static libraries in one binary can clash on symbols);
- the native-failure classifier of ADR-010 decision 4, so the Go host maps its five
  names to Go errors and classifies nothing itself (ADR-015 D2);
- static libraries for linux/amd64, linux/arm64 and darwin/arm64, pinned by
  SHA-256, never on main, with a documented cross toolchain (D11);
- the shared fixtures run through the Go interface (ADR-015 D6, V4), and V7: Go
  builds with `CGO_ENABLED=1` on each released platform and links one Rust library.

Go needs no handles, sessions, callbacks or executor. ADR-010 decision 1 forbids
them, and the Truss operations are short fixed lists of pure functions the host
calls in order (ADR-015 D2).

## 2. What exists today

| Piece | Where | Use here |
| --- | --- | --- |
| The one dispatch | `umf_core_wire::execute_request` (`crates/umf-core-wire/src/lib.rs`), which calls the private `execute_request_inner`: a request object with an `op` member (`codegen/inspectActions`, `fixtures/compare`, `model/...`), encoded in the tagged UTF-16 wire form, returning a `umf.core-wire/1` envelope. ADR-010 decision 3 names it `umf_core_wire::execute_wire`; no crate-level function has that name (each family module has its own `execute_wire`), and the shared dispatch the fixture loops call is `execute_request` | The C ABI reaches it through the split of section 3.2 and nothing else |
| The tagged wire codec in each language | `python/src/umf/_rust.py` (`_wire`, `_from_wire`, `_checked_envelope`) and `bindings/core/node/src/wire.js` | Go does not get a third copy (section 3.2) |
| JSON reading and writing in the core | `umf_core::serialization::read_json_value` (document reader) and `write_json_value` (the pretty document writer: indented, a trailing newline, the document text limit) | Not a transport. The JSON face gets its own transport codec (section 3.2) |
| The tagged transport codec | `umf-tagged-wire` (`decode`, `encode`, `transport_context`, the transport limit) | The JSON transport codec sits beside it, under the same limits |
| Fixture machinery | `fixtures/README.md`, `fixtures/compare` in `fixtures_binding.rs`, generic loops in Rust, Python and Bun | Go adds one loop (section 5) |
| Process caches | `OnceLock` statics in `umf-core-wire` and `umf-core`, and inside the cached `Engine` the `Mutex` memos of `schema.rs` (`memo`, the resource caches) | Safe for concurrent calls; they change cost, not results. Poisoned locks are taken with `into_inner` (section 3.5) |
| Release matrix | `.github/workflows/release.yml`: linux-x86_64 and linux-aarch64 in `manylinux_2_34`, macos-arm64 on `macos-15`, native runners, deployment target 11.0 | The libraries are built there; no cross toolchain inside UMF |
| A C ABI precedent | Weft's `weft-ffi` (`weft_call`, `weft_free`, `catch_unwind`, a hand-written `weft.h`) | Same shape. `weft-ffi` itself is never linked (section 4.3) |

Much of the Python wheel still calls family entry points directly (155
`#[pyfunction]`s). ADR-010's consequence "the one dispatch must reach the wheel and
the WebAssembly package" is a separate, already-counted piece of work. The C ABI
does not wait for it: it exposes exactly what the dispatch registers, and
every operation registered later reaches Go with no Go or C change.

**Measured on 2026-12-24** (darwin/arm64, Rust 1.90.0, `--release`, thin LTO, one
codegen unit, `umf-core-wire` default features, without `native-postgresql`, Truss
or Weft): a throwaway `staticlib` with one `extern "C"` function over
`execute_request` is 20.4 MB, 14.9 MB after `strip -S`, 5.1 MB gzipped. A Go 1.27
program linking it with cgo built, called the dispatch, got the envelope back
(`REQUEST`, "Request op is required") and is 14.6 MB. Slice 1 repeats the
measurement on all three platforms with the release feature set.

## 3. The C ABI

### 3.1 Symbols

The library exports three functions and nothing else. The header is
`bindings/core/go/umf.h`.

```c
#include <stddef.h>
#include <stdint.h>

/* The ABI shape version. 1 for this design. */
uint32_t umf_abi_version(void);

/* Runs one operation. `request` is `request_len` bytes of UTF-8 JSON, borrowed for
 * the call only. On return `*result` and `*result_len` hold a UTF-8 JSON envelope
 * owned by the library; release it with umf_free. Returns a UMF_STATUS_* code. */
int32_t umf_call(const uint8_t *request, size_t request_len,
                 uint8_t **result, size_t *result_len);

/* Releases a result from umf_call. Accepts NULL. */
void umf_free(uint8_t *result, size_t result_len);

#define UMF_STATUS_OK        0
#define UMF_STATUS_REFUSED   1
#define UMF_STATUS_BAD_CALL  2
#define UMF_STATUS_INTERNAL  3
```

Length-delimited buffers, not NUL-terminated strings: Go passes a `[]byte` without
a copy and the library never scans for a terminator.

### 3.2 Request and result: the JSON face of the dispatch

ADR-010 decision 3 and ADR-015 D1 say "JSON in, JSON out". The dispatch today takes
the tagged UTF-16 wire form, and each language carries its own codec for it. A Go
codec would be the third copy of a decision that must agree forever. So the C ABI
takes plain JSON, through one dispatch with two thin codecs.

**One function, two faces.** `execute_request_inner` today decodes the tagged wire
inside, keys the registry cache on raw wire member bytes when an engine is
retained, applies the tagged transport limit, and returns wire text, as some of its
branches (`codegen::execute`, `fixtures_binding::execute`) do themselves. Slice 3
splits it at the `Value` level:

```rust
fn dispatch(request: Value, registry_bytes: Option<&[u8]>, ...) -> Result<Value, EngineError>
pub fn execute_request(wire: &str, ...) -> String   // tagged decode, dispatch, tagged encode
pub fn execute_json(request: &str) -> (Status, String) // JSON decode, dispatch, JSON encode
```

`dispatch` holds every operation branch and returns a `Value`; the branches that
encode today return their `Value` instead, and the tagged face encodes once. The
registry cache keyed on raw member bytes stays on the tagged face, because only a
retained engine uses it and the JSON face never has one (`registry_bytes` is
`None`). Neither face holds an operation name. Transcoding JSON to wire and back was
rejected: it is two extra conversions per call and a second place where values could
change.

**The JSON face's fixed settings.**

- `ResourceProfile::Cooperative`, as the fixture loops and the wheel's default use.
- No host control: no work callback, no cancellation, no deadline.
- A `NoCapabilities` set that refuses every compiler-extension callback with the
  message the wheel's `NoCallbacks` uses ("No compiler extension callback is
  registered"). The core reports it under the family's capability code, which
  differs by family (`HOST_CALLBACK` in the Delta, Spark and Iceberg families,
  `ARROW_EXTENSION_CAPABILITY` in the Arrow schema family); slice 3 pins each
  family's code with a fixture. Operations that need an
  extension callback therefore refuse from Go.

**The JSON transport codec.** `umf-tagged-wire` gains a JSON reader and a compact
writer beside `decode` and `encode`, under `transport_context()` and the same
transport limits (byte length, value count, depth). It is not the document writer:
no indentation, no trailing newline, no document text limit. Duplicate keys are
refused. Numbers are binary64 in both faces and written in Rust's shortest
round-trip form; `-0` is written as `-0.0`. The request is the object the fixture
loops already send: `{"op": "...", ...input, "resources": {...}}`. The result is one
of:

```json
{"profile":"umf.core-json/1","status":"ok","result":<value>}
{"profile":"umf.core-json/1","status":"error","code":"REQUEST","path":"/source","message":"..."}
```

**Lone surrogates are refused.** Strings are UTF-16 inside the core, and a string
may hold a lone surrogate. JSON can spell one as `\uD800`, but Go's
`encoding/json` turns it into U+FFFD, so a face that passed it through would lose it
silently one step later. The JSON face refuses a lone surrogate in either direction
with `JSON_LONE_SURROGATE`, naming the path. This is the one value the tagged wire
carries and the JSON face does not, and it is a refusal, never a substitution.
`Call` returns the raw result bytes (`json.RawMessage`), so Go code that decodes them
sees exactly what the library wrote. A fixture file proves the edge cases: lone
surrogates refused, `-0`, the largest and smallest doubles, maximum depth, duplicate
keys refused.

**The end state is two faces, not one.** The tagged wire stays the transport of the
wheel and the WebAssembly package, which hand UTF-16 strings across losslessly.
`execute_json` is the C ABI's face and is not offered to the other interfaces.
UMF therefore keeps two envelope profiles, `umf.core-wire/1` and `umf.core-json/1`,
and `fixtures/compare` reads both (section 5). Retiring the tagged wire is not
proposed here.

### 3.3 Status codes and the error mapping

| Status | Meaning | `*result` holds |
| --- | --- | --- |
| `UMF_STATUS_OK` | The operation succeeded. Diagnostics an operation returns as data, such as validation findings, are part of a successful result | The `ok` envelope |
| `UMF_STATUS_REFUSED` | The operation refused: its `EngineError` | The `error` envelope with its `code`, `path` and `message` |
| `UMF_STATUS_BAD_CALL` | The call itself is wrong: a null pointer, zero length, bytes that are not UTF-8, text that is not JSON, or a request over the transport limit | The `error` envelope, code `ABI_REQUEST` |
| `UMF_STATUS_INTERNAL` | A panic was caught inside the library | The `error` envelope, code `INTERNAL` |

The status always agrees with the envelope, so a caller may branch on either. If
`result` or `result_len` is null the call returns `UMF_STATUS_BAD_CALL` and writes
nothing.

**Native failures and refusals.** The classifier of ADR-010 decision 4 is an
ordinary operation in the dispatch. The Go host passes the SQLSTATE, the constraint
name and the compiled refusal table; the result, with status `OK`, is
`{"name", "code", "message", "retryable"}`, where `name` is one of `CONFLICT`,
`DENIED`, `PRECONDITION_FAILED`, `RETRY` and `NATIVE_FAILURE`. The Go package maps
each name to one sentinel error (`ErrConflict`, `ErrDenied`,
`ErrPreconditionFailed`, `ErrRetry`, `ErrNativeFailure`) carried by a
`*NativeFailure` value, so callers use `errors.Is`. That mapping is platform idiom,
as ADR-015 D2 allows. A Go test checks the five names against the classifier's own
fixtures, so the list cannot drift. The ABI itself classifies nothing.

### 3.4 Memory

- The request buffer belongs to the caller. The library reads it during the call
  and keeps no pointer to it. Go passes the backing array of a `[]byte`, which cgo
  permits because it holds no Go pointers.
- The result buffer is allocated by the library as a boxed byte slice. The caller
  copies it (`C.GoBytes`) and returns it at once with `umf_free(result,
  result_len)`. The length is passed back so the library frees with the layout it
  allocated.
- No other allocation crosses the boundary. There is no allocator export: unlike
  WebAssembly, Go can pass native pointers.

### 3.5 Panics

Each `umf_call` runs the dispatch inside `std::panic::catch_unwind`. A caught panic
becomes `UMF_STATUS_INTERNAL`. The library is built with `panic = "unwind"` (the
workspace's release default); a build setting `panic = "abort"` fails the slice 2
test that injects a panic.

What survives a caught panic: the `OnceLock` caches are write-once, and a panic
during initialisation leaves them empty to be tried again. The cached `Engine` also
holds mutable `Mutex` memos (`schema.rs`: `memo` and the resource caches), which a
panic can poison part-way through an update. The core takes those locks with
`unwrap_or_else(|e| e.into_inner())`, so later calls proceed, and the memos hold
derived values that are recomputed or replaced, not results. The library is
therefore expected to stay usable after a caught panic; slice 2 shows it by
injecting the panic after the caches and memos are warm, then running the fixture
loop again in the same process and requiring every case to pass. If that fails, the
fallback is to drop the process cache on `INTERNAL`, not to abort.

The library installs no panic hook: a hook is process state, and the default hook's
message on standard error is the only output the library ever writes.

Not catchable, and stated in the Go README: stack overflow and allocation failure
abort the process, as they do in the wheel. The core's structural limits (depth
128, value counts) bound recursion; slice 2 runs a maximum-depth request on a
goroutine-created thread on each platform to show the cgo thread stack is enough.

### 3.6 Versioning and the handshake

- `umf_abi_version()` is the ABI shape: these three symbols, the status codes and
  the envelope profile `umf.core-json/1`. It is 1 and changes only if one of those
  changes. Adding operations never changes it.
- The Go package holds the version it was written for and checks it once, before
  the first call. A mismatch is the error `ErrABIVersion`, with both numbers. The
  Go package and the libraries ship in one module version (section 4.4), so a
  mismatch means a hand-built library, not a release.
- `core/hello` is the first operation the Go interface calls (slice 1). It returns
  the UMF release version and the profile names it serves. It proves link and call
  and gives a support claim its version.
- Operation and contract versions stay in the operations' own requests and results,
  as today. The Truss logic's contract versions (ADR-015 D9) come from the
  operation Truss requested for that purpose (its plan, "an operation that reports
  the core's contract versions"), not from the ABI.

### 3.7 Threads, re-entrancy and determinism

- `umf_call` is thread-safe and may run concurrently from any number of goroutines.
  The library starts no threads, takes no locks the caller can observe and keeps no
  per-thread state that changes a result.
- It never calls back into the caller, so it cannot be re-entered from inside a
  call.
- A call holds its OS thread until it returns and cannot be cancelled. Its work is
  bounded by the core's limits. Deadlines and cancellation belong to the host, which
  decides whether to start a call.
- The same request bytes give the same result bytes on every platform and every run
  of one release: no clock, randomness, locale, environment variable or hash-order
  iteration reaches a result. Section 5 checks this across the three platforms.

### 3.8 What the ABI does not offer

- Callbacks of any kind: the capability hooks, host control and cancellation, the
  GraphQL editor hook and semantic validators that some wheel entry points take.
  Operations that need them are not reachable from Go until they are recast as data
  in, data out (ADR-010 decision 1).
- Handles, sessions, retained engines or prepared state across calls (the
  `umf.prepared-abi/1` shape that ADR-010 retires). Each call is self-contained.
- Per-operation symbols or per-operation Go code.
- The tagged UTF-16 wire form.
- Streaming, asynchronous calls, I/O, logging, configuration or environment
  lookups, and allocator hooks.
- A dynamic library. One form, a static archive, per platform.

## 4. Crate layout, Weft inside, distribution

### 4.1 The crate

`bindings/core/c`, package `umf-core-c`, `crate-type = ["staticlib"]`, library name
`umf_core_c`. It holds the three `extern "C"` functions, the `catch_unwind`, the
buffer handling and each `// SAFETY:` comment, about 100 lines. It depends on
`umf-core-wire` and calls `execute_json`; it holds no operation names, no JSON
codec and no per-language logic. It is a workspace member but not a default
member, as the other bindings are.

Features mirror the wheel, so the two interfaces serve the same operation set:

| Feature | Effect | In release builds |
| --- | --- | --- |
| `native-postgresql` | `umf-core-wire/native-postgresql`, as the wheel's build in `python/hatch_build.py` | Yes |
| `truss` | Registers the Truss storage crate (ADR-010 decision 5, ADR-015 D3) in the dispatch, with Weft inside it | Yes, once that crate exists |

One artifact per platform. No feature variants are released, so there is no
matrix of libraries.

### 4.2 The header

Hand-written, at `bindings/core/go/umf.h`, chosen over cbindgen: three functions
frozen per ABI version do not justify a code generator and its configuration, and
Weft's `weft.h` sets the precedent. It lives in the Go module because Go is its only
consumer and a module can only ship files under its own directory. A Rust test in
`umf-core-c` reads the header and checks each prototype and status value against
the exported functions, so the two cannot drift.

### 4.3 Weft linked inside

Weft is linked as Rust library crates, not as a C library:

- The Truss storage crate depends only on Weft's four published crates,
  `weft-model`, `weft-expr`, `weft-backend` and `weft-postgresql-emit`, at exact
  versions, the same versions Weft's wheel releases. None of them depends on
  `umf-core`.
- It does not depend on `weft-core`, `weft-runtime` or `weft-postgresql`. Those are
  unpublished, depend on `umf-core` by git tag or on a branch, and would make UMF's
  release depend on a Weft build of an older UMF: the circular release ADR-015 D3
  rejects. What Truss needs from them, Weft's `truss_graph` module and the Truss
  compile/check pairs in `weft-runtime`, moves into the Truss storage crate in
  family L0 (ADR-015 D20). There is no `[patch]` section, so no Weft code is
  compiled against a `umf-core` Weft never tested.
- Guard: a CI check fails if `cargo tree -p umf-core-c --features truss
  --duplicates` lists `umf-core`, so a Weft dependency that brings a second
  `umf-core` back is caught.
- `weft-ffi` is never a dependency: its `weft_*` symbols would be a second C ABI in
  the same archive. A CI check lists the archive's exported symbols and fails on any
  that does not start with `umf_`.
- Weft's own operations reach Go only through the Truss storage crate's operations
  (question 3).

### 4.4 The Go module

UMF's Go interface is one small Go package, written once in this repository at
`bindings/core/go`. Truss imports it and writes no cgo of its own.

```text
bindings/core/go/
  go.mod                  module path: see question 2
  umf.go                  Call, Error, NativeFailure, the sentinel errors, the ABI check
  umf.h                   the header
  link_linux_amd64.go     //go:build linux && amd64 && cgo: #cgo LDFLAGS for lib/linux_amd64
  link_linux_arm64.go
  link_darwin_arm64.go
  unsupported.go          //go:build !cgo or an unlisted platform: a compile error naming the fix
  fixtures_test.go        the generic fixture loop (section 5)
  lib/<goos>_<goarch>/libumf_core_c.a   ignored on main; present only on release commits
  lib/SHA256SUMS                         release commits only
```

The public API is one function and its error types:

```go
func Call(request []byte) (json.RawMessage, error)
```

`Call` checks the ABI version once, passes the request, copies and frees the
result, decodes the envelope with `encoding/json`, and returns `result` or an
`*Error{Code, Path, Message}`. Envelope decoding is its only logic. The `#cgo
LDFLAGS` lines carry exactly the system libraries `cargo rustc -- --print
native-static-libs` reports for each target; slice 1 records them.

`unsupported.go` turns the two common mistakes into a readable compile error
rather than undefined symbols: `CGO_ENABLED=0`, and a platform with no library.

On main, `scripts/go-interface.sh` builds the library for the current platform into
the ignored `lib/` directory and runs `go vet` and `go test`. CI uses the same
script.

### 4.5 Size against the limits

| Limit | Value | Where we are |
| --- | --- | --- |
| This repository's size guard (`scripts/check-repo-size.py`) | 1 MiB per tracked file on main | Libraries are never tracked on main |
| GitHub, per file in a pushed commit | 100 MB hard | 20.4 MB measured unstripped (section 2) |
| Go module zip (proxy and `go get`) | 500 MiB zipped and 500 MiB unzipped | Three libraries, about 60 MB unstripped |

The release job fails if any library exceeds 90 MB or the module zip exceeds
400 MB, leaving headroom for the PostgreSQL parser and the Truss crate, which the
measurement did not include. Libraries ship with debug symbols stripped (`strip
-S`) after the Rust symbols are checked.

Every release commit stays reachable through its tag, and `git clone` fetches all
tags, so each release adds its libraries to every clone of the repository holding
them. At about 45 to 60 MB a release that is the deciding cost of question 2.

### 4.6 Releases in CI

The release follows `AGENTS.md`: pushing `umf-vX.Y.Z` from main qualifies, and the
finalize run of `release.yml` publishes. Nothing is published from a laptop.

1. **Qualify** (tag push). Each leg of the existing build matrix also builds
   `cargo build --release --locked -p umf-core-c --features native-postgresql,truss`,
   checks the exported symbols, strips debug symbols and uploads
   `libumf_core_c-<goos>_<goarch>.a`. Its SHA-256 goes into the release's
   `SHA256SUMS`. The smoke leg on the same platform runs `go test` in
   `bindings/core/go` against that artifact with `CGO_ENABLED=1`: `core/hello` and
   the fixture loop.
2. **Finalize** (`release.yml` dispatched with the qualified run ID). A `go-module`
   job downloads the three libraries from the qualified run and checks each against
   that run's `SHA256SUMS`. With the recommended answer to question 2 it copies
   `bindings/core/go` from the tagged commit into the distribution repository, adds
   the libraries and `lib/SHA256SUMS`, commits and tags `vX.Y.Z` (the UMF version).
   With one repository it instead makes a commit whose parent is the tagged commit,
   force-adds only `bindings/core/go/lib/` and tags `bindings/core/go/vX.Y.Z`. Either
   way it pushes only the tag, and the commit is never on main.
3. **Consumer smoke.** On each platform, a fresh module runs `go get` of that tag
   through `GOPROXY=direct`, builds with `CGO_ENABLED=1`, runs `core/hello` and
   checks the reported version. Go's checksum database then pins the module's
   contents for every consumer.

A failure in step 2 leaves no tag. Step 3 runs after the tag is pushed, and its own
`go get` through the proxy records that version in the proxy and the checksum
database for good, so a failure there cannot be undone. The fix is the next
version: it ships with a `retract` directive in `go.mod` naming the broken version
and the reason, so `go get` and `go list -m -u` skip it and warn anyone pinned to
it. Tags are never moved or deleted.

### 4.7 What `CGO_ENABLED=1` means for consumers

- A C toolchain must be installed: the Xcode command-line tools on macOS, `gcc` or
  `clang` on Linux. `go build` turns cgo off by itself when it finds no compiler or
  when cross-compiling, and `unsupported.go` then says so.
- Linux binaries link glibc dynamically and need glibc 2.34 or later at run time,
  as the wheel does (`manylinux_2_34`). Fully static binaries (`musl`,
  `-extldflags -static`) and `scratch` images are not supported at first;
  distroless-glibc images work. macOS binaries need macOS 11 or later.
- The race detector, `go test` and `go vet` work as usual.
- Linking the archive adds a second or two to a link and its size to the binary.
- **Cross-compiling** needs a C cross toolchain. The README documents
  `zig cc`, for example
  `CC="zig cc -target aarch64-linux-gnu.2.34" CGO_ENABLED=1 GOOS=linux GOARCH=arm64 go build`,
  and slice 5 tests it from linux/amd64 to linux/arm64 and from darwin/arm64 to
  linux/amd64. Building for darwin from Linux is not supported (it needs Apple's
  SDK). UMF's own libraries need no cross toolchain: each is built on its own
  native runner.

## 5. Conformance

Go cannot drift from Python and TypeScript because it runs the same files, calls the
same dispatch and asks the same core comparison for the verdict.

- **The loop.** `bindings/core/go/fixtures_test.go` is the Go generic loop
  `fixtures/README.md` describes. It reads every `*.cases.json` under `fixtures/`,
  builds `{"op": operation, ...input, "resources": {...}}` for each operation case,
  calls it through `Call`'s underlying raw call, and sends `{"op":
  "fixtures/compare", "case": case, "observed": envelope}` through the same
  interface. It asserts `pass` and prints the differences. It has no comparison of
  its own and no per-fixture tests. Database cases are skipped here as in the other
  loops; the host runs them with the one database harness.
- **The core comparison reads both envelopes.** `fixtures/compare` accepts an
  observed envelope of profile `umf.core-json/1` as well as `umf.core-wire/1`, and
  keeps doing so for as long as both faces exist (section 3.2). The comparison
  stays one function in the core; only its envelope reader has two branches.
- **New corpora come free.** The Truss storage crate's pure fixtures, the classifier
  fixtures and the JSON-face round-trip file live under `fixtures/`, so Go runs them
  without a change.
- **Byte identity across platforms.** The loop also writes the SHA-256 of every
  result envelope, in case order. The release qualification compares the three
  platforms' digest lists and fails on any difference (section 3.7).
- **Where it runs.** On every pull request, on linux/amd64 in `ci.yml` (CI is Linux
  only). On all three platforms nightly and in every release qualification.
- **Outside a checkout.** The loop finds the corpus through `UMF_FIXTURES_DIR`. A
  consumer running `go test` from the module cache has no corpus; the loop then
  skips with that reason. CI always sets it, and a CI run in which no case ran
  fails.

## 6. Questions for the owner

1. **Should the C ABI take plain JSON (a new JSON face of the dispatch in
   `umf-core-wire`) rather than the tagged UTF-16 wire form the wheel uses today?**
   Recommendation: plain JSON, as section 3.2 describes. It matches "JSON in, JSON
   out" in ADR-010 and ADR-015 and spares Go a third copy of the tagged codec. The
   cost: the `Value`-level split of the dispatch, a JSON transport codec beside the
   tagged one, lone surrogates refused on this face, and a second envelope profile
   kept for as long as the tagged wire serves the wheel and WebAssembly.
2. **Should the Go module's release commits live in this repository, or in a
   distribution-only repository that CI alone writes to?** Recommendation: a
   distribution-only repository (for example `DocumentDrivenDX/umf-go`). Every tag
   keeps 45 to 60 MB of libraries reachable, and every clone of the repository
   holding them fetches them. Source stays authored here in `bindings/core/go`; the
   finalize job copies that directory and the libraries to the distribution
   repository and tags `vX.Y.Z` there, so there is no second code base. If the owner
   prefers one repository, the design works unchanged with the module path
   `github.com/DocumentDrivenDX/umf/bindings/core/go` and tags
   `bindings/core/go/vX.Y.Z`.
3. **Should Weft's own generic operations be registered in UMF's dispatch so Go can
   call them directly?** Recommendation: no. Go reaches Weft only through the Truss
   storage crate's operations, which use Weft inside (ADR-015 D3: Weft holds no
   Truss logic, and Truss holds the operations). Registering Weft's operations
   would give UMF's dispatch a second owner of names and versions; Weft keeps its
   own interfaces for its own consumers.

## 7. Slices

Each slice is one pull request. Sonnet builds; Opus reviews every slice, and reviews
the `unsafe` code in slices 1 and 2 line by line. Sizes are agent-days.

| # | Slice | Size | Depends on |
| --- | --- | --- | --- |
| 1 | **Hello on three platforms.** The `Value`-level split of section 3.2, so `execute_request` and `execute_json` are thin codecs over one `dispatch` from the first slice, with the existing loops passing unchanged; the JSON transport codec for ordinary values; `core/hello` in the dispatch; `umf-core-c` with the three symbols; `umf.h`; the Go package with `Call` and the ABI check; `scripts/go-interface.sh`; a CI job running it on `ubuntu-24.04`, `ubuntu-24.04-arm` and `macos-15` (the two non-Linux-amd64 legs are manually dispatched and nightly, per `AGENTS.md`). Records the library sizes with the release features and the `native-static-libs` lists | M, 4 to 5 | ADR-010 merged |
| 2 | **ABI hardening.** Every status code with a test: null pointers, zero length, invalid UTF-8, non-JSON, over-limit, an injected panic (a test-only operation behind a feature that release builds refuse), raised after the caches and memos are warm and followed by a full fixture run in the same process; the header check; concurrent calls under `go test -race`; the maximum-depth request on a goroutine thread on each platform; the exported-symbol check | S, 2 | 1 |
| 3 | **The full JSON face and conformance.** The codec's edge cases (lone surrogates refused, `-0`, extreme doubles, depth, duplicate keys) with their fixture file; each family's capability refusal code pinned by a fixture; `fixtures/compare` reading `umf.core-json/1`; the Go fixture loop; byte-identity digests; the loop in `ci.yml` on linux/amd64 | M, 3 | 1 |
| 4 | **Release.** The qualify, finalize and consumer-smoke steps of section 4.6, the size budget, `lib/SHA256SUMS`, the distribution repository if question 2 says so, the README for Go consumers | M, 3 to 4 | 2, 3, question 2 |
| 5 | **Cross toolchain.** The `zig cc` recipe in the README and its two CI checks (section 4.7) | S, 1 to 2 | 4 |
| 6 | **Weft and Truss inside.** The `truss` feature, Weft's four published crates at exact versions, the single-`umf-core` check, and the release build switched to `native-postgresql,truss` once slice 4 exists | S, 2 | 1; the Truss storage crate in the dispatch (Truss family L0) |
| 7 | **Classifier in Go.** The five sentinel errors and `*NativeFailure`, tested against the classifier's fixtures | S, 1 | 3; the classifier operation (ADR-010 decision 4) |

About 16 to 19 agent-days. The Truss Go queue estimated 10 to 15 for the UMF side;
the difference is slices 6 and 7. Slices 2, 3 and 6 can run in parallel after 1, so
the Truss Go move (its G12) can be built against a locally built library before the
first release.

## 8. What this unblocks in Truss

The Truss Go queue numbers its blocked slices G10 to G16; G10 is this interface.

| Truss slice | Unblocked by | What is left on the Truss side |
| --- | --- | --- |
| G11, cgo shim | Slice 1 for a prototype, slice 4 for a release | Smaller than planned: Truss imports UMF's Go package and writes no cgo |
| G12, move Go to the shared logic | Slice 6 to build it, slice 4 to release it | Truss families L0 to L2 in the dispatch (Truss stage 3) and Truss's fixtures through the Go CLI (its G8) |
| G13, Go bulk path | Nothing here decides it | This design gives it only one place to go: bulk logic as operations in the dispatch, Go as the `COPY` driver. ADR-014 and family L5 decide whether it moves or is deleted |
| G14, cgo distribution | Slices 4 and 5 | Truss's own CI matrix with `CGO_ENABLED=1` on the three platforms |
| G15, Go examples | Slices 4 and 5, through G12 | Porting the examples |
| G16, thinness and V7 gates | Slice 2's symbol check and slice 6's single-`umf-core` check give V7 its evidence | Truss's V3 host-thinness check for the new shape |
