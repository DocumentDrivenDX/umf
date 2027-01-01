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
- The app vocabulary (`umf.app` 0.2.0): on 2026-12-30 the owner accepted the change lists C-1 to C-14 and D-1 to D-11
  as one list, the handler path, the aggregate `assert` after it, and the rest as recommended (D-12 to D-16 label
  those answers), so the `umf-app` build is unblocked. The owner also accepted ADR-009 (2026-12-30, item 506). A3 (`app.evaluate`), A4 (`app.validate`, the package) and A5 (`app.lower` for access and read sets), A6 (`app.derive`) and A11's reads (`app.preview` for reads) are implemented, and A8 puts them behind `umf.app` in Python and `createAppEngine` in TypeScript, and B1's `tx/2` decision functions (`actions/tx2/*`, for exact-key effects, `insert/1` and `assert`) are implemented, B3's `app.lower` for actions, `app.bind` and `app.interpret` are implemented except the `bootstrap` mark, B5's `app.preview` for writes is implemented, B4's `app.samples` and `app.checks` are implemented with assert steps in the database harness (action steps wait for B2), and
  the contracts stay `draft` until ADR-011's fixtures and gates pass. First slices, in dependency order
  (`docs/helix/02-design/solution-designs/SD-038-app-vocabulary-specification.md`, section 9): track A, the read-only
  screen (A1 and A2 with their designs, then A3 to A8, A11); track B, writes and checks (B1 `tx/2` pure functions,
  B2 Weft statements, B3 `lower`, `bind` and `interpret` for actions, B4 samples and checks, B5 preview writes, B6
  database gates, B7 studio use); track C, handler actions (C1 `app.admit_answer`, `app.admit_reads` and handler lowering, which also needs SD-911's pre-decided rejection input for `interpret_tx2` and C5, SD-911's selector-effect functions; C2 corpus, C3
  host registry and acceptance cases), then C4, the aggregate `assert` in CONTRACT-912. Track D serves the studio's browser surface: D1 `app.parse`, `app.operators` and `app.serialize`, D2 the wider `app.preview` (after C1 and C5), D3 `app.run_case` (after D2), D4 the package size and load budget (targets, not measurements). On 2026-12-31 the owner accepted the widenings D-18 to D-23 ("All widenings plus stored state (about 7 handlers)") and deny by default ("Visible to nobody (deny by default)"): they land in A4 (the `APP_STATE_DERIVED_READ` warning), A5 (deny by default, role tests in access rules), B3 (entity parameters, to-one relationships, input checks at bind time, role tests in preconditions, the order of refusals) and C4 (the wider aggregate `assert`, 3 to 4.5 weeks). Timesheets is expected to keep about 7 handlers (`log-time`, `submit-week`, `resubmit-week`, `approve-project`, `return-project`, `lock-month`, `withdraw-week`), the change report's reading and not a result. Track E (D-17, owner 2026-12-30) lowers release data steps to set-based migration statements: E2 data-step lowering (after A3, A5 and SD-007's MIG-G02), then E1 `app.plan` (after E2, B3, A4, A5), E3 corpus; the wider shapes need an SD-007 extension (conditions, several assignments), and until it lands only a null-fill of one target lowers. The host's run is Batten's. Batten removes the Node
  worker as its own change, and the studio stays on its vendored Batten until umf-app writes exist. A document such
  as Timesheets, whose daily-hours limit needs a handler or the aggregate `assert`, waits for track C, or for the
  change report (A7) to show it does not need one; track B alone does not move production serving.
- A decimal carrier for the shared transport: `umf_core`'s `Value::Number` is binary64, so a decimal field in scope or data of
  more than about 15 digits is text and gives `EXPR_TYPE` in arithmetic and comparison. C-1 is exact for `umf.app.expr/2`
  literals and computed values only, not for stored decimal fields, until a carrier is specified
  (SD-038 section 13, CONTRACT-091 "The evaluate operation").
- Saga and Actions: native execution conformance stays with the consumers; the vocabularies and assessment are here
  (`docs/helix/05-deploy/sagas.md`).
- `umf.actions.tx/2` decisions as pure functions of the core, with execution left to the host: proposed, waiting for
  the owner's review (`docs/helix/02-design/solution-designs/SD-911-tx2-decision-functions.md`).
- Domain packs and the Pack Tools generator: more pack inputs and targets (`docs/helix/01-frame/domain-pack-roadmap.md`).
- Praxis lifecycle asks (`docs/helix/01-frame/praxis-lifecycle-roadmap.md`).
