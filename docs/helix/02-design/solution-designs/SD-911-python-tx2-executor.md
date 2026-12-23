---
ddx:
  id: SD-911
  type: solution-design
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: CONTRACT-911
      kind: informed_by
    - id: CONTRACT-912
      kind: informed_by
    - id: CONTRACT-913
      kind: informed_by
    - id: CONTRACT-914
      kind: informed_by
    - id: CONTRACT-915
      kind: informed_by
    - id: CONTRACT-916
      kind: informed_by
    - id: CONTRACT-917
      kind: informed_by
    - id: CONTRACT-073
      kind: informed_by
    - id: CONTRACT-079
      kind: informed_by
    - id: CONTRACT-081
      kind: informed_by
    - id: DB-001
      kind: informed_by
---

# SD-911: A `umf.actions.tx/2` executor for Python

**Status:** proposed, for the owner's review. Design only; nothing here is built.

A host whose backend runs only Python, with a locked set of PyPI modules, needs
to run declared actions under `umf.actions.tx/2` with the profiles in
CONTRACT-912 to CONTRACT-917. Today it cannot do so with UMF's packages. It
either runs a JavaScript worker or keeps its own Python copy of the receipt, set
and emit rules. This design puts one executor in UMF: the semantics in Rust,
the SQL from Weft, the transaction driver in `umf_access`, and a fixture runner
that ships in the wheel so a host can check its own adapter against the same
corpus.

**The rule this design follows.** UMF and Weft each have one implementation,
in Rust, and expose it through one thin interface per language. Python
consumers use the Python package, which carries native Rust binaries.
TypeScript consumers (Bun, Node, browsers) use the TypeScript package, which
carries WebAssembly binaries. Go is a required future interface under the
same rule. The owner has decided its form: cgo over a C ABI to the native Rust
core, linked as a static library, with JSON in and JSON out. WebAssembly is for
the TypeScript interface only. This design does not design the Go interface,
but it keeps everything exposable through that C ABI (section 2.10). Consumers
do not mix interfaces: Python never calls TypeScript or Node, TypeScript never
calls Python, and a Go consumer will call neither. No language layer
reimplements logic; it marshals values and drives I/O. The conformance fixtures
run through every interface, to show that each interface is faithful to the
core and to the contracts. Their expected results come from the contract text,
not from any implementation's output (section 2.8). Section 2.9 lists what in
UMF today departs from this rule, with a plan for each.

## 1. The problem, with evidence

Read at `umf-v0.10.24` (`8d71759f`) and `main` (`460c8dbfe`); the wheels were
checked at 0.10.24 with Weft 0.4.59.

| Fact | Evidence |
| --- | --- |
| The Python executor admits only `tx/1`. `ActionSource(..., "umf.actions.tx", "2")` raises `unsupported original action source profile` | `python/umf_access/src/umf_access/types.py:119` |
| The executor runs only Weft programs of profile `umf.actions.native-sql/0.1` | `python/umf_access/src/umf_access/native_actions.py:582-583` |
| That profile offers no idempotency key: "there is no durable replay record", and raw-table targets do not implement `ReplayingActionExecutor` | CONTRACT-073 obligations table, row "Idempotency key"; `protocols.py:237` |
| The `tx/2` validators and IR are public Rust in `umf-codegen` but are not bound to Python. A byte search of the 0.10.24 `umf` and `weft` extension modules finds none of `umf.actions.tx/2`, `merge_violation`, `receipt_expired`, `expect_unmet`, `issued_at`, `add_only`, `keep_last` | `crates/umf-codegen/src/actions/tx_v2.rs:226` (`check_horizon`), `:369`, `:754`, `:845`; nothing under `bindings/core/python/src` names `tx_v2` |
| The ten `fixtures/actions-tx` scenarios are executed only by an in-memory simulator inside a Rust unit test | `tx_v2.rs:1647` (`#[cfg(test)]`), `:2236` (`run_fixture_file`), `:2885` (`actions_tx_conformance_fixtures_pass`) |
| The Python test of the corpus checks schemas only; no action runs | `python/tests/test_actions_tx_v2.py` |
| Weft's PostgreSQL lowering covers keyed scalar `graph-write` effects (`create`, `update`, `delete` by key). A text search of Weft `main` finds no `where` selection, `on_limit`, `issued_at` or emit lowering | Weft `crates/weft-postgresql/src/raw_action.rs:2`, `:373-377` |
| The fixture corpus is not packaged. Only `actions-binding` vectors are referenced by Python packaging; `umf_access` ships `src/umf_access` only; `umf_access.conformance` is repository-only | `python/umf_access/pyproject.toml:34`; `python/umf_access/conformance/README.md` |
| The emit id derivation is not normative. CONTRACT-913 requires ids derived "from the invocation's caller key and effect ordinal" that "cannot collide across actions". The reference hashes the caller key and the emit ordinal only, so two actions or two principals using one key mint the same id. Its domain tags are in a downstream host's namespace, not UMF's | CONTRACT-913 lines 54-58; `tx_v2.rs:369-386` |
| The corpus README names seven scenarios; the directory has ten (`composite-row-identities`, `step-cursor-composite`, `step-cursor-integers` are unlisted). No fixture uses `lookup`, and no fixture can name a principal, so receipt scope is untested | `fixtures/actions-tx/README.md`; `spec/extensions/actions/fixture-tx-v2.schema.json` |
| CONTRACT-911 to CONTRACT-917 are `status: draft`, body "proposed". So is every other contract in the repository (103 of 103) | frontmatter |
| The roadmap leaves native execution conformance to consumers | `ROADMAP.md:30` |
| The TypeScript action surface is already a thin layer over Rust: plan, rule, selectors, manifest, authoring, registry, bulk and saga each come from a `*-rust-default.ts` module. Node uses the native addon and the browser uses WebAssembly. No `tx/2` function is bound, and no TypeScript code reads `fixtures/actions-tx` | `src/extensions/actions/`; `src/index-node-v4.ts:210`; `src/index-browser-v4.ts:67-74`, `:160` |
| One TypeScript component reimplements action execution instead of binding it: the tx/1 reference consumer, host-only qualification tooling on PostgreSQL. It is about 1,700 lines in 40 files and implements no `tx/2` | `scripts/actions-reference/`, `tests/actions-reference/` |

### Which corpora run on which binding today

| Corpus | Rust | Python wheel | TypeScript |
| --- | --- | --- | --- |
| `fixtures/actions/cases.json`, `browser.json` | Through the TypeScript bindings | No | `tests/actions/corpus.test.ts` (Node addon), `scripts/actions-browser.ts` (browser build, WebAssembly) |
| `fixtures/actions/approve.json` and the other declaration fixtures | Through both bindings | `python/tests/test_action_rule_native.py` | Rule tests through the bindings; execution through the reimplementing tx/1 reference consumer |
| `fixtures/actions-binding/vectors.json` | `crates/umf-codegen/tests/single_set.rs` | `python/tests/test_action_fixture_vectors.py` | No |
| `fixtures/actions-tx/*.json` (911 to 917) | The `#[cfg(test)]` simulator only | Schema checks only | No |

### What the downstream host does instead

The host replaced in section 5 has a Python implementation of parts of 911 to
913 beside a JavaScript worker that decides each action. Paths are in that host's
repository.

| Module | What it does | Where it departs from the contracts |
| --- | --- | --- |
| `umf_postgres/local/_receipts.py`, `_emit.py` (`admit_issued`, `capabilities`) | `issued_at` parsing, future skew, horizon, pruning under a global advisory lock, capability declaration (`external-snapshot`) | One advisory lock serializes every action and every prune |
| `prepared.py:133`, `app_worker.py:159-160`, `:248-271` | Receipt table `receipts (key text PRIMARY KEY, binding, code, result)`; the principal is folded into the binding hash | The key is global. The same key from two principals is `invocation_conflict`, where 911 scopes lookup by tenant, store, principal, module, action and key |
| `_sets.py` | `set`, `delete`, `assert` with `where`; `limit + 1` in key order with row locks; stepping | No `contains`, `is_null`, `not_null`, `exists`; single-column cursors only; no `on_unmet: "report"` |
| `_emit.py` (`message_ids`) | Outbox in the same transaction, derived ids | Ids hash operation, actor, key, `issued_at` and ordinal, so they differ from the reference for the same call. Messages are staged after all effects, so a message's rejection index is `len(effects) + ordinal`, not its recipe position |
| `_effects.py` | Applies the worker's reply (`insert`, `update`, `delete`, `set`, `assert`) | Exists only because a worker decides; no 914 to 917 |

That code has never run the `actions-tx` corpus. A reading predicts five of the
ten scenarios within its reach and five not.

The second visible gap is multi-row work. A host's `create_team` that inserts a
team and its first membership is two commits today, because each table command
under CONTRACT-079 with adapter ownership is its own transaction, and the
declarative path that would hold both inserts (`tx/2` with `insert/1`) has no
executor.

## 2. Proposal

One semantic core, two stores, one corpus.

```text
action document ──► umf-core (Rust): validate, admit, canonical binding,
                    horizon, ids, effect state machine (sans-IO)
                         │ abstract store operations
          ┌──────────────┴───────────────┐
          ▼                              ▼
  in-memory store (Rust)        Weft-lowered SQL program
  = reference adapter           (native-sql/0.2, pinned by digest)
          │                              │
          │                     umf_access PostgresTx2Executor
          │                     (psycopg driver, receipts, outbox)
          └──────────┬───────────────────┘
                     ▼
  Rust runner + embedded fixtures, through each interface (Python, TypeScript)
```

### 2.1 Semantic core in Rust

Move the simulator's semantics out of `#[cfg(test)]` into
`umf_codegen::actions::tx_v2::machine`. It is sans-IO: it owns effect order,
`where` evaluation plans, `limit + 1`, `expect` and `on_unmet`, `on_limit:
step` and cursors, `insert` conflict handling, merge rules, JSON patch,
rejection attribution (effect id and zero-based recipe index), per-effect
`results`, and the outcome shape. It does not touch a store. It asks for
abstract operations ("select at most n+1 rows of record R matching predicate P
after cursor C in key order, locked"; "update these keys"; "stage this
message") and receives rows.

Two stores answer those operations:

- **In-memory store** (`machine::memory`). The current simulator's state,
  promoted to library code. It is the reference adapter. It compiles for every
  target, so through the WebAssembly binding a browser can preview a `tx/2`
  action while authoring with the same code (browser-local execution itself is
  CONTRACT-905's scope and is not part of this design). Fixture expectations
  come from the contract text, not from this store's output.
- **SQL store**. Each abstract operation maps to a statement Weft lowered at
  catalog build. The machine names the statement by effect and phase; the
  driver supplies its parameters and rows.

This matches the existing driver protocol: `native_actions._State.execute`
already yields `("query", sql, params)`, `("rollback",)` and `("commit", ...)`
to a loop that owns the connection (`native_actions.py:652-680`). The new
executor reuses the loop, and the Rust machine becomes the producer of every
operation, including the receipt, horizon and outbox statements in 2.3 and
2.4 (lowered by Weft like the business statements). The Python layer runs the
statements it is given, returns rows and maps driver errors. It makes no
decision about outcomes.

### 2.2 Validators and IR exported to Python and TypeScript

Through `umf-core-wire`, as TD-910-03 does for workflows, and from there
through `bindings/core/python` (on `umf.CodegenEngine`) and
`bindings/core/wasm` (as a `*-rust-default.ts` module in the TypeScript SDK,
like the other action functions), export:

| Function | Purpose |
| --- | --- |
| `validate_action_tx2(document, action)` | Source, schema and profile validation for 911 to 917 effects, with stable codes |
| `admit_action_tx2(action, executor_capabilities)` | Capability admission (isolation, evaluation mode, predicate protection, profiles) |
| `canonical_binding_tx2(revision, inputs, expected_versions, issued_at, cursor)` | The binding digest compared on replay |
| `check_horizon(issued_at, store_now, horizon, retention, future_skew)` | 911 skew and expiry |
| `derive_emit_ids(scope, key, issued_at, recipe_index)` | Section 2.5 |
| `Tx2Run` | The machine: `start(...)`, `feed(rows)`, yielding operations and finally an outcome, a receipt row and outbox rows |

No interface reimplements any of these; each one marshals JSON and bytes. The
machine's JSON wire shape is versioned (`umf.actions.tx2-run/1`) and is the
same in every interface. TypeScript consumers get validation, admission, ids
and the in-memory store. The PostgreSQL executor in 2.3 is offered through the
Python interface only, because it drives a Python database connection; a
TypeScript PostgreSQL executor is not part of this design.

### 2.3 The PostgreSQL executor

`umf_access.native_actions.PostgresTx2Executor` implements
`ReplayingActionExecutor`, an async twin, and a new `lookup(action, key,
issued_at)`. It accepts `ActionSource(..., "umf.actions.tx", "2")` and Weft
programs of a new profile `umf.actions.native-sql/0.2`. The 0.1 executor and
profile are unchanged.

Per keyed invocation, in one `SERIALIZABLE` transaction on an idle connection,
as the person (row rules apply, CONTRACT-079 admission port):

1. Read the store clock (`transaction_timestamp()`), take the retention
   domain's horizon row `FOR KEY SHARE`, run `check_horizon`. Pruning takes the
   same row `FOR UPDATE`, so a prune and an admission cannot interleave, and no
   global lock is needed.
2. Read the receipt by `(scope, key)`. Equal binding: return the stored
   outcome, `replayed: true`, without running guards or effects. Different
   binding: `invocation_conflict`, receipt untouched.
3. `SAVEPOINT business`. Run the machine to completion.
4. On a recognized business rejection (declared guard, `expect_unmet`,
   `limit_exceeded`, `merge_violation`, mapped constraint codes):
   `ROLLBACK TO SAVEPOINT business`, which also drops staged outbox rows.
5. Insert the terminal receipt; commit. A unique-key race on the receipt is a
   serialization `Conflict` with no receipt, so a retry replays.
6. Indeterminate commit: the existing `pg_xact_status` reconciliation
   (`native_actions.py:681-716`), then `lookup` by key and `issued_at`.

The executor declares `evaluation: in-database` and `predicate_protection:
predicate` (serializable). Keyless calls follow 911's optional-key rule and are
allowed only for read-only actions unless the action declares keyless retry
behavior; any `emit` requires a key.

### 2.4 Receipts, horizon and outbox in the store

Installed by the table lifecycle (CONTRACT-081) in the installation's control
schema, beside the existing installation rows:

| Table | Columns | Notes |
| --- | --- | --- |
| `action_receipt` | `scope bytea`, `key text`, `issued_at timestamptz`, `binding bytea`, `outcome jsonb`, `publications jsonb`, primary key `(scope, key)` | `scope` is the SHA-256 of the canonical tuple tenant, store, principal, module, action. Rejections are receipts with `outcome.ok = false` |
| `action_receipt_horizon` | `domain text` primary key, `horizon timestamptz` | Monotonic; `GREATEST` on prune; survives clock rewind |
| `action_outbox` | `message_id text` primary key, `channel`, `payload jsonb`, `headers jsonb`, `causation_id`, `correlation_id`, `scope`, `staged_at` | Staged in the action's transaction; delivery is the host's (CONTRACT-913) |

The person role has no direct grants on these tables. Two `SECURITY DEFINER`
functions owned by the install role read and write receipts for the
session's authenticated principal only, and one stages outbox rows; the host's delivery role
reads and claims the outbox. `prune(retention_domain, older_than)` is an
operator call.

### 2.5 Normative emit ids

Amend CONTRACT-913 to fix the derivation:

```text
message_id   = "m-" + hex(SHA-256(enc("umf.actions.emit.message/1", scope, key, issued_at, recipe_index)))[0:32]
causation_id = "a-" + hex(SHA-256(enc("umf.actions.emit.cause/1",   scope, key, issued_at)))[0:32]
enc(...)     = concatenation of each part as 4-byte big-endian length + UTF-8 bytes;
               recipe_index as decimal ASCII; scope as the 32 digest bytes
```

- `scope` makes ids distinct across actions and principals, which 913 already
  requires and the reference does not do.
- `issued_at` keeps a key reused after its receipt expired from minting an id
  that a previous, possibly unpublished, message already carries. The host's
  derivation has this; the reference does not.
- `recipe_index` is the effect's position in the recipe, the same index a
  rejection reports. It replaces the emit-only ordinal.
- The tags move into UMF's namespace.

`umf-codegen` is not published (`publish = false`), and no wheel binds the
current function, so changing its output breaks no released consumer.

### 2.6 Multi-row transactions across records

Two paths, both keyed.

- **Declared.** One `tx/2` action with several effects across records is one
  transaction, by 911. `create_team` becomes an action with two `insert`
  effects (team, then membership with the caller as admin). A conflict on the
  second rolls back the first and records a rejection with `index: 1`. This
  needs stage 4 (`insert/1`).
- **Host code.** A host Python operation that composes CONTRACT-079 table
  commands under `transaction_owner="caller"` already runs in one transaction,
  but has no receipt. Add `executor.keyed(scope, key, issued_at, binding)`: a
  context manager over the same receipt tables that replays a retained
  outcome, or yields a transaction in which table commands run and records the
  host-supplied JSON outcome on exit. This lets a host drop its own receipt
  table, not only for declared actions.

### 2.7 A fixture runner that ships

- Embed `fixtures/actions-tx/*.json`, the vectors and the eight action schemas
  in the Rust core at build time, listed and returned by name
  (`tx2_fixtures()`). Every interface then has the same corpus without
  packaging files per language. The repository files stay the source.
- Put the runner in Rust (`umf_codegen::actions::tx_v2::conformance`). It owns
  step order, normalization and comparison. Like the machine, it is sans-IO:
  it yields adapter requests (`install(records, reads, initial_state,
  actions)`, `invoke(step, principal)`, `lookup(step, principal)`, `set_now`,
  `prune`, `insert_row`, `observe_state(names)`) and receives their results as
  JSON, and it ends with a report. Each interface drives that loop with
  adapters in its own language. No interface needs callbacks into its language
  or its own comparison logic.
- In the Python interface, `umf_access.conformance.actions_tx` exposes the
  runner with two adapters: `ReferenceAdapter` (the Rust in-memory store) and
  `PostgresAdapter` (the executor in 2.3, against a caller-supplied database).
  A host writes a third adapter for its own path and runs the same corpus.

The existing repository-only `umf_access.conformance` read and bulk harnesses
stay where they are; this design does not move them.

### 2.8 Conformance on every binding

The fixtures and vectors are language-neutral data and stay in
`fixtures/actions-tx/`. Each consumer runs them through its own binding:

| Runner | Interface | Adapters |
| --- | --- | --- |
| `cargo test` | Rust directly | In-memory store |
| `umf_access.conformance.actions_tx` (`pytest`) | Python package, installed from the built wheel, not the source tree | `ReferenceAdapter`, `PostgresAdapter` |
| `tests/actions-tx/corpus.test.ts` (Bun) and the browser corpus job | TypeScript package, from the built tarball, on each binary form it ships (2.9) | In-memory store through the interface |

Every runner compares results with the fixture's expectations, which are
written from the contract text. An interface that differs from Rust on the same
case has an interface bug. A case on which the contract text is silent or
ambiguous is a contract bug: the text is amended and the case is added as a
fixture before any code changes.

### 2.9 Departures from the one-core rule, and the plan for each

| Departure | Evidence | Plan |
| --- | --- | --- |
| On Linux and Apple silicon, the TypeScript package runs the core through a native Node addon, not WebAssembly; WebAssembly is used on Windows and in browsers. It is the same Rust core behind the same TypeScript interface, but not the binary form the rule names | `bindings/core/README.md` ("Node and Bun use the native addon"; "Supported computers"); `bindings/core/node/package-runtime.js`; ADR-006 | New `tx/2` functions ship in both forms, and the corpus runs on both. Whether to move Node and Bun to WebAssembly is question 8. The README records about 6 s instead of 0.4 s to import with WebAssembly on one Linux computer |
| The TypeScript tx/1 reference consumer reimplements action execution, about 1,700 lines in 40 files | `scripts/actions-reference/`, `tests/actions-reference/` | Not extended to `tx/2`. Retire it once `umf_access` passes its receipt and lookup cases, which first become portable fixtures (question 9) |
| `umf_access` carries execution decisions in Python today, for example the `tx/1` outcome mapping and receipt construction in `native_actions.py` | `python/umf_access/src/umf_access/native_actions.py` (about 1,000 lines) | Outside this design's scope, apart from the rule that the new `tx/2` executor makes no decision in Python (2.1). Listing them all and moving them into Rust would be a separate change (question 10) |
| A downstream host reimplements 911 to 913 in Python | Section 1 | Replaced by this executor (section 5) |

Nothing in this design calls from one language into another. The host's
Python calls only the Python interface. The TypeScript runner calls only the
TypeScript interface.

### 2.10 What keeps this exposable to Go

**Decision (owner):** the Go interface is cgo over a C ABI to the native Rust
core, linked as a static library, with JSON in and JSON out. WebAssembly in a
Go runtime was considered and rejected; WebAssembly serves the TypeScript
interface only.

The Go interface is not designed here. These properties let the C ABI expose
everything above without a Go reimplementation:

- **JSON in, JSON out.** Every function in 2.2 takes and returns versioned
  JSON (`umf.actions.tx2-run/1` and the existing wire shapes), never
  language objects.
- **Sans-IO loops, no callbacks.** The machine (2.1) and the runner (2.7) hand
  back the next operation and wait for its result. A Go driver loops the same
  way the Python one does. Nothing in the core calls back into the host
  language, and the core does no I/O, so the C ABI needs no callback
  registration.
- **State as an opaque handle or as serialized JSON.** A run's state can be
  held behind a handle with an explicit `close`, or serialized and resumed,
  which suits a C ABI with caller-freed buffers.
- **Corpus inside the core.** `tx2_fixtures()` (2.7) gives a Go interface the
  same fixtures and vectors with no file packaging.
- **A Go PostgreSQL executor would be a driver, not an implementation.** The
  receipt, horizon, outbox and business statements all come from the core and
  Weft (2.1), so a Go executor would run them over its own driver and pass the
  same fixtures through a Go `PostgresAdapter`.

When a Go interface exists, its runner joins the table in 2.8, and every
portable fixture in section 6 runs through it.

Risks of cgo with a static library, and the plan for each:

| Risk | Plan |
| --- | --- |
| One static library per platform (Linux x86-64 and arm64, Apple silicon at least), each matched to the Go module version | Build the libraries in the release workflow from the tagged commit, with the same platform list as the wheels. Pin each by digest in the Go module, and refuse a library whose version differs from the module's at load |
| Cross compilation: cgo needs a C toolchain for the target, and `CGO_ENABLED=0` builds cannot use the interface | Ship prebuilt libraries so consumers need only a C linker, not Rust. Document that a pure-Go build is unsupported and fails at build time with a clear message, not at run time |
| glibc and macOS deployment floors carried into every Go binary that links the library | Use the same floors as the `umf-core` wheel (glibc 2.34) and state them in the module. Static musl builds are a later option if a consumer needs them |
| The CI matrix grows by one interface on each platform | Add a Go job per platform that links the built library and runs the portable fixtures through the Go runner, as stage 2 does for Python and TypeScript, on Linux in CI (per AGENTS.md), with Apple silicon checked in the release workflow |

## 3. Alternatives rejected

| Alternative | Why not |
| --- | --- |
| Generate fixture expectations from the Rust reference's output | The expectations would then encode Rust's behavior, including its bugs (for example, the emit ids in section 1). They are written from the contract text |
| A hand-written TypeScript `tx/2` implementation beside the Rust core | Against the one-core rule. TypeScript gets the Rust core through its interface |
| A fixture runner written separately in Python and in TypeScript | Two copies of the comparison logic. The runner is in Rust, and each interface supplies adapters (2.7) |
| Keep the host's Python as the executor and specify UMF around it | It is one host's code, outside UMF's release and CI, with a global key, a global lock, no 914 to 917 and divergent ids. Every other host would write its own |
| A pure Python port of the simulator inside `umf_access` | Two implementations of one semantics (Rust reference, Python executor) that must agree forever, and the browser would need a third. The repository's direction is Rust semantics with thin bindings (ADR-006, TD-910-03) |
| Let Weft emit one SQL statement or a PL/pgSQL function per action | Rejection attribution, `on_unmet: "report"`, stepping and merge checks need per-effect control and results. A single statement cannot report them; a stored function moves semantics into SQL text that the in-memory reference cannot share |
| Make `tx/2` an extension of `native-sql/0.1` | 0.1 states there is no durable replay record. Adding receipts changes the profile's obligations, so it gets a new version |
| Ship the reference only as test code and leave native execution to consumers (the current roadmap line) | The corpus then proves nothing about any executor a host can install, which is the present situation |
| A Node or JavaScript executor | Ruled out: no Node on backends |

## 4. Compatibility and versioning

- **Additive for Python.** `tx/1`, `native-sql/0.1`, `PostgresActionExecutor`
  and their receipts are unchanged. New names: `PostgresTx2Executor`, its async
  twin, `lookup`, `keyed`, `umf_access.conformance.actions_tx`, the
  `CodegenEngine` functions in 2.2. The TypeScript SDK gains the same functions
  and the in-memory store as new exports. Both ship in a 0.10.x release on the
  shared version line, and each stage's code adds its own CHANGELOG entry.
- **Contracts.** CONTRACT-913 gains the derivation (2.5). CONTRACT-911 gains
  the receipt scope digest and names `native-sql/0.2`. CONTRACT-073 gains a
  0.2 section with the receipt obligations. The fixture schema gains an
  optional step `principal` (additive). The `tx/2` wire shapes do not change.
- **Rust.** `derive_emit_message_id` and `derive_emit_causation_id` change
  signature and output; the crate is unpublished.
- **Install.** A store that wants `tx/2` needs the three tables in 2.4. They
  are created by a lifecycle migration step; a store without them refuses
  `tx/2` at admission (`TX2_RECEIPTS_NOT_INSTALLED`), never silently runs
  without receipts.
- **Targets.** PostgreSQL 18 and Lakebase 18 only. Unity Catalog and Spark/Delta
  refuse `tx/2` at admission; they have no multi-statement savepoint isolation
  under CONTRACT-073.
- **Package placement.** DB-001 is undecided. The executor goes in
  `umf_access` beside `native_actions.py`, behind the same admission port, so
  DB-001 option B moves it with the other raw-table adapters as a packaging
  change.
- **Promotion.** 911 to 913 move from "proposed" to "qualified on PostgreSQL 18
  by `umf_access` 0.10.N" once stage 3's gate passes; 914 to 917 after stage 4.
  Frontmatter status follows whatever rule the owner sets (question 4).

## 5. Replacing the host's code

| Host module | Fate | How |
| --- | --- | --- |
| `_receipts.py` (`prune_sync`, horizon) | Replaced | `prune()` on UMF's tables; the horizon row lock replaces advisory lock `170086` |
| `_emit.py` `admit_issued`, `capabilities` | Replaced | `check_horizon` and the executor's published capabilities |
| `_emit.py` `message_ids` | Replaced | 2.5 |
| `_emit.py` outbox install and staging | Staging replaced; delivery kept | The host's publisher reads and claims `action_outbox`. Its messaging installation proof and channel requirements stay host-side |
| `_sets.py` | Replaced | Weft lowering plus the machine |
| `_effects.py`, the worker reply protocol | Removed with the worker | Actions run in the executor; no external snapshot |
| `app_worker.py` receipt and binding code | Replaced | `PostgresTx2Executor` for declared actions, `keyed` for host Python operations |

**Switching without losing a receipt.** The host's binding digests cannot be
recomputed into UMF's, so receipts are not copied. At the switch instant `T`:
UMF's horizon for the domain starts at `T`; for one retention period the host
keeps its old receipt table read-only and answers replay and lookup for any
`issued_at < T` from it, refusing fresh execution there; after one retention
period it drops the old table. A retry of a pre-switch call therefore replays,
and a pre-switch key is never executed twice.

**Acceptance for the switch** is the host's own adapter for
`umf_access.conformance.actions_tx` passing the full corpus on its database,
the same run UMF's CI does.

## 6. Conformance fixtures that would prove it

Every portable fixture and vector below runs through every interface (2.8):
Rust, the Python package and the TypeScript package, and through Go once that
interface exists (2.10). The native-only cases run on the Python PostgreSQL
executor alone, and also on a Go executor if one is built.

Existing scenarios, all required: `submit-week`, `horizon-and-binding`,
`sets-index-and-limits`, `emit-rollback`, `step-cursor-integers`,
`composite-row-identities`, `step-cursor-composite`, `insert-and-merge`,
`read-and-exists`, `json-patch`.

New portable fixtures in `fixtures/actions-tx/`:

| Fixture | Example cases |
| --- | --- |
| `receipt-scope.json` | Key `K1` invoked by principal `p1`, then by `p2` with other inputs: both commit, neither conflicts. `p2` looks up `K1` from `p1`: `not_found`, no disclosure. Same principal, same key, second action: commits independently |
| `lookup.json` | Lookup before any invoke: `not_found`, state unchanged, nothing staged. After a commit: the original outcome with `replayed: true`. After the receipt is pruned: `receipt_expired`. Lookup with a different `issued_at`: `invocation_conflict` |
| `multi-record-insert.json` | `createTeam` inserts into `teams` (`create-team`) then `members` (`add-admin`). Fresh: both rows, one receipt. New key, existing team id: `rejected`, `code: duplicate_key`, `effect: create-team`, `index: 0`, no rows changed. New team id but a seeded `members` row with the same key (`insert_row`): `rejected`, `effect: add-admin`, `index: 1`, and the new team row is rolled back. Replay of that rejection after the seeded row is deleted: still rejected, `replayed: true` |
| `emit-recipe-order.json` | Recipe `set`, `emit`, `assert`: the assert fails; `index: 2`; outbox empty. Recipe `emit`, `emit`, `set` with the set failing `expect`: `index: 2`; outbox empty. A commit stages two messages whose ids equal the vectors for indexes 0 and 1 |
| `keyless.json` | Keyless read-only `select`: committed, no receipt. Keyless action with an `emit`: refused at admission, no receipt. Keyless call with `issued_at`: invalid |
| `capability-mismatch.json` | Action requiring `predicate` protection against an executor declaring `identity`: admission refusal, no receipt, then a keyed retry against the qualified executor commits |

New vectors:

| File | Example cases |
| --- | --- |
| `fixtures/actions-tx/vectors/emit-ids.json` | `(scope of tenant t, store s, principal p1, module m, action a; key "K1"; issued_at "2026-01-15T12:00:00Z"; index 1)` → one fixed `message_id`; the same with `p2`, with `issued_at` one millisecond later, with index 0: three different ids; length-prefix cases where naive concatenation would collide (`"k1",0` and `"k",10`) |
| `fixtures/actions-tx/vectors/binding.json` | Inputs in different member order: equal digest. `42` and `42.0` as an integer input: equal. Composite cursor `{"week":"w1","id":"e2"}` in either member order: equal. Different `issued_at`: different |

Native-only cases, run by `PostgresAdapter`'s harness on PostgreSQL 18 in CI,
because a portable fixture cannot express them:

| Case | What it checks |
| --- | --- |
| `native/concurrent-same-key` | Two connections invoke `K1` at once: one commits, the other gets `Conflict` with no receipt; its retry replays |
| `native/prune-admission-race` | Prune and an admission of an expiring `issued_at` interleaved at each lock point: never execution after the receipt is gone |
| `native/indeterminate-commit` | Connection killed after `COMMIT` is sent: reconcile reports committed, and `lookup` returns the outcome |
| `native/phantom-insert` | A concurrent insert that would join an asserted set: serialization failure, not a stale commit |
| `native/person-cannot-read-receipts` | The person role cannot select `action_receipt` or another principal's receipt through the functions |

## 7. Staged plan

Sizes are estimates from reading; they include tests and docs. From stage 2
on, each gate also runs every portable fixture of that stage through the
TypeScript runner on the built SDK.

| Stage | Work | Size | Gate (CI, Linux) |
| --- | --- | --- | --- |
| 0 | Contract text: 913 derivation, 911 scope digest, 073 section 0.2 (proposed), fixture schema `principal`, README lists all scenarios. Vectors files. Rust vector test against the current functions, changed to the new derivation | 3 to 4 days | `cargo test --locked`; `python -m pytest python/tests` validates new fixtures and vectors against the schema |
| 1 | Sans-IO machine and in-memory store out of `#[cfg(test)]`; the existing test becomes a thin caller | 2 weeks | All ten existing scenarios and the six new ones pass on the in-memory store under `cargo test --locked` |
| 2 | Wire exports (2.2) through PyO3, WebAssembly and the Node addon; the Rust runner exposed through both interfaces; `umf_access.conformance.actions_tx` with `ReferenceAdapter`; fixtures and vectors embedded in the core (`tx2_fixtures()`) | 1.5 to 2 weeks | From an installed wheel (not the source tree), `ReferenceAdapter` passes the corpus in `pytest`. From the built tarball, the TypeScript interface passes the same corpus on Bun with each binary form it ships and in the browser corpus job. The wheel import check and the tarball export check find the new names |
| 3 | Weft `native-sql/0.2` lowering for `set`, `delete`, `assert`, `emit` with `where`, composite cursors and all predicates; `PostgresTx2Executor`; receipt, horizon and outbox install step; `prune`; `lookup` | 3 to 4 weeks, about half in Weft | `PostgresAdapter` passes `submit-week`, `horizon-and-binding`, `sets-index-and-limits`, `emit-rollback`, `step-cursor-integers`, `step-cursor-composite`, `composite-row-identities`, `receipt-scope`, `lookup`, `emit-recipe-order`, `keyless`, `capability-mismatch`, and all five native cases. Then 911 to 913 are promoted |
| 4 | Lowering and machine paths for `insert` (914), `select` and `read` (915), `patch` (916), merge rules (917) | 2 to 3 weeks | `insert-and-merge`, `read-and-exists`, `json-patch`, `multi-record-insert` on PostgreSQL. Then 914 to 917 are promoted |
| 5 | `executor.keyed` for host Python operations; outbox read and claim API for host delivery | 1 week | Native harness: a two-command `create_team` under `keyed` commits once and replays; a failure in the second command leaves no row and no receipt (host failure is not a business rejection unless the host maps it) |

Host work after stage 3 (not in UMF, listed for planning): its adapter for the
runner, the switch in section 5, removal of the modules there; about 1 to 2
weeks.

## 8. Not verified

- Weft's lowering was read, not run, for `tx/2` inputs; the absence of set and
  emit lowering rests on text search of Weft `main` (`619b6cf`) and the
  executor's refusal upstream of it.
- The `tx/1` executor on PostgreSQL (`native_actions_e2e.py`) was not run.
- The host's five-of-ten prediction is from reading.
- Lock behavior in 2.3 step 1 (`FOR KEY SHARE` against `FOR UPDATE` under
  `SERIALIZABLE`) is from the PostgreSQL documentation, not a test here.

## 9. Questions for the owner

1. **Should UMF own native `tx/2` execution, reversing the roadmap line that
   leaves it to consumers?** Recommendation: yes, for PostgreSQL and Lakebase.
   Without it no installable executor ever runs the corpus.
2. **Where does the executor ship while DB-001 is open?** Recommendation: in
   `umf_access` next to `native_actions.py`, written so DB-001 option B moves it
   unchanged.
3. **Emit ids: include `issued_at` and use the recipe index (2.5)?**
   Recommendation: yes to both. It costs nothing on replay, which resends
   `issued_at`, and it removes the collision after key reuse and the two
   different index spaces.
4. **What does promotion from draft mean, given that every contract is
   `status: draft`?** Recommendation: keep frontmatter `draft` repository-wide
   for now and change the body status line to "qualified on <target> by
   `umf_access` <version>", backed by the stage gate; decide a frontmatter
   status vocabulary separately.
5. **Is `keyed` (2.6, stage 5) in scope?** Recommendation: yes. Without it a
   host still needs its own receipt table for Python operations, which keeps a
   second implementation of 911 alive.
6. **Switch for existing hosts: read-only old receipts for one retention period
   (section 5), or a hard cut that answers `receipt_expired` for every
   pre-switch key?** Recommendation: the read-only period. A hard cut is
   correct under 911 but pushes reconciliation onto every caller with an
   in-flight retry.
7. **Store clock: `transaction_timestamp()` or `clock_timestamp()`?**
   Recommendation: `transaction_timestamp()`, one value per transaction, so
   admission and the receipt's time agree; the fixture runner injects the clock
   through the adapter, never through the executor's public API.
8. **Node and Bun binaries: keep the native addon, or use WebAssembly as the
   rule states?** Both run the same Rust core behind the same TypeScript
   interface. Recommendation: keep the addon for now, because the rule's
   purpose (one core, thin interfaces, no mixing) holds either way, and the
   README records a fifteenfold slower import with WebAssembly. Run the corpus
   on both forms. If the owner reads the rule as "WebAssembly only", this is a
   package-wide change under ADR-006, not part of `tx/2`.
9. **The TypeScript tx/1 reference consumer (`scripts/actions-reference/`,
   about 1,700 lines), which reimplements execution instead of binding it:
   retire it or keep it?** Recommendation: do not extend it to `tx/2`. Keep it
   as tx/1 qualification tooling until `umf_access` passes the same tx/1
   receipt and lookup cases on PostgreSQL, then retire it with its tests in one
   change. Its tests' receipt and lookup-horizon cases become portable fixtures
   first, so no coverage is lost.
10. **Does the one-core rule also cover existing Python decision logic in
    `umf_access` (for example `native_actions.py` for `tx/1`)?** This design
    assumes it does in principle, and applies it only to new `tx/2` code.
    Recommendation: inventory it in a separate change and move it into Rust
    stage by stage, like ADR-006's TypeScript retirement, without blocking this
    executor.
