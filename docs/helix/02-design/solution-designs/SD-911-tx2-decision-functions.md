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
    - id: CONTRACT-081
      kind: informed_by
    - id: CONTRACT-087
      kind: informed_by
    - id: ADR-010
      kind: informed_by
---

# SD-911: `umf.actions.tx/2` as decision functions

**Status:** proposed, for the owner's review. Design only; nothing here is built.

A host whose backend runs only Python needs to run declared `umf.actions.tx/2`
actions. This design gives it every `tx/2` decision as a pure function of the
core: data in, data out. The host keeps the transaction, the statement order,
the receipt store, the outbox, the clock and all I/O. Weft lowers each action to
an ordered statement program. UMF contains no executor, no driver loop and no
receipt store.

This design follows [ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md). That record covers pure functions, one interface
per language, the C ABI, the fixture format and runner, the native-failure
classifier, the reference store, retirements and promotion. This design adds
only what is specific to `tx/2`.

## 1. The problem, with evidence

Read at `umf-v0.10.24` (`8d71759f`) and `main` (`460c8dbfe`); the wheels were
checked at 0.10.24 with Weft 0.4.59.

| Fact | Evidence |
| --- | --- |
| `umf_access` admits only `tx/1`: `ActionSource(..., "umf.actions.tx", "2")` raises `unsupported original action source profile` | `python/umf_access/src/umf_access/types.py:119` |
| It runs only Weft programs of profile `umf.actions.native-sql/0.1`, which keeps no replay record | `native_actions.py:599`, `:810`; CONTRACT-073, row "Idempotency key" |
| The `tx/2` validators are public Rust in `umf-codegen` but are bound to no interface. The 0.10.24 extension modules contain none of `umf.actions.tx/2`, `receipt_expired`, `expect_unmet`, `issued_at` | `crates/umf-codegen/src/actions/tx_v2.rs:226`, `:754`, `:845`; nothing under `bindings/` names `tx_v2` |
| The ten `fixtures/actions-tx` scenarios are executed only by a simulator inside a Rust unit test | `tx_v2.rs:1647` (`#[cfg(test)]`), `:2236`, `:2885` |
| Weft's PostgreSQL lowering covers keyed `create`, `update` and `delete`. A text search of Weft `main` (`619b6cf`) finds no `where` selection, `assert`, `issued_at` or emit lowering | Weft `crates/weft-postgresql/src/raw_action.rs:2`, `:373-377` |
| The emit id derivation is not normative. CONTRACT-913 requires ids that "cannot collide across actions". The reference hashes only the caller key and an emit ordinal, so two actions or two principals using one key get the same id. Its domain tags are in a downstream host's namespace | CONTRACT-913 lines 54-58; `tx_v2.rs:369-386` |
| The corpus README lists seven scenarios; the directory has ten. No fixture uses `lookup` or names a principal, so receipt scope is untested. The existing scenarios were written beside the simulator, not checked against the contract text | `fixtures/actions-tx/README.md`; `fixture-tx-v2.schema.json` |
| A downstream host implements receipts, set effects and emit itself in Python. Its receipt key is global rather than scoped by principal and action, and its message ids differ from the reference's | That host's repository; detail belongs in its own design |

**The multi-row gap is narrower than it looked.** A host's `create_team` (insert
a team, then its first membership) can already run in one transaction: CONTRACT-079
table commands under `transaction_owner="caller"` share the caller's
transaction. What is missing is the declared form. No `tx/2` decision is
available as a function, and Weft has no lowering for `insert/1` with `assert`.
So the host cannot run the studio's declared action, nor get its rejection
attributed to an effect.

## 2. What UMF provides: pure functions

Each function is one core-wire operation, exposed through the Python wheel and
the TypeScript WebAssembly package, through ADR-010's single dispatch. None
reads a clock, a connection or state kept between calls.

| Function | Input | Output |
| --- | --- | --- |
| `validate_action_tx2` | document, action | diagnostics with stable codes (911 to 917 effects) |
| `admit_action_tx2` | action, the host's declared capabilities | admitted IR for Weft, or a refusal |
| `bind_invocation_tx2` | receipt scope (tenant, store, principal, module, action), revision, typed inputs, expected versions, `issued_at`, cursor | `scope_digest`, `binding_digest` |
| `check_horizon` | `issued_at`, store time, persisted horizon, retention, future skew | `ok`, `invalid` or `receipt_expired` (911) |
| `decide_receipt_tx2` | the stored receipt record or none, `binding_digest`, request kind (`invoke` or `lookup`) | `execute`, `replay(outcome)`, `invocation_conflict` or `not_found`. `lookup` never yields `execute` |
| `derive_emit_ids` | `scope_digest`, key, `issued_at`, recipe index | `message_id`, `causation_id` (section 2.2) |
| `interpret_tx2` | admitted IR, the status rows the program returned in order, and the raw native failure if one occurred (SQLSTATE, constraint name) | the outcome (committed with per-effect `results`, or rejected with code, effect id and zero-based recipe index), the receipt record to store, and the publications to stage |
| `encode_receipt_tx2`, `decode_receipt_tx2` | receipt record | bytes (`umf.actions.tx2-receipt/1`), and back |

`interpret_tx2` passes a native failure to the core classifier (ADR-010 decision 4), so a unique
violation in `insert` becomes the classifier's output (`CONFLICT` with
`constraint` and refusal `code`), never a host-side mapping. A failure that
the classifier does not recognize as a business rejection is returned as an
unrecorded error, so the host rolls back and writes no receipt (911 table of
terminal outcomes).

### 2.1 Effects: what Weft lowers and what UMF interprets

Weft lowers the admitted IR to `umf.actions.native-sql/0.2`: an ordered list of
statements, each returning one status row. The status row carries the effect's
counts and a status (`ok`, `expect_unmet`, `limit_exceeded`,
`merge_violation`), computed in SQL. The host runs the statements in order and
stops at the first status that is not `ok`. Nothing is computed between
statements in the host or in UMF.

| Effect | Weft lowers | UMF interprets from the status rows |
| --- | --- | --- |
| `insert` (914), exact key | `INSERT ... ON CONFLICT` per declared policy, returning per-row status | per-row `inserted`, `exists`, `updated`; native unique failure through the classifier |
| `assert` with `where` and `limit` (912) | one `SELECT` of at most `limit + 1` matches in key order, `FOR UPDATE`, with `expect` evaluated in SQL | `expect_unmet` or `limit_exceeded` with effect id and index |
| `set`, `delete` by exact key | as today's keyed lowering | changed counts |
| `set`, `delete` with `where`, stepping (912) | as `assert`, plus the write; `matched`, `more`, `last` | the step result and continuation cursor |
| `emit` (913) | nothing: staging is the host's | the publication records, with ids from `derive_emit_ids` |
| `select`, `read` (915), `patch` (916), merge rules (917) | lowered into SQL (`jsonb` operators, `GREATEST`, array union) | results and `merge_violation` |

The first two rows and exact-key `set` and `delete` are the smallest slice
(section 7). The rest follow it.

### 2.2 Normative emit ids

Amend CONTRACT-913 to fix the derivation:

```text
message_id   = "m-" + hex(SHA-256(enc("umf.actions.emit.message/1", scope_digest, key, issued_at, recipe_index)))[0:32]
causation_id = "a-" + hex(SHA-256(enc("umf.actions.emit.cause/1",   scope_digest, key, issued_at)))[0:32]
enc(...)     = each part as a 4-byte big-endian length followed by its bytes;
               UTF-8 for text, decimal ASCII for recipe_index, 32 raw bytes for scope_digest
```

- `scope_digest` keeps ids distinct across actions and principals, as 913
  requires.
- `issued_at` stops a key reused after its receipt expired from repeating an id
  that an earlier, possibly undelivered, message carries.
- `recipe_index` is the index a rejection reports.
- The tags move into UMF's namespace. `umf-codegen` is unpublished
  (`publish = false`), and no interface binds the current function, so the change
  breaks no released consumer.

### 2.3 The receipt scope principal

The principal in the receipt scope is the identity the store's row rules use:
the native person role under per-person roles, and the signed subject under
CONTRACT-087's shared role. Under the shared role, `current_user` is the same
for every person, so it must never be used as the principal. Using it would let
one person's replay return another person's outcome. CONTRACT-911 states this
as a host obligation, and `receipt-scope` fixtures cover both profiles.

## 3. What the host and Weft own

| Concern | Owner |
| --- | --- |
| Connection, `SERIALIZABLE` transaction, savepoint around business statements, commit | Host |
| Statement order; stopping at the first non-`ok` status | Host, running Weft's program |
| Receipt store, its locks, the persisted horizon, pruning, `lookup` I/O | Host, storing UMF's receipt records |
| Store time passed to `check_horizon` | Host |
| Outbox staging in the transaction, delivery after commit | Host |
| Indeterminate commit: reconcile by key and `issued_at` | Host |
| Deriving the principal for the receipt scope (2.3) | Host |
| `native-sql/0.2` statement programs | Weft |

The host's sequence per keyed invocation is: begin; call `bind_invocation_tx2`
and `check_horizon`; read its stored receipt; call `decide_receipt_tx2`; on
`execute`, run Weft's statements in order, then call `interpret_tx2`; write the
receipt record UMF returns and stage the publications; commit. On a rejection,
roll back to the savepoint first. Every decision in that sequence is a UMF
call.

A host that already keeps its own receipts switches without copying them,
because binding digests cannot be recomputed: for one retention period it
answers replay and lookup for `issued_at` before the switch from its old store,
read-only, and refuses fresh execution there.

## 4. Code this replaces or retires

| Code | What happens |
| --- | --- |
| The `#[cfg(test)]` simulator in `tx_v2.rs` | Its `tx/2` semantics move into the reference store (ADR-010 decision 4), the reference the fixtures run against. The test module keeps only the calls |
| The downstream host's receipt, set and emit decisions | Replaced by the functions in section 2. Its receipt table, locks, outbox and delivery stay with the host |
| `umf_access` `tx/1` execution decisions and SQLSTATE mappings (`native_actions.py:724`, `:949`) | Retired under ADR-010 decision 6. This design adds no Python decision |
| `scripts/actions-reference/` (TypeScript tx/1 execution) | Not extended to `tx/2`. Retired under ADR-010 decision 6 once its receipt and lookup cases are portable fixtures |
| The table-command outcome store in `umf_access` (`unified/outcome_values.py`, `unified/table_writes.py`; CONTRACT-081 "Durable replay binds ...") | Durable-replay machinery in UMF, retired under ADR-010 decision 6 and DB-001. This design adds no third receipt scheme, because its receipt is a record the host stores |

## 5. Alternatives rejected

| Alternative | Why not |
| --- | --- |
| An executor in `umf_access` with its own receipt, horizon and outbox tables (this PR's previous revision) | UMF owns no execution, transactions or durable replay |
| A sans-IO state machine in the core that yields statements and is fed rows | A loop in UMF. Weft's ordered program with status rows and one interpreting function give the same decisions with no state between calls |
| A keyed context manager for host Python operations that records a host-supplied outcome | A receipt writer whose outcome is decided in a language layer. A host operation that combines table commands uses a caller-owned transaction, and the declared form uses `tx/2` |
| Emitting the corpus inside production wheels and WebAssembly | Fixtures are test data. They ship in a test extra and in the repository |
| Fixture expectations taken from the reference's output | They would encode its defects, such as the emit ids. Expectations are written from the contract text |

## 6. Compatibility and versioning

- **Additive.** New core-wire operations and their wheel and WebAssembly
  exports. `tx/1`, `native-sql/0.1` and their Python code are unchanged until
  ADR-010 decision 6 retires them.
- **Contracts.** CONTRACT-911 changes its "executor" obligations into host
  obligations plus the UMF functions that decide them, and gains the receipt
  record and the principal rule (2.3). The derivation (2.2) is added to
  CONTRACT-913, and a Weft-owned `native-sql/0.2` section to CONTRACT-073. The
  fixture schema adds an optional step `principal` and a corpus `version`. The
  `tx/2` request and outcome wire shapes are unchanged.
- **Rust.** The emit id functions change their signature and output in an
  unpublished crate.
- **Targets.** PostgreSQL 18 and Lakebase. Unity Catalog and Spark/Delta refuse
  `tx/2` at admission. They have no savepoint isolation under CONTRACT-073.
- **Acceptance.** CONTRACT-911 to CONTRACT-917 are promoted under ADR-010
  decision 7. This design adds one condition for `tx/2`: the database runs in
  section 7, on PostgreSQL 18 in CI and on a real Lakebase project (a recorded
  run), pass before promotion. Each target's qualification is recorded
  separately.

## 7. Fixtures, gate and sizes for the smallest studio slice

The studio's smallest slice needs: a `where` row rule (SD-035), `tx/2` `insert`
and `assert` with receipts (this design), memberships (SD-035), refusal codes
and the classifier (SD-035), and read sets per parent (SD-037).

### Fixtures for this piece

All fixtures use ADR-010's fixture format. Each step of a scenario is one
operation call, with the reference store's state passed in and returned as
data, so the generic runner needs no `tx/2`-specific code. The ten existing
scenarios are converted to that format.

First, audit the ten existing scenarios against the contract text. Begin with
`submit-week` and `emit-rollback`, which fix message ids. Then add:

| Fixture | Example cases |
| --- | --- |
| `multi-record-insert.json` | `createTeam` inserts into `teams` (`create-team`) then `members` (`add-admin`). Fresh call: both rows. New key, existing team id: rejected with the classifier's `CONFLICT`, `constraint`, `code`, `effect: create-team`, `index: 0`, and no rows changed. New team, but a seeded member row with the same key: rejected, `effect: add-admin`, `index: 1`, and the team row rolled back. Replay after the seeded row is deleted: still rejected, `replayed: true` |
| `assert-membership.json` | `assert` that the caller holds an admin row in the team, `expect {min: 1}`: committed when present; `expect_unmet` with effect and index when absent; `limit_exceeded` when matches exceed `limit` |
| `receipt-scope.json` | Under per-person roles and under the CONTRACT-087 shared role: key `K1` from `p1`, then from `p2` with other inputs, both commit; `p2` looking up `p1`'s `K1` gets `not_found`; the same key on a second action is independent |
| `lookup.json` | Before any invoke: `not_found`, nothing executed. After commit: the outcome, `replayed: true`. After pruning: `receipt_expired`. Different `issued_at`: `invocation_conflict` |
| `keyless.json` | Keyless read-only action: no receipt record. Keyless action with an `emit`: refused at admission. Keyless call with `issued_at`: invalid |
| `vectors/emit-ids.json` | Fixed inputs give one `message_id`. Changing the principal, `issued_at` by one millisecond, or the index gives three other ids. Length-prefix cases where plain concatenation would collide (`"k1",0` and `"k",10`) |
| `vectors/binding.json` | Member order of inputs does not change the digest. `42` and `42.0` as an integer input are equal. A composite cursor in either member order is equal. A different `issued_at` differs |

Host-store cases are data too: two sessions, ordered steps and an expected
outcome per session. Examples are the same key from two sessions at once, a
prune racing an admission at each lock point, and a lost response after
`COMMIT`. UMF publishes them; the host's harness runs them against its own
store, because the store and its locks are the host's.

### Gate before acceptance

| Run | Where | Passes when |
| --- | --- | --- |
| The pure functions against all portable fixtures and vectors, through ADR-010's runner and comparison | Rust, the wheel and the WebAssembly package, in CI | Every case matches |
| Weft's programs for the slice's effects, run by a host harness on a real database, with the host-store cases | PostgreSQL 18 in CI | Every case matches; no execution after a receipt is pruned |
| The same | A real Lakebase project, recorded run (CI cannot reach it): `SERIALIZABLE`, savepoints, the definer-function role model, `pg_xact_status`, store time | Every case matches, with the run's log attached to the qualification |

### Sizes (estimates from reading)

| # | Work | Owner | Size |
| --- | --- | --- | --- |
| 1 | `where` row rule | UMF (SD-035) | about 1 week |
| 2 | This design, stage 0: contract text (911 receipt record and principal, 913 ids, 073 `native-sql/0.2` section), fixture schema, the fixture audit, new fixtures and vectors | UMF | 3 to 4 days |
| 3 | This design, stage 1: the functions in section 2 for exact-key effects, `insert` and `assert`, exported to the wheel and WebAssembly, and their semantics in the reference store for the fixtures | UMF | 2 to 2.5 weeks |
| 4 | `native-sql/0.2` programs for exact-key effects, `insert` and `assert` | Weft | 1 to 1.5 weeks |
| 5 | PostgreSQL 18 and Lakebase gate runs | Host harness, UMF records | 3 to 5 days |
| 6 | The host calls 3 and 4 from its existing transaction and receipt code, with the receipt principal of 2.3 | Host | 1 to 2 weeks |
| 7 | Memberships, fresh installs | UMF (SD-035) | 2 to 3 weeks |
| 8 | Refusal codes and the classifier | UMF (SD-035) | 1 to 1.5 weeks |
| 9 | Read sets per parent | UMF, Weft, host (SD-037) | 4 to 5 weeks, plus 3 to 5 days in the host |

Rows 2 to 6 are this design's part: about 4 to 5 weeks in UMF and Weft and 1
to 2 weeks in the host. The rest of `tx/2` (set stepping, `emit`, `read`,
`patch`, merge) is outside the slice. It is about 4 to 6 more weeks, also
unverified.

## 8. Not verified

- Weft's lowering was read, not run, against `tx/2` inputs.
- Whether every `expect` and merge check can be computed in one statement's
  status row, with nothing computed between statements, has not been tried for
  `patch` and merge.
- Lakebase behaviour for `SERIALIZABLE`, savepoints, definer functions and
  `pg_xact_status`. This is the gate in section 7.
- The downstream host's code against the corpus. Its five-of-ten prediction
  comes from reading.

## 9. Questions for the owner

1. **Emit ids: scope digest, `issued_at` and recipe index (2.2)?**
   Recommendation: yes. Replays resend `issued_at`, so it costs nothing, and it
   removes the collisions.
2. **Receipt principal (2.3): the identity the row rules use, under both
   identity profiles, as a host obligation stated in CONTRACT-911?**
   Recommendation: yes.
3. **Should `patch` and merge rules be lowered entirely into SQL by Weft, or
   should UMF export a function used between statements?** Recommendation:
   SQL. A function between statements would bring back a loop.
4. **Switch rule for hosts with existing receipts: a read-only period of one
   retention window (section 3), or a hard cut that answers `receipt_expired`?**
   Recommendation: the read-only period.
