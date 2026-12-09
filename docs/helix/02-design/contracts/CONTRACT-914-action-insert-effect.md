---
ddx:
  id: CONTRACT-914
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
    - id: CONTRACT-911
      kind: references
    - id: CONTRACT-917
      kind: references
  schemas:
    - id: urn:umf:actions:insert:1
      version: "1"
      title: Action insert effect schema
      path: spec/extensions/actions/insert.schema.json
      schemaFormat: json-schema
---

# CONTRACT-914: Transactional action insert effect

**Profile:** `umf.actions.insert/1`. **Requires:** `umf.actions.tx/2`.
**Status:** proposed.

This contract specifies the `insert` recipe effect for transactional UMF
actions built on [CONTRACT-911](CONTRACT-911-transactional-action-profile-v2.md).
It registers the effect kind through
[CONTRACT-907](CONTRACT-907-extension-defined-kinds.md) and defines bounded
batch insertion, conflict handling, atomicity, and per-row status reporting.

## Declaration and validation

An `insert` effect appears inside an action recipe in execution order:

- `id`: unique effect identifier within the action recipe.
- `kind`: `"insert"`.
- `record`: identifier of a declared Record within the action's write scope.
  An undeclared or unauthorized record MUST refuse admission.
- `rows`: non-empty array of row objects containing between `1` and `1000`
  rows per effect. Each row maps declared field identifiers to typed literals,
  input bindings (`{ "input": "<id>" }`), or structured values (`text_set`,
  `json`). Keyed records MUST supply non-null values for every declared key
  field on every row.
- `on_conflict` (optional, default `"reject"`): one of `"reject"`, `"skip"`,
  `"update"`, or `"merge"`.

Within a single `insert` effect, each key identity MUST appear at most once;
duplicate keys in the same `rows` array are invalid and MUST be refused before
committing. Using `on_conflict: "merge"` requires the executor and action to
admit `umf.actions.merge/1` ([CONTRACT-917](CONTRACT-917-action-merge-rules.md));
otherwise admission MUST refuse the action as unsupported.

## Conflict semantics

Evaluate `insert` at its effect position in recipe order so prior writes in the
same transaction are visible and later effects observe the inserted or updated
rows. When an incoming row's key matches an existing live row:

| `on_conflict` | Behavior on key conflict | Per-row status |
| --- | --- | --- |
| `reject` (default) | Roll back all business writes and staged publications in the transaction and record a terminal rejection receipt with code `key_conflict`, the failing effect ID, and zero-based recipe index. | — (transaction rejected) |
| `skip` | Leave the existing live row unchanged and proceed with remaining rows. | `exists` |
| `update` | Overwrite declared non-key fields of the existing live row with the incoming row's supplied fields. If the target record declares merge rules ([CONTRACT-917](CONTRACT-917-action-merge-rules.md)), conflicting updates MUST satisfy those rules or reject with `merge_violation`. | `updated` |
| `merge` | Merge the incoming row into the existing live row monotonically according to [CONTRACT-917](CONTRACT-917-action-merge-rules.md) without raising `merge_violation`. | `updated` |

Non-conflicting rows are inserted and reported with status `inserted`.

## Atomicity, receipts, and results

- `insert` executes inside the action's single-store transaction under
  [CONTRACT-911](CONTRACT-911-transactional-action-profile-v2.md). Any failure
  in an earlier or later effect rolls back every row written by the `insert`.
- `key_conflict` is a recorded terminal business rejection under CONTRACT-911:
  replaying the same caller key returns the original `key_conflict` rejection
  even if the conflicting row is later deleted.
- A committed outcome MAY include a per-effect entry in `results` containing
  per-row `statuses` (`inserted`, `exists`, or `updated`) in input order.
  Replaying a committed key returns the original outcome without re-inserting
  or re-merging rows.

## Shared conformance

The [insert-and-merge](../../../../fixtures/actions-tx/insert-and-merge.json)
conformance fixture verifies `insert` with `on_conflict: "merge"`, out-of-order
convergence, and merge-rule interactions. Schema definitions live in
[insert.schema.json](../../../../spec/extensions/actions/insert.schema.json).
