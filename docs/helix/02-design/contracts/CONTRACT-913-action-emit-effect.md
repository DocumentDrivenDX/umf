---
ddx:
  id: CONTRACT-913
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
  schemas:
    - id: urn:umf:actions:emit:1
      version: "1"
      title: Action transactional emit effect schema
      path: spec/extensions/actions/emit.schema.json
      schemaFormat: json-schema
---

# CONTRACT-913: Transactional action emit effect

**Profile:** `umf.actions.emit/1`. **Requires:** `umf.actions.tx/2`.
**Status:** proposed.

This contract specifies the nested `emit` recipe effect referenced by
[CONTRACT-911](CONTRACT-911-transactional-action-profile-v2.md). It registers
the effect kind through [CONTRACT-907](CONTRACT-907-extension-defined-kinds.md)
and defines the logical validation, staging, rollback, and receipt obligations
that `umf.actions` and qualified executors enforce. Transport delivery,
subscriptions, consumer settlement, and external notifications stay outside the
action transaction.

## Declaration and validation

An `emit` effect appears inside an action recipe in execution order:

- `id`: unique effect identifier within the action recipe.
- `kind`: `"emit"`.
- `channel`: identifier of a messaging channel declared in the action or host
  capability closure. An undeclared channel MUST refuse admission.
- `payload`: model-typed payload value (or `{profile, value}` binding for
  host-qualified codecs) whose structure matches the channel's declared payload
  type or profile. Raw untyped bytes MUST NOT bypass payload validation.
- `headers` (optional): flat map of validated identifier keys to Unicode string
  values, subject to operator header count and byte bounds.
- `correlation_id` (optional, nullable): opaque application correlation token.

The action declaration and worker MUST NOT choose `message_id` or
`causation_id`. The executor derives both deterministically from the
invocation's caller key and effect ordinal using a domain-separated canonical
encoding so retries of an ambiguous commit produce identical message identities
and cannot collide across actions.

## Same-store staging and atomicity

- `emit` MUST run on a keyed invocation (`callerKey` required; keyless
  invocations MUST refuse `emit`).
- The executor MUST prove that the outbox store shares the exact database
  transaction of the action's business writes (for example, a single-store
  installation proof on one connection). Cross-database connections, broker
  relays, or post-commit publishing MUST refuse admission as unsupported rather
  than silently degrading.
- Staging commits the business changes, the outbox message and its initial
  deliveries, and the keyed receipt atomically. Consumers MUST NOT observe
  staged publications before commit.
- If any earlier or later effect fails, or if staging fails on authorization,
  payload validation, or capacity limits, the executor MUST roll back all staged
  publications together with the business changes. A failed stage MUST poison
  the active staging context so subsequent effects cannot commit partially
  staged writes.

## Limits, backpressure, and receipts

- **Deterministic per-action bounds** (exceeding declared per-action message
  count or total encoded byte caps) are deterministic rejections when mapped by
  the profile: business writes and staged messages roll back, and a keyed
  rejection receipt with the failing effect ID and zero-based index may commit.
- **Transient store capacity limits** (such as queue `max_pending_bytes`
  backpressure, lock timeouts, or serialization failures) MUST roll back without
  writing a terminal receipt so the caller may retry later with the same key.
- **Authorization** is checked per distinct target channel before staging;
  revocation ordering against commit follows the executor's declared
  [CONTRACT-911](CONTRACT-911-transactional-action-profile-v2.md) profile.
- A committed receipt records each staged publication's `{channel, message_id}`
  (or `{resource, id}` in host wire projections). A pre-commit staging handle is
  never an acceptance receipt. Replay of the committed key returns the original
  message IDs without staging duplicate publications.

## Shared conformance

The [submit-week](../../../../fixtures/actions-tx/submit-week.json) and
[emit-rollback](../../../../fixtures/actions-tx/emit-rollback.json) fixtures
verify single-publication commit/replay and outbox rollback when an `emit`
precedes a failing assertion. Schema definitions live in
[emit.schema.json](../../../../spec/extensions/actions/emit.schema.json).
