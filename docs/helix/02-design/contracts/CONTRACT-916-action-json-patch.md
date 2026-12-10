---
ddx:
  id: CONTRACT-916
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
  schemas:
    - id: urn:umf:actions:patch:1
      version: "1"
      title: Action JSON patch effect schema
      path: spec/extensions/actions/patch.schema.json
      schemaFormat: json-schema
---

# CONTRACT-916: Transactional action JSON patch effect

**Profile:** `umf.actions.patch/1`. **Requires:** `umf.actions.tx/2` (and
`umf.actions.sets/1` when `where`-addressed). **Status:** proposed.

This contract specifies the `patch` recipe effect for mutating `json` fields
([CONTRACT-084](CONTRACT-084-json-values-and-sets.md)) inside transactional UMF
actions ([CONTRACT-911](CONTRACT-911-transactional-action-profile-v2.md)). It
registers the effect kind through
[CONTRACT-907](CONTRACT-907-extension-defined-kinds.md) and defines ordered,
atomic RFC 6902 JSON Pointer mutations without requiring client read-modify-write
round trips.

## Declaration and validation

A `patch` effect appears inside an action recipe in execution order:

- `id`: unique effect identifier within the action recipe.
- `kind`: `"patch"`.
- `record`: target declared Record within the action's write scope.
- Addressing (mutually exclusive):
  - `key`: exact record identity (scalar literal, `{ "input": "<id>" }`, or
    composite-key object) — requires only `umf.actions.tx/2` and
    `umf.actions.patch/1`.
  - `where` + `limit` (`1..=1000`, optional `on_limit: "reject" | "step"`) —
    requires `umf.actions.sets/1` and obeys all
    [CONTRACT-912](CONTRACT-912-set-selecting-action-effects.md) index,
    locking, ordering, and stepping rules.
- `field`: identifier of a declared `json` field on `record`. Targeting a field
  whose declared type is not `json` MUST refuse admission.
- `ops`: non-empty ordered array of `PatchOp` operations.
- `expect` (optional): cardinality guard (`min`, `max`, optional
  `on_unmet: "reject" | "report"`) following CONTRACT-912 semantics.

## Patch operations (`PatchOp`)

Each operation in `ops` uses RFC 6902 JSON Pointer syntax (`/`-separated
reference tokens with `~0` and `~1` escaping) for path-addressed updates.
Operations apply sequentially in array order to each selected row's `field`
value; each operation observes the document produced by the preceding operation
in `ops`:

| Operation | Semantics |
| --- | --- |
| `{ "set": "/a/b", "value": <v> }` | Sets the value at the JSON Pointer path, creating missing intermediate JSON objects as needed and overwriting any existing value at that path. |
| `{ "remove": "/a/b" }` | Removes the object member or array element at the JSON Pointer path if present. Removing an absent path leaves the document unchanged. |
| `{ "append": "/a/arr", "value": <v>, "keep_last"?: <n> }` | Appends `<v>` to the JSON array at the path (creating intermediate objects and an empty array when the path is absent or `null`). When `keep_last` (`uint32 >= 1`) is specified, retains only the last `n` elements after appending. Targeting a non-array, non-null value rejects or fails validation. |
| `{ "replace": <v> }` | Replaces the entire JSON document stored in `field` with `<v>` (`{ "replace": null }` clears or sets it to JSON `null`). |

Action input bindings (`{ "input": "<id>" }`) MAY appear in `value` and
`replace` expressions and are resolved against the invocation's typed inputs
before applying the patch.

## Execution order, atomicity, and replay

- Evaluate the selector at the `patch` effect's recipe position, observing
  prior writes in the same transaction.
- Check `limit` and `expect` before mutating selected rows. Under
  `on_unmet: "reject"` (default), an unmet `expect` rolls back the transaction
  with `expect_unmet`; under `on_unmet: "report"`, no patch is applied and the
  effect reports `{ effect, matched, met: false }`.
- All operations in `ops` apply atomically as part of the action's transaction.
  Any failure in `patch` or any earlier/later effect rolls back all patches.
- Under keyed `umf.actions.tx/2` replay, a committed `patch` (including
  non-idempotent `append` operations) is NOT re-executed; the executor returns
  the stored terminal receipt directly.

## Shared conformance

The [json-patch](../../../../fixtures/actions-tx/json-patch.json) conformance
fixture verifies `set` (overwrite and nested creation), `remove`, `append` with
`keep_last`, idempotent replay, and `replace`. Schema definitions live in
[patch.schema.json](../../../../spec/extensions/actions/patch.schema.json).
