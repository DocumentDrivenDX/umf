---
ddx:
  id: ADR-010
  type: adr
  activity: design
  status: draft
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
    - id: CONTRACT-081
      kind: references
---

# ADR-010: UMF is pure functions over one Rust core, with one interface per language

**Status:** decided by the owner on 2026-12-23. It amends ADR-006, DB-001 and
CONTRACT-081 in the same change. The section "Open questions" waits for the owner.
The four draft designs SD-035 (row rules), SD-911 (`tx/2`), SD-037 (read sets) and
SD-038 with ADR-009 (`umf.app`) follow this record and stop restating it.

## Problem

The four designs each restate the one-core rule, each with its own deviations list,
binding table, C ABI, driver loop, fixture runner, failure names and in-memory store,
and their recommendations disagree. Two of them put executors and state machines in
UMF, against the PRD non-goals, NFR-50, ADR-004 and `architecture.md`. CONTRACT-081
says the opposite ("the UMF host runtime owns reviewed native program execution and
migration"), and DB-001 left that conflict open.

## Decision

1. **UMF is a data interchange and access library.** It is one Rust core of pure
   functions: data in, data out. A function has no I/O, connection, transaction,
   clock, randomness, callback, or state kept between calls. Time, ids, keys and
   secrets are inputs. The functions validate, inspect, lower, compile, encode,
   decode, and interpret results the host hands back. UMF has no executor, driver
   loop, state machine, lease loop, receipt store, outbox or durable replay.
   Execution, transactions, ordering of statements, leases, receipts and all I/O
   belong to the host (batten). Weft lowers to statements. The host makes each
   decision by calling a UMF function.
2. **One binding form per language.**

   | Language | Form |
   | --- | --- |
   | Python | Native wheel (PyO3) |
   | TypeScript (Bun, Node, browsers) | WebAssembly only. The native Node addon is dropped (amends ADR-006) |
   | Go | cgo over the C ABI, linked as a static library |

   No language layer holds semantics, and no interface calls another. The cost of
   WebAssembly is first load: about 6 s against 0.4 s for the addon, measured once
   on Linux x64 (`bindings/core/README.md`). The mitigation is a precompiled, cached
   module and one asynchronous initialization, after which every operation is
   synchronous. TypeScript loses `createPostgresqlSqlEngine`, which needs the native
   `pg_query` library. It refuses with `WASM_CAPABILITY_UNAVAILABLE`, as it does on
   Windows today; the wheel and the CLI keep it.
3. **One entry-point convention and one C ABI.** Every operation is a pure function
   with a name, one JSON request and one JSON result, registered once in the core's
   operation table (`umf_core_wire::execute_wire` is the existing dispatch). PyO3,
   WebAssembly and the C ABI wrap that dispatch and add no per-operation code. The C
   ABI is that dispatch:

   | Rule | Shape |
   | --- | --- |
   | Data | UTF-8 JSON request in, UTF-8 JSON result out |
   | Errors | An integer status code; the result buffer holds the diagnostics with their codes |
   | Callbacks | None |
   | Panics | Caught inside the core and returned as an internal-error code; none cross the boundary |
   | Memory | The core allocates and owns the result buffer; the caller returns it through one exported free function |

4. **One of each shared mechanism, in the core.**
   - *Fixtures.* One fixture format: an operation name, the input, and the expected
     result or diagnostic codes, as data. One data-driven runner: a generic loop that
     reads the files, calls the operation through the interface under test, and hands
     observed and expected to one comparison function in the core. It runs through
     every interface. No language writes per-fixture tests or its own comparison.
     Cases that need a database use the same format; the host, which owns the
     connection, runs them.
   - *Native failures.* Each native failure has one name, and one classifier in the
     core turns what the host reports (SQLSTATE, constraint name, the compiled
     refusal table) into that name, its code and its message. Every outcome that
     reports a native failure carries the classifier's output.
   - *Reference store.* One in-memory reference store, data in and data out, for
     fixtures and preview. It is never a host's store.
5. **The `umf.app` interpreter is UMF, as its own pure Rust crate outside
   `umf-core`.** It follows rules 1 to 4. It reads the data the host gives it and
   returns data the host executes. ADR-009 decision 3 changes from "in its Rust
   core" to this crate. `architecture.md`'s "neither a general rule evaluator nor a
   transaction engine" still holds for `umf-core`.
6. **Parallel code retires once its replacement has landed.**

   | Retires | What must land first |
   | --- | --- |
   | Native Node addon (`umf-core-node`, `selectRuntime`, `UMF_INTERNAL_FORCE_WASM`, the addon build step in CI and `AGENTS.md`) | The precompiled, cached WebAssembly module passes every Bun and Node suite on Linux and Apple silicon |
   | `scripts/actions-reference` | `tx/1` and `tx/2` decisions as core functions, and their fixtures passing through the one runner; native qualification in the host's harness |
   | The studio's JavaScript library (in the studio's repository) | The `umf.app` interpreter passing the app corpus through the WebAssembly interface |
   | Execution decisions and SQLSTATE mappings in `umf_access` (`native_actions.py`, `postgres_read.py`, `unified/`, `lifecycle/`) | The core classifier and the core decision functions each mapper or decision calls instead |
   | `umf_access` raw-table execution and lifecycle execution (DB-001) | The host owns the equivalent execution, calling UMF for every plan and decision |
   | The host's receipt, set and emit code where a UMF function replaces it | The `tx/2` functions (binding digest, horizon check, emit ids, outcome interpretation) and Weft's statement programs. The host keeps its transactions, receipt store and I/O |

7. **Promotion rule for draft contracts (proposed).** All 103 contracts are `status:
   draft`. A contract becomes accepted, in a reviewed PR the owner approves, when:
   - it has no open items left;
   - it agrees with every accepted ADR, this one included (a contract that gives UMF
     execution is amended first);
   - each normative rule names the fixtures that test it, and those fixtures pass in
     CI through every interface that exposes the operation. A rule without fixtures
     is marked untested and the contract says so.

   A contract whose subject UMF no longer owns becomes superseded, naming its
   successor or the host. Contracts are promoted one PR each, shipped and tested
   ones first. Documentation claims follow the contract's status.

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

- SD-911 and SD-037 drop their machines, executors and leases; their decisions
  become functions and their statements come from Weft. SD-035 is unchanged in
  kind. SD-038 builds the interpreter crate. Each design replaces its copy of the
  rule, its deviations list and its binding and Go tables with a link here, and
  drops the owner questions this record answers (the addon, the reading of the
  rule, logic in `umf_access`, the Go form).
- Bun tests stop needing the addon once it is retired; until then `AGENTS.md`'s
  build step stays.
- Hosts that use `umf_access` execution today keep it until the host-side
  replacement lands, and then move.

## Open questions

| # | Question | Recommendation |
| --- | --- | --- |
| 1 | Accept the promotion rule in decision 7? | Yes |
| 2 | Where does `umf_access` execution code go: into batten, or into one host-side table-engine repository (DB-001 option C) for every host that uses it? | Option C for code more than one host imports; batten for the rest |
| 3 | A Go binary that links separate UMF and Weft static libraries gets duplicate Rust runtime symbols. Build one static library per platform holding both? | Yes, built in UMF's release |
| 4 | Does the reference store ship in release artifacts? | Only in the `umf.app` interpreter's WebAssembly package, for preview |
| 5 | Is a load-time target a gate for retiring the addon? | No. Land the mitigation, record the measured time in `bindings/core/README.md`, then retire |
