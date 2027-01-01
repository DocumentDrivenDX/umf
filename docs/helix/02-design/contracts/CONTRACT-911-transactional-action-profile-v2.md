---
ddx:
  id: CONTRACT-911
  type: contract
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: CONTRACT-900
      kind: references
    - id: CONTRACT-901
      kind: references
    - id: CONTRACT-907
      kind: references
    - id: CONTRACT-912
      kind: references
    - id: CONTRACT-913
      kind: references
    - id: CONTRACT-914
      kind: references
    - id: CONTRACT-915
      kind: references
    - id: CONTRACT-916
      kind: references
    - id: CONTRACT-917
      kind: references
  schemas:
    - id: urn:umf:actions:tx:2
      version: "2"
      title: Transactional action profile v2 schema
      path: spec/extensions/actions/tx-v2.schema.json
      schemaFormat: json-schema
---

# CONTRACT-911: Transactional action profile v2

**Protocol:** `umf.actions.tx/2`. **Status:** proposed.

This contract extends [CONTRACT-901](CONTRACT-901-transactional-action-profile.md)
with bounded receipt retention, terminal business rejection replay, and
explicit execution guarantees. CONTRACT-900 and CONTRACT-901 apply except
where this profile specifies a different rule. Exact-revision admission,
typed inputs, current authorization, and single-store atomicity still apply.
`tx/1` keeps its existing request shapes and semantics.

[SD-911](../solution-designs/SD-911-tx2-decision-functions.md) proposes this
profile's decisions as pure functions of the core, with execution left to the host.

## Keyed requests and receipt retention

- Keyed `invoke` and `lookup` add a required `issued_at` field to the
  CONTRACT-901 envelopes. It MUST be a valid UTC RFC 3339 timestamp ending in
  `Z`. The caller assigns it when minting the key and MUST resend it unchanged.
  The stable lookup scope remains tenant, store, authenticated principal,
  module, action, and key. Binding equality adds `issued_at` to the original
  revision, typed inputs, and expected versions. Keyless requests, including
  previews, MUST omit `issued_at`.
- Apply current discovery and outcome authorization before disclosing expiry,
  conflict, or outcome information. An authorized equal retained invocation
  returns its original outcome without rerunning business guards or effects.
  A different binding for a retained key conflicts and leaves the original
  receipt intact. Lookup uses the same checks and never runs the action.
  Original-revision authorization and binding comparison follow CONTRACT-901.
- The executor MUST publish receipt retention and future-skew bounds and
  evaluate them against the authoritative store clock. Refuse an `issued_at`
  ahead of that clock by more than the future-skew bound. Refuse an `issued_at`
  earlier than `max(persisted_horizon, store_now - retention)` as expired,
  before comparing retained bindings or admitting fresh execution.
- Pruning MUST advance the persisted horizon monotonically in the transaction
  that removes covered receipts. Admission MUST coordinate with pruning so
  that a missing receipt for an expired invocation cannot trigger execution.
  The horizon is scoped to the receipt retention domain and survives clock
  rewind. This retention guarantee applies to retries with the original
  `issued_at`. Callers MUST mint a fresh key for every new invocation.

## Terminal outcomes and errors

| Outcome | Transaction and replay obligation |
| --- | --- |
| Committed | Commit all business changes and declared outbox facts together with the keyed terminal receipt. MAY carry per-effect `results` (e.g., from `select`, `read`, `insert`, or `on_unmet: "report"` checks). |
| Admitted business rejection | Roll back business changes and staged publications. Commit the keyed rejection receipt, including the original rejection code. |
| Admission, validation, authorization, or binding failure | Preserve existing receipts and create no terminal receipt for the failed request. |
| Confirmed transient abort or capacity backpressure | Roll back the attempt and create no terminal receipt. A retry may use the same binding. |
| Indeterminate commit | Reconcile a keyed request by its original key and `issued_at`. The terminal receipt may already have committed. |

Business rejections include declared worker refusals, failed guards, and
native constraint failures explicitly mapped by the qualified profile to stable
business codes, such as duplicate-key, foreign-key, and deterministic per-action
limit violations. Transient store pressure (such as queue `max_pending_bytes`
backpressure, serialization failures, or lock timeouts) is an unrecorded error,
not a recorded business rejection. The executor
MUST isolate business work so a recognized rejection can be rolled back
before the receipt commits. It MUST verify any constraints mapped this way
before acknowledging a terminal outcome. A rejection attributable to an
effect includes its declared ID and zero-based recipe index. A deferred
constraint rejection without a single attributable effect identifies the
constraint-check phase. Retained rejections replay even after the underlying
condition changes. Only a confirmed receipt commit permits a keyed terminal
rejection response.

## Decision functions

The receipt decisions are core operations, and the host keeps the transaction, the statement
order and the receipt store ([SD-911](../solution-designs/SD-911-tx2-decision-functions.md),
[ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md)). Each takes one JSON request and
returns one JSON result. A refusal is a `diagnostics` entry with a `code` and a `path`. Corpus:
`fixtures/actions-tx/functions/`.

| Operation | Request | Result |
| --- | --- | --- |
| `actions/tx2/admit` | `action`, `capabilities` | `admitted`: the action's effects in order, each with its `index`. Effects are `insert` (not `merge`), `assert`, and `set` and `delete` by exact `key`; every other effect is refused `TX2_EFFECT_UNSUPPORTED` |
| `actions/tx2/bind` | `scope` (`tenant`, `store`, `principal`, `module`, `action`), `revision`, `inputs`, `expected_versions?`, `issued_at?`, `cursor?` | `scope_digest`, `binding_digest` |
| `actions/tx2/checkHorizon` | `issued_at`, `store_now`, `horizon?`, `retention_ms`, `future_skew_ms` | `verdict`: `ok`, `invalid` or `receipt_expired` |
| `actions/tx2/decideReceipt` | `receipt` (a record or `null`), `request` (`invoke` or `lookup`), `binding_digest` (invoke), `issued_at` | `decision`: `execute`, `replay` with the stored `outcome`, `invocation_conflict` or `not_found` |
| `actions/tx2/interpret` | `effects`, `rows`, `failure?`, `receipt?` | `outcome`, `receipt` and `publications` |

- **Digests.** Each is SHA-256 over parts that each carry a 4-byte big-endian length, with the tag
  `umf.actions.tx2.scope/1` or `umf.actions.tx2.binding/1` first. The scope digest covers the five scope
  members. The binding digest covers the raw scope digest, the revision, the inputs, the expected versions,
  `issued_at` and the cursor, as canonical JSON with sorted members and one text for equal numbers
  (`42` and `42.0`). The principal is the identity the store's row rules use (SD-911 section 2.3).
- **Receipt record.** `{profile: "umf.actions.tx2-receipt/1", scope_digest, binding_digest, issued_at, outcome}`,
  where `outcome.status` is `committed` or `rejected`. The host stores it as data and returns it to
  `decideReceipt`.
- **Status rows.** The statement program returns one row per effect in order and the host stops at the first
  row whose `status` is not `ok`. A row is `{effect, status, ...}` with `status` one of `ok`,
  `expect_unmet`, `limit_exceeded`, `merge_violation` or `denied`. A `denied` row carries `sqlstate: "42501"`
  (and the assert's `matched` and `met`, which `interpret` ignores). Weft returns it when an assert's locked count
  (`FOR UPDATE`) differs from the person's visible count, which happens when the update rule hides a row that the
  select rule shows. `interpret` treats it as a native 42501 failure of that effect, with no host conversion step:
  the outcome is `denied` with `effect`, `index` and the classified `failure`, no `code`, and no receipt record.
  The row must be the last, like any status that is not `ok`, and a row with another `sqlstate` is refused. An `insert` row also carries `statuses`, a
  `{key, status}` entry per row in input order (`reject` allows only `inserted`, `skip` `inserted` and
  `exists`, `update` `inserted` and `updated`; `merge` is not admitted yet). An exact-key `set` or `delete` row
  carries `changed`, 0 or 1. Zero matches is `ok` with `changed: 0` unless the effect's `expect` needs more,
  and then SQL returns `expect_unmet`; an `ok` row whose `changed` is outside `expect` is refused by
  `interpret`. An `assert` row carries `matched`, and `met: false` when `expect.on_unmet` is `report` and
  the expectation failed, with `status: ok`.
- **`interpret`.** `effects` is the admitted list, `rows` the status rows, `failure` the raw native failure of
  the next effect (`sqlstate`, `constraint?`, `refusals?`), and `receipt` the keyed call's `scope_digest`,
  `binding_digest` and `issued_at` (absent when keyless). The outcome is `committed` with `results`
  (`{effect, statuses}` for an insert, `{effect, changed}` for an exact-key `set` or `delete`, and
  `{effect, matched, met: false}` for a reported `assert`),
  `rejected` with `code`, `effect` and `index` (zero-based), `denied`, `retry` or `failed`. A rejection's
  `code` is the row status (`expect_unmet`, `limit_exceeded`, `merge_violation`), or for `CONFLICT` and
  `PRECONDITION_FAILED` the classifier's code, which is the declared refusal code when the violated
  constraint is in the table. A keyed `committed` or `rejected` outcome comes with the record to store.
  `denied`, `retry` and `failed` never do. `publications` is empty until `emit` is in the subset.

**Accepted trade-offs and known limits of the statement program.**

- `insert` with `on_conflict: skip` reports `inserted` when the conflicting row is hidden by the person's select rule.
  Reporting `exists` or refusing would reveal a row the person cannot see, so the reply and the stored receipt can
  carry a false `inserted`. This is accepted.
- `insert` with `on_conflict: update` on a hidden row is refused with 42501 (`denied`), for the same reason.
- Under READ COMMITTED, a concurrent writer can make the `FOR UPDATE` lock drop a row the assert matched. The assert
  then reports `denied` where a retry would succeed.

## Optional caller keys

Keys are required by default. A qualified profile MAY permit omission for
read-only actions or explicitly identified operations with declared keyless
retry behavior. Every operation in a mixed invocation MUST allow omission.
Omitting the key skips receipt lookup and recording. The profile MUST describe
the effect of resending a keyless request, including after an ambiguous
outcome. For example, a repeated keyless claim can lease another batch.
Publication staging requires a key.

## Capability admission and publication staging

The executor MUST declare its isolation level, guard evaluation mode
(`external-snapshot` or `in-database`), supported effect profiles, and
invariant boundary. The boundary states which guards protect existing
matching identities and which protect predicate membership against concurrent
inserts or updates that would introduce a match. An action declares its
required guarantees and admission MUST refuse a mismatch. Qualification MUST
cover all relevant dependencies of an external snapshot, including absent
identities and set membership when an action requires them.

An action profile that supports a nested `emit` effect follows
[CONTRACT-913](CONTRACT-913-action-emit-effect.md) to recognize the effect and
validate channel identity, payload, and headers. CONTRACT-907 catalog
registration covers extension attachments. The effect profile defines nested
effect semantics. The executor MUST order permission revocation against commit
as specified by the admitted profile. It MUST stage the message in the action's
transaction and record a stable message ID in the successful outcome. Delivery
begins after commit.

Optional effect profiles extend this transaction contract:

- [Set-selecting effects](CONTRACT-912-set-selecting-action-effects.md) (`umf.actions.sets/1`)
- [Transactional emit effect](CONTRACT-913-action-emit-effect.md) (`umf.actions.emit/1`)
- [Insert effect](CONTRACT-914-action-insert-effect.md) (`umf.actions.insert/1`)
- [Read and lookup effects](CONTRACT-915-action-read-and-lookup.md) (`umf.actions.read/1`)
- [JSON patch effect](CONTRACT-916-action-json-patch.md) (`umf.actions.patch/1`)
- [Monotonic merge rules](CONTRACT-917-action-merge-rules.md) (`umf.actions.merge/1`)

For stepping profiles, `invoke.cursor` and `step.last` accept single-column
keys (`string` or `integer`), composite-key JSON objects mapping key field
names to typed scalar values, or `null`. Single-column integer keys in these
fields use the inclusive range −(2⁵³ − 1) to 2⁵³ − 1, which preserves their
identities across binary64 JSON readers. Integral JSON numbers such as
`42.0` represent the same key as `42`. Shared conformance fixtures declare
explicit `records` and optional `reads` alongside actions and steps. Schema
definitions live in
[tx-v2.schema.json](../../../../spec/extensions/actions/tx-v2.schema.json).
