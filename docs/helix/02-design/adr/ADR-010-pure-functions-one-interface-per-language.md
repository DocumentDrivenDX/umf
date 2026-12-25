---
ddx:
  id: ADR-010
  type: adr
  activity: design
  status: accepted
  authoring:
    home: repo
  links:
    - id: umf.product-vision
      kind: informed_by
    - id: umf.prd
      kind: informed_by
    - id: umf.architecture
      kind: informed_by
    - id: ADR-004
      kind: informed_by
    - id: ADR-006
      kind: references
    - id: DB-001
      kind: references
    - id: CONTRACT-072
      kind: references
    - id: CONTRACT-079
      kind: references
    - id: CONTRACT-081
      kind: references
---

# ADR-010: UMF is pure functions over one Rust core, with one interface per language

**Status:** accepted; decided by the owner on 2026-12-23. It amends ADR-006,
DB-001, CONTRACT-072, CONTRACT-079 and CONTRACT-081. Open question 3 waits for the
owner and does not block acceptance. The four draft designs SD-035 (row rules), SD-911
(`tx/2`), SD-037 (read sets) and SD-038 with ADR-009 (`umf.app`) follow this record
and do not restate it.

## Problem

The four designs each restated the one-core rule, each with its own deviations list,
binding table, C ABI, driver loop, fixture runner, failure names and in-memory store,
and their recommendations disagreed. Two of them put executors and state machines in
UMF, against the PRD non-goals, NFR-50, ADR-004 and `architecture.md`. CONTRACT-081
said the opposite ("the UMF host runtime owns reviewed native program execution and
migration"), and DB-001 left that conflict open.

## Decision

1. **UMF is a data interchange and access library.** It is one Rust core of pure
   functions: data in, data out. A function has no I/O, connection, transaction,
   clock, randomness, callback, or state kept between calls. Time, ids, keys and
   secrets are inputs. The functions validate, inspect, lower, compile, encode,
   decode, and interpret results the host hands back. UMF has no executor, driver
   loop, state machine, lease loop, receipt store, outbox or durable replay.
   Execution, transactions, ordering of statements, leases, receipts and all I/O
   belong to the host. Weft lowers to statements. The host makes each decision by
   calling a UMF function. An action runs as one principal. A write that no rule
   admits for that principal, such as a team creator's first admin row, is not an
   effect of the action: the host makes it in the same caller-owned transaction
   under the audience that admits it.
2. **One binding form per language.**

   | Language | Form |
   | --- | --- |
   | Python | Native wheel (PyO3) |
   | TypeScript (Bun, Node, browsers) | WebAssembly only. The native Node addon is dropped (amends ADR-006) |
   | Go | cgo over the C ABI, linked as a static library |

   No language layer holds semantics, and no interface calls another. The cost of
   WebAssembly is first load: about 6 s against 0.4 s for the addon, measured once
   on Linux x64 (`bindings/core/README.md`). Mitigations to try are a precompiled or
   cached module and one asynchronous initialization, after which every operation is
   synchronous; none is proven yet. TypeScript loses `createPostgresqlSqlEngine`,
   which needs the native `pg_query` library. It refuses with
   `WASM_CAPABILITY_UNAVAILABLE`, as it does on Windows today; the wheel and the CLI
   keep it.
3. **One entry-point convention and one C ABI.** Every operation is a pure function
   with a name, one JSON request and one JSON result, registered once in the core's
   operation table (`umf_core_wire::execute_request` is the existing dispatch). PyO3,
   WebAssembly and the C ABI wrap that dispatch and add no per-operation code. The C
   ABI is that dispatch:

   | Rule | Shape |
   | --- | --- |
   | Data | UTF-8 JSON request in, UTF-8 JSON result out |
   | Errors | An integer status code; the result buffer holds the diagnostics with their codes |
   | Callbacks | None |
   | Panics | Caught inside the core and returned as an internal-error code; none cross the boundary |
   | Memory | The core allocates and owns the result buffer; the caller returns it through one exported free function |

4. **One of each shared mechanism.**
   - *Fixtures.* One fixture format, as data, with two case kinds. An operation case
     has an operation name, the input, and the expected result or diagnostic codes.
     A database case has statements and the expected rows or native failure. The
     comparison of observed against expected is one function in the core. Each
     interface has one generic loop of a few lines that reads the files, calls the
     operation through that interface and calls the core comparison; there are no
     per-fixture tests and no comparison in a language layer.
   - *Database gates.* One test-only database harness lives in UMF's repository and
     runs database cases against a given connection. The host's workers run the
     gates with it, with a stated corpus version, on PostgreSQL 18 and on the managed
     PostgreSQL service, and attach the log (owner decision of 2026-12-23). Promotion and selectability are gated on those runs, not on
     design approval.
   - *Native failures.* One classifier in the core turns what the host reports
     (SQLSTATE, constraint name, the compiled refusal table) into one of these
     names, with a code, a message and a `retryable` flag. This table is the one
     definition, and designs link to it.

     | Name | SQLSTATE | Retryable | Meaning |
     | --- | --- | --- | --- |
     | `CONFLICT` | 23505 (unique violation), 23503 (foreign-key violation) | No | The write conflicts with existing rows |
     | `DENIED` | 42501 (row-rule denial) | No | A row rule refused the principal |
     | `PRECONDITION_FAILED` | 23514 (check violation with a refusal code) | No | A declared precondition failed; the code and message come from the refusal table |
     | `RETRY` | 40001 (serialization failure), 40P01 (deadlock) | Yes | Not committed, and safe for the host to retry under the same key; the choice is the host's |
     | `NATIVE_FAILURE` | Any other, including a check violation without a refusal code | No | An unclassified native failure |

     When the violated constraint is declared with a refusal code, the refusal table
     supplies the code and message, for `CONFLICT` and `PRECONDITION_FAILED` alike.
     Every outcome that reports a native failure carries the classifier's output.

     The operation is `failures/classify`. It takes `{sqlstate, constraint?, refusals?}`, where `refusals`
     maps a constraint name to `{code, message}`: `code` matches `^[a-z][a-z0-9_]{0,62}$` and `message` is 1 to
     512 characters. It returns `{failure: {name, code, message, retryable, sqlstate}}`, plus `constraint` when
     the refusal table supplied the code and message. A refusal changes `CONFLICT` and `PRECONDITION_FAILED`
     only. A `DENIED` result also carries a `path` when the request gives `table` and `tableMap`. A malformed
     SQLSTATE, constraint or refusal table is an `INVALID` diagnostic at its path.
   - *Preview store.* Conformance fixtures carry their expected rows, so no
     fixture needs a store. The studio previews an app with no server, in
     WebAssembly (owner decision of 2026-12-23). For that, the `umf.app`
     interpreter's package carries one in-memory store over sample rows, data in
     and data out. SD-038 specifies and sizes it. It is never a host's store, and
     no conformance result depends on it.
5. **The `umf.app` interpreter is UMF, as its own pure Rust crate outside
   `umf-core`.** It follows rules 1 to 4. It computes and lowers: it reads the data
   the host gives it and returns values, lowered declarations and planned writes as
   data. The host executes, so the PRD non-goal that application execution belongs
   to consuming systems holds. ADR-009 decision 3 changes from "in its Rust core" to
   this crate. `architecture.md`'s "neither a general rule evaluator nor a
   transaction engine" still holds for `umf-core`. Truss storage access logic is a
   separate pure crate in this workspace, outside `umf-core`, registered in the one
   dispatch, with its contracts and pure fixtures (owner decision of 2026-12-23).
6. **Parallel code retires once its replacement has landed, in this order.**

   | # | Retires | What must land first |
   | --- | --- | --- |
   | 1 | SQLSTATE mappings in `umf_access` (`native_actions.py`, `postgres_read.py`, `unified/`, `lifecycle/`) | The core classifier |
   | 2 | Native Node addon (`umf-core-node`, `selectRuntime`, `UMF_INTERNAL_FORCE_WASM`, the addon build step in CI and `AGENTS.md`), on its own track | The WebAssembly build passes every Bun and Node suite. The measured load time, and whatever reduced it, are recorded in `bindings/core/README.md` |
   | 3 | `bindings/core/wasm-abi` (`umf.prepared-abi/1`, caller buffers and handles) | Its prepared record-value and key-tuple operations are in the one dispatch |
   | 4 | `scripts/actions-reference` | `tx/1` and `tx/2` decisions as core functions, with their fixtures passing; native cases in the database harness |
   | 5 | `umf.table-cursor/0.1`, minted in Python | The core cursor encode and decode (SD-037) |
   | 6 | The table-command outcome store in `umf_access` (`unified/table_writes.py`) | The `tx/2` receipt record and scope digest as core functions (SD-911); the host keeps the store |
   | 7 | The host's receipt, set and emit code where a UMF function replaces it | The `tx/2` functions (binding digest, horizon check, emit ids, outcome interpretation) and Weft's statement programs. The host keeps its transactions, receipt store and I/O |
   | 8 | The members of the studio's JavaScript library that `umf.app` 0.2.0 covers (in the studio's repository) | The `umf.app` interpreter passing the app corpus through the WebAssembly interface. Action steps, data steps and notify stay in the studio |
   | 9 | `umf-access-generated-executor` and its fixed-query binder | SD-040: prepared tables bound by `preparedTables/bind`, with the absence gate green (SD-040 U4d) |
   | 10 | `umf_access` raw-table execution and lifecycle execution (DB-001) | The host owns the equivalent execution, calling UMF for every plan and decision. Last: hosts run on this code today, and no studio work waits on it |

   Row 3: what `bindings/core/wasm-abi` does that the dispatch does not carry. The
   operations `model/evaluatePreparedCoreRecordValues` and
   `model/encodePreparedCoreKeyTupleHex` take the source, identity and values in one
   request and prepare per call. A Rust differential test in `wasm-abi` runs the
   generated corpus (`fixtures/key/prepared-key-tuple.cases.json`,
   `fixtures/core/prepared-record-values.cases.json`) through the ABI exports and
   through `execute_request`, and compares result, code, path and message; it is
   deleted with the crate. The ABI does these things the dispatch drops:
   - **Prepare and handles.** The ABI prepares once and reuses a handle, and it
     prepares both evaluators together, so a source either refuses is refused at prepare.
     The dispatch prepares only the evaluator its operation needs, so N records over one
     model cost N prepares. A many-rows variant is built only if the external consumer
     needs bulk.
   - **`umf_prepared_revisions`.** The source format (`0.10.0`) and key-tuple profile
     (`v1`) come from the core's own constants, not from an operation of this row.
   - **Digest checks.** The SHA-256 checks of source and resources are a transport
     check of the caller's buffers, left to the host.
   - **Caller-buffer statuses and the span cap.** The status codes, the output
     all-or-nothing rule and the 32 MiB span cap belong to the raw linear-memory
     interface; the dispatch's transport limits replace them.
   - **Envelope.** The ABI wraps results as `{profile, status, result}` and errors as
     `{status, code, path, message}`; the dispatch uses the core wire envelope.

   Before the crate is deleted, ask the external consumer for one real request to run
   through both.

## Why

- **Over executors in UMF:** NFR-50 and ADR-004 already assign connections,
  transactions and durable replay to the host. An executor per language, or one
  state machine driven from each language, is a second owner of ordering and I/O.
- **Over two TypeScript forms:** two binaries for one language double the test
  matrix and are where behaviour drifts. Windows already runs the WebAssembly form.
- **Over one ABI per design:** one dispatch means a new operation reaches every
  language without binding code.
- **Over a runner, classifier or store per design or language:** each copy is a
  comparison or a decision that must agree with the others forever.
- **Over the interpreter in `umf-core`:** keeping it in its own crate keeps the core
  an interchange library while still giving the app vocabulary one implementation.

## Consequences

- batten is the first host. It owns the database gate runs and the execution the
  four designs used to put in UMF.
- SD-911 and SD-037 have no machines, executors or leases; their decisions are
  functions and their statements come from Weft. SD-038 builds the interpreter
  crate. Each design links here for the rule, the binding forms, the C ABI, the
  fixtures and the classifier.
- Before any fixture runs, the one dispatch must reach the wheel and the
  WebAssembly package, and the comparison function and each generic loop must
  exist. About two weeks, sized nowhere else; the Go C ABI comes with the Go
  interface, which is in no slice yet.
- Bun tests stop needing the addon once it is retired; until then `AGENTS.md`'s
  build step stays.
- Order of work (owner decision of 2026-12-23): first a read-only declared
  app screen on two tracks. One track is the `where` row rule first, then
  memberships and refusal codes. The other is read sets and the interpreter's
  validate, evaluate, derive and lowering of access and page data. Then `tx/2`
  writes and the rest of the interpreter.

## Decided questions

The owner decided these on 2026-12-23.

| # | Question | Decision |
| --- | --- | --- |
| 1 | When and where does `umf_access` execution code move? | To the host, after the first read-only screen ships |
| 2 | Is the order of work above the slice order? | Yes |

## Open questions

| # | Question | Recommendation |
| --- | --- | --- |
| 3 | Is a load-time target a gate for retiring the addon? | No. Record the measured time, then retire |
