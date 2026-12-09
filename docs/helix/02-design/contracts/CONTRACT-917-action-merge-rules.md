---
ddx:
  id: CONTRACT-917
  type: contract
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: CONTRACT-084
      kind: references
    - id: CONTRACT-900
      kind: references
    - id: CONTRACT-901
      kind: references
    - id: CONTRACT-907
      kind: references
    - id: CONTRACT-911
      kind: references
    - id: CONTRACT-912
      kind: references
    - id: CONTRACT-914
      kind: references
  schemas:
    - id: urn:umf:actions:merge:1
      version: "1"
      title: Action monotonic merge rules schema
      path: spec/extensions/actions/merge.schema.json
      schemaFormat: json-schema
---

# CONTRACT-917: Transactional action monotonic merge rules

**Profile:** `umf.actions.merge/1`. **Requires:** `umf.actions.tx/2` (and
`umf.actions.insert/1` for `on_conflict: "merge"`). **Status:** proposed.

This contract specifies field-level monotonic merge rules on declared Records
and their enforcement across `set` ([CONTRACT-912](CONTRACT-912-set-selecting-action-effects.md))
and `insert` ([CONTRACT-914](CONTRACT-914-action-insert-effect.md)) effects
within [CONTRACT-911](CONTRACT-911-transactional-action-profile-v2.md)
transactions. Merge rules guarantee convergence under out-of-order updates and
prevent accidental regression of monotonic state.

## Field-level merge rules

A Record field declaration MAY attach a `merge` rule:

| Rule | Valid field types | Monotonic invariant |
| --- | --- | --- |
| `add_only` | `text_set` (`cardinality: set` per [CONTRACT-084](CONTRACT-084-json-values-and-sets.md)) | Existing set members MUST NOT be removed. Merges compute the canonical set union `existing ∪ incoming`. |
| `non_decreasing` | `int`, `float`, `timestamp` | Existing non-null values MUST NOT decrease or be cleared to `null`. Merges compute `max(existing, incoming)`. |

Declaring a merge rule on an incompatible field type (or on a key field) MUST
refuse schema or action admission.

## Semantics on `insert` (`on_conflict: "merge"`)

When `insert` ([CONTRACT-914](CONTRACT-914-action-insert-effect.md)) runs with
`on_conflict: "merge"` against an existing live row:

- Every `add_only` field takes the canonical set union `existing ∪ incoming`
  (deduplicated and canonically ordered per CONTRACT-084).
- Every `non_decreasing` field takes `max(existing, incoming)`. If the existing
  value is `null`, any non-null incoming value wins; an incoming `null` leaves
  an existing non-null value intact.
- Plain (non-merge) fields supplied in the incoming row update when every
  supplied `non_decreasing` field in that row advances or stays equal
  (`incoming >= existing`, or existing is `null`), or unconditionally when the
  row supplies no `non_decreasing` field. When a supplied `non_decreasing`
  field is strictly less than the existing value, plain fields keep their
  existing values so out-of-order deliveries converge deterministically.
- `on_conflict: "merge"` never raises `merge_violation`; conflicting rows
  commit their merged state and report status `updated`.

## Semantics on `set` and `insert` (`on_conflict: "update"`)

- On a `set` effect ([CONTRACT-912](CONTRACT-912-set-selecting-action-effects.md))
  with `override_merge` omitted or `false`, or on an `insert` effect with
  `on_conflict: "update"`, writing a value that violates any declared merge
  rule on any matched row (omitting an existing member of an `add_only` set,
  lowering a `non_decreasing` field, or setting a non-null `non_decreasing`
  field to `null`) MUST reject and roll back the entire transaction with
  business rejection code `merge_violation`, including the failing effect ID
  and zero-based recipe index.
- `set` adds an optional boolean `override_merge` (default `false`). When
  `override_merge: true` is declared and admitted for the action, the `set`
  effect explicitly bypasses declared merge rules for its assignments (for
  example, administrative resets or explicit lifts).
- `merge_violation` is a recorded terminal business rejection under
  [CONTRACT-911](CONTRACT-911-transactional-action-profile-v2.md): business
  writes and staged publications roll back, the keyed rejection receipt
  commits, and retries with the same key replay the original `merge_violation`
  rejection.

## Shared conformance

The [insert-and-merge](../../../../fixtures/actions-tx/insert-and-merge.json)
conformance fixture verifies `add_only` and `non_decreasing` convergence under
out-of-order `insert` with `on_conflict: "merge"`, `merge_violation` rejection
and replay on `set`, and successful lowering with `override_merge: true`.
Schema definitions live in
[merge.schema.json](../../../../spec/extensions/actions/merge.schema.json).
