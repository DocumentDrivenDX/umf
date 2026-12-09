---
ddx:
  id: CONTRACT-912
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
    - id: CONTRACT-911
      kind: references
    - id: CONTRACT-915
      kind: references
    - id: CONTRACT-917
      kind: references
  schemas:
    - id: urn:umf:actions:sets:1
      version: "1"
      title: Set-selecting action effects schema
      path: spec/extensions/actions/sets.schema.json
      schemaFormat: json-schema
---

# CONTRACT-912: Set-selecting action effects

**Profile:** `umf.actions.sets/1`. **Requires:** `umf.actions.tx/2`.
**Status:** proposed.

This profile adds bounded set `set`, `delete`, and ordered `assert`
operations to the action recipe. Existing exact-key effects and the
pre-state frames of CONTRACT-900 retain their meaning. This profile defines
logical effect semantics. Compiler and executor adapters may supply their
own prepared representations.

## Selection, authority, and order

A set effect selects from one declared Record using explicit identities or
a typed `where` predicate. It MUST declare the record and field scope it
uses. Predicate reads MUST fit the admitted read scope, and each selected
row MUST be authorized for the effect. A row or field outside that scope
cannot be admitted through late selection.

Evaluate a set selector at its effect's position in recipe order. Each
effect observes prior writes in the same transaction. Freeze its selected
identities through that effect's guard check and application. An ordered
`assert` also observes prior writes and makes no business write. If an
executor cannot evaluate an effect or guard at the required position,
including when a worker starts from an external snapshot, admission MUST
refuse the action.

## Index rule

Use `umf.actions.rules/1` for shared typed predicate semantics and admit
additional operators only under an explicit capability. Predicates include
equality and range comparisons (`eq`, `ne`, `lt`, `lte`, `gt`, `gte`), set
membership (`in`, `contains`), nullability tests (`is_null`, `not_null`),
boolean connectives (`and`, `or`, `not`), and cross-record semi-join lookups
(`exists`, specified in [CONTRACT-915](CONTRACT-915-action-read-and-lookup.md)).
A `where` MUST contain an index-usable access term either as the whole
predicate or as a top-level conjunct. An `eq`, `in`, or `contains` qualifies
when it compares a declared key or indexed field to a typed value and the index
supports that operator. Ranges may narrow the access term. A term present in
only one branch of an `or` is insufficient. Support for cross-record `exists` or
`not exists` requires a qualified indexed lookup and declared read access.

## Cardinality and failure ordering

- A set mutation MUST have a positive effective `limit` within both the
  admitted declaration and the executor's published ceiling. The executor
  MUST declare a stable, unique identity order for selection and continuation.
- Select and protect up to `limit + 1` matching identities in that order.
  A locking implementation acquires the row locks in that order before
  deciding the guards. Another implementation MUST qualify equivalent
  protection for the advertised boundary. For `on_limit: reject` (the default),
  the presence of the overflow identity rejects with `limit_exceeded` before
  comparing `expect`.
- `expect` has inclusive nonnegative integer `min`, `max`, or both, plus an
  optional `on_unmet` mode (`"reject"` or `"report"`, default `"reject"`). If
  both bounds are present, `min` MUST be no greater than `max`. When
  `on_unmet: "reject"` (the default), an unmet expectation rejects and rolls
  back the entire invocation with `expect_unmet`, including the failing effect
  ID and zero-based recipe index. When `on_unmet: "report"`, an unmet
  expectation skips the effect's write (for mutations), records
  `{ effect, matched, met: false }` in the committed outcome `results`, and
  allows subsequent effects in the transaction to proceed and commit. After the
  guard succeeds, apply the typed assignments or deletion to the selected
  identities in the same transaction. When `umf.actions.merge/1`
  ([CONTRACT-917](CONTRACT-917-action-merge-rules.md)) is active, `set` obeys
  declared field merge rules unless `override_merge: true` is declared.
- An `assert` requires `expect` and a finite admitted inspection budget.
  The executor may stop as soon as the cardinality verdict is determined.
  The budget MUST allow the assertion to distinguish a satisfied maximum from
  overflow or to prove a required minimum. Publish the applicable guard
  boundary and retain its protection through commit.

## Optional stepping

An executor MAY advertise `on_limit: step` for set mutations. It applies to
the first `limit` identities and returns `matched` (the number selected
for mutation), `more` (whether an overflow identity was found), and `last`
(the final selected identity — a scalar string/integer key or a composite-key
JSON object for multi-column keys — or `null` for an empty step). If supplied,
`expect` bounds MUST be at most `limit`. The overflow identity counts
toward the `expect` test. This keeps the test decidable with one extra match.

Each continuation is a fresh invocation with a fresh key and receipt.
It uses the same order with a `cursor` (matching the key representation of
`last`) strictly after `last` and reevaluates against the next transaction's
state. A series of steps has per-invocation atomicity. Frozen-manifest
coordination is described in
[CONTRACT-904](CONTRACT-904-bulk-action-coordination.md).

## Shared conformance

The [actions-tx conformance fixtures](../../../../fixtures/actions-tx/README.md)
declare explicit `records` and optional `reads` and cover `tx/2`, `sets/1`,
`emit/1` ([CONTRACT-913](CONTRACT-913-action-emit-effect.md)), `insert/1`
([CONTRACT-914](CONTRACT-914-action-insert-effect.md)), `read/1`
([CONTRACT-915](CONTRACT-915-action-read-and-lookup.md)), `patch/1`
([CONTRACT-916](CONTRACT-916-action-json-patch.md)), and `merge/1`
([CONTRACT-917](CONTRACT-917-action-merge-rules.md)):
[submit-week](../../../../fixtures/actions-tx/submit-week.json),
[horizon-and-binding](../../../../fixtures/actions-tx/horizon-and-binding.json),
[sets-index-and-limits](../../../../fixtures/actions-tx/sets-index-and-limits.json),
[emit-rollback](../../../../fixtures/actions-tx/emit-rollback.json),
[insert-and-merge](../../../../fixtures/actions-tx/insert-and-merge.json),
[read-and-exists](../../../../fixtures/actions-tx/read-and-exists.json),
and [json-patch](../../../../fixtures/actions-tx/json-patch.json).
Run them through each executor's adapter for its advertised profiles. Schema
definitions live in
[sets.schema.json](../../../../spec/extensions/actions/sets.schema.json).
Native witnesses cover phantoms, authorization revocation, and ambiguous commit.
