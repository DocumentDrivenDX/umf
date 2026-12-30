# Roadmap

Open work, one line each. Items are intent, not commitments; nothing here is claimed to work until a test in CI
exercises it.

## Tests and CI

- Triage `scripts/known-failures.txt`: each entry is a failing Bun test with a reason; fix the behaviour or the
  test and remove the line.
- Keep the `nightly` job green over the 199 slow test files (181 entries) in `scripts/slow-tests.txt` (WASM
  package, `protoc`, owned PostgreSQL fixture, long conformance suites; already selected in `nightly`, excluded only
  from the PR `ts` shards) and promote files back to the PR shards where runtime allows.
- Run the `umf-access` suites that need generated client packages, a pgserver profile, or the downstream `weft`
  package (see `python/umf_access/tests/conftest.py`).
- Shorten the Bun shards below 15 minutes.

## Release and packaging

- Drop the compiler digest from generated headers so documentation and Cargo edits stop changing generated files.

## Product

- Rust parity and retirement of the remaining TypeScript compatibility paths (`docs/helix/04-build/rust-migration-plan.md`).
- Schema migrations: field additions, requiredness, defaults, backfill, removals and type changes
  (`docs/helix/02-design/solution-designs/SD-007-schema-migrations.md`).
- One shared database role with a signed person: resumed by the owner on 2026-12-21, after a pause from
  2026-12-18. Slice 1 (signer, fixed examples, verifying functions) is merged and used by nothing; slices 2
  onward are not built, and the open questions in section 12 wait for the owner
  (`docs/helix/02-design/solution-designs/SD-034-shared-role-signed-person.md`).
- Row rules on field values, membership lookups without policy cycles, and refusal codes: proposed
  design, nothing implemented (`docs/helix/02-design/solution-designs/SD-035-row-rule-values-and-memberships.md`).
- Declared read sets, one per-person snapshot of declared reads served by the host: the pure functions
  (admission, result decoding, cursors, read-failure classification) are implemented with fixtures; the lowering
  and the PostgreSQL 18 and Lakebase gates are not
  (`docs/helix/02-design/solution-designs/SD-037-declared-read-sets.md`).
- The app vocabulary (`umf.app` 0.2.0): proposed specification, lowering to row rules, `tx/2` actions and read
  sets, the preview store, and corpus, as the pure `umf-app` crate, with a narrow declared handler path for what
  does not lower; nothing implemented, and the change lists and Q-2 to Q-4 wait for the owner (`docs/helix/02-design/solution-designs/SD-038-app-vocabulary-specification.md`).
- Saga and Actions: native execution conformance stays with the consumers; the vocabularies and assessment are here
  (`docs/helix/05-deploy/sagas.md`).
- `umf.actions.tx/2` decisions as pure functions of the core, with execution left to the host: proposed, waiting for
  the owner's review (`docs/helix/02-design/solution-designs/SD-911-tx2-decision-functions.md`).
- Domain packs and the Pack Tools generator: more pack inputs and targets (`docs/helix/01-frame/domain-pack-roadmap.md`).
- Praxis lifecycle asks (`docs/helix/01-frame/praxis-lifecycle-roadmap.md`).
