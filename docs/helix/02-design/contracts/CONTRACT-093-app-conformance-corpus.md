---
ddx:
  id: CONTRACT-093
  type: contract
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: SD-038
      kind: informed_by
    - id: CONTRACT-091
      kind: references
    - id: CONTRACT-092
      kind: references
---

# CONTRACT-093: App vocabulary conformance corpus

**Status:** draft. `fixtures/app/expr/` (slice A3), `fixtures/app/validate/` (slice A4) and `fixtures/app/derive/` (slice A6) and `fixtures/app/lower/` (slice A5, access) and `fixtures/app/preview/` (slice A11, reads) exist; the other directories do not. A case may carry `section`, `change` and `reference` (fixtures/README.md). The owner accepted the change lists it
depends on on 2026-12-30 (SD-038 section 8).

The corpus is data: inputs to the functions of
[CONTRACT-092](CONTRACT-092-app-lowering-and-interpretation.md) and
[CONTRACT-091](CONTRACT-091-app-expression-language.md), with their expected results.
It uses the shared fixture format and is run by the one shared fixture runner that
[ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md) defines, through every language interface. This contract adds
only what is specific to `umf.app`. Expected results come from the contracts, never
from an implementation's output.

## Layout

| Path | Holds | Function under test |
| --- | --- | --- |
| `fixtures/app/expr/<topic>.json` | A rule, a scope, optional rows and clock; a value or an error code | `app.evaluate` |
| `fixtures/app/validate/<topic>.json` | A document; the exact diagnostics `{code, path, severity}`, in any order | `app.validate` |
| `fixtures/app/lower/<topic>.json` | A document; the expected row rules, constraints, `tx/2` actions, read sets and `APP_NOT_LOWERED` entries | `app.lower` |
| `fixtures/app/bind/<topic>.json` | A document, an action, an identity, parameters, fresh keys, a clock; the expected invocation inputs or refusal | `app.bind` |
| `fixtures/app/interpret/<topic>.json` | A `tx/2` outcome or a classified native failure; the expected app outcome | `app.interpret` |
| `fixtures/app/plan/<topic>.json` | An old document or none, a new document and the applied step ids; the exact plan or refusals | `app.plan` |
| `fixtures/app/parse/<topic>.json` | A rule; the typed tree or the exact diagnostics. Round trips through `app.serialize`. `operators.json` holds the catalogue itself | `app.parse`, `app.operators`, `app.serialize` |
| `fixtures/app/run/<topic>.json` | A `app.checks` case, the lowered document, preview rows and handler answers; the per-step results and rows after | `app.run_case` |
| `fixtures/app/preview/<topic>.json` | Lowered document, rows, identity, clock and an invocation; the outcome, rows after, publications and aggregate results | `app.preview` |
| `fixtures/app/admit/<topic>.json` | A lowered handler action, bound inputs, read responses and a handler answer; the effects admitted or the exact refusal | `app.admit_answer`, `app.admit_reads` |
| `fixtures/app/samples/<topic>.json` | A document; the seed rows and identities, or the exact diagnostics | `app.samples` |
| `fixtures/app/checks/<topic>.json` | A document; the database cases of its checks and the checks not lowered | `app.checks` |
| `fixtures/app/derive/<topic>.json` | A document, an identity, a read-set response, a clock; the expected rows with derived values | `app.derive` |
| `fixtures/app/apps/<app>.umf.json` | Whole app documents, whose checks become database cases through `app.checks` | `app.checks`, `app.samples` |

Every case names the contract section it tests. A case that depends on a change in
CONTRACT-091 (C-1 to C-14) or CONTRACT-092 (D-1 to D-16; the owner accepted D-1 to D-11 as one list and D-12 to D-16 as answers, SD-038 section 8) names it and carries
`reference`, the studio's JavaScript answer today. The owner accepted the change lists on 2026-12-30, so the case is scored by its
expected value; for D-12 to D-16 that is the owner's answers to the questions of SD-038
section 8.

## The first cases

The first cases come from what the studio already tests and ships:

| Source in the studio | Becomes |
| --- | --- |
| The written-values test: 14 assertions on `number`, `duration-hours`, `parse-date`, `split` and `trim` | `expr/written-values.json` |
| The try-expression tests: unknown operator, arity, `related` with derived values | `expr/validation.json`, `derive/related.json` |
| The engine test: read with access and derived values; actions with preconditions | `lower/access.json`, `lower/actions.json`, `interpret/outcomes.json` |
| The example timesheets app: 85 derived values, 25 access rules, 27 recipe actions, 7 checks with 54 steps | `apps/timesheets.umf.json`, with the sample people's names replaced by role labels and rewritten for `umf.app.expr/2` by the studio's migration; its 7 checks are database cases |

Some of the named cases they hold:

| File | Cases |
| --- | --- |
| `expr/compare.json` | `eq-decimal-scale` (`1.0 == 1`), `eq-text-date-expr-type` (a clarification of C-3), `eq-date-of-literal-text` (`date("2026-11-23")` is a date), `eq-text-number-type` (`EXPR_TYPE`, C-3), `lt-null` (null, C-3), `gt-text-code-point` |
| `expr/logic.json` | `and-false-null` (false), `and-true-null` (null), `if-null-condition-else` |
| `expr/arithmetic.json` | `plus-exact` (`0.1 + 0.2` is `0.3`, C-1), `round-negative-half` (`-3`, C-7), `div-zero-null` |
| `expr/dates.json` | `add-days-invalid` (`EXPR_TYPE`, C-13), `short-date-other-year`, `parse-date-impossible`, `parse-date-words` (null, C-12), `now-without-clock` (`EXPR_SCOPE`, C-11) |
| `expr/scope.json` | `var-unknown-root` (`EXPR_INVALID`, C-2), `var-default-null`, `outer-one-level` |
| `lower/access.json` | `no-rules-visible-to-nobody`, `role-only`, `owner-from-user-key`, `existential-to-via`, `derived-inlined`, `when-with-coalesce-not-lowered` |
| `lower/access.json` (built) | `owner-from-user-key`, `record-without-rules-has-no-select-rule-and-no-read-set` (D-1), `role-only`, `two-roles-any`, `any-over-the-records-rules`, `comparison-with-a-literal-is-where`, `owner-and-where-flatten-into-all`, `or-of-comparisons-is-one-where`, `in-a-literal-list-is-where-in`, `present-is-not-null`, `in-literal-user-roles-is-member-of-role` (D-22), `existential-over-a-relationship-is-via-forward`, `existential-from-the-target-is-via-inverse`, `count-at-least-one-is-via-allow`, `derived-value-is-inlined`, `row-rules-that-read-each-other-are-not-lowered` (one entry per access rule of each record in the cycle), and the `not-lowered` cases |
| `lower/actions.json` | `create-to-insert`, `set-entity-expect-one`, `link-to-set-fk`, `precondition-to-assert`, `unique-precondition-to-constraint`, `optional-omitted` (D-8), `first-admin-bootstrap`, `steps-not-lowered` (D-11) |
| `bind/params.json` | `forbidden-role`, `required-empty`, `integer-not-whole`, `timestamp-rfc3339` (D-7), `create-key-from-host` |
| `interpret/outcomes.json` | `assert-code`, `entity-not-visible-not-found`, `unique-refusal-code`, `unique-conflict` (D-6), `fk-conflict`, `check-refusal-code`, `row-rule-denied-forbidden`, `retry-not-an-outcome`, `native-failure` |
| `admit/handler.json` | `undeclared-record`, `undeclared-field`, `undeclared-effect`, `undeclared-channel`, `undeclared-failure`, `over-max-effects`, `selector-over-limit`, `answer-invalid`, `declared-answer-admitted`, `selector-over-limit-handler-limit`, `over-max-effects-handler-limit`, `limit-ceiling-separate-from-max-effects`, `declared-refusal-rejected`, `refusal-with-effects-invalid`, `messages-appended-as-emit`, `messages-keyless-invalid`, `read-response-next-refused`, `read-response-more-omitted-refused` (D-12) |
| `lower/entity-params.json` | `entity-field-in-assert`, `leading-assert-not-found`, `not-found-before-precondition`, `hidden-entity-not-found-not-code`, `entity-field-present`, `to-one-relationship-lowers`, `relationship-depth-3-not-lowered`, `to-many-not-lowered`, `related-row-hidden-unknown-refuses-with-code` (D-18, D-21) |
| `lower/aggregates.json` | `sum-equality-filter` (D-13), `some-to-count-ge-1`, `not-some-to-count-eq-0`, `all-counts-not-holding`, `all-null-g-does-not-hold`, `or-inside-filter`, `not-equal-filter`, `ordered-comparison-filter`, `bound-from-inputs`, `start-of-week-bound`, `month-of-input-bound`, `today-as-bound-input`, `role-test-or-aggregate`, `derived-value-in-filter-not-lowered`, `nested-rows-not-lowered`, `two-records-not-lowered`, `text-to-date-not-lowered` (D-19) |
| `lower/roles.json` | `access-in-literal-user-roles-to-memberofrole`, `precondition-role-bind-boolean`, `role-from-caller-input-refused` (D-22) |
| `bind/input-checks.json` | `quarter-hours-refuses-declared-code`, `monday-check`, `not-future-uses-clock`, `month-format`, `order-input-checks-before-entity`, `order-forbidden-required-invalid-first`, `no-assert-emitted`, `declared-code-from-bind-refusal`, `same-issued-at-same-bound-values`, `bound-values-not-in-typed-inputs` (D-20, D-19) |
| `validate/state.json` | `precondition-reads-cross-row-derived-warns`, `access-rule-reads-cross-row-derived-warns`, `inlinable-related-read-no-warning`, `precondition-count-of-related-compared-with-literal-no-warning`, `same-row-derived-no-warning`, `stored-field-no-warning` (D-23) |
| `plan/stored-state.json` | `backfill-same-row-by-datastep`, `backfill-reading-other-rows-refused-not-set-based`, `month-lock-by-rule-no-entry-writes`, `month-lock-never-steps` (D-23) |
| `lower/handlers.json` | `handler-declared-frame`, `handler-no-effects-emitted`, `aggregate-precondition-not-lowered-before-c4` (D-13, D-19), `notify-fixed-to-emit` (D-14), `notify-computed-not-lowered`, `connect-handler-not-lowered` (D-16) |
| `plan/datasteps.json` | `fill-new-field-from-others`, `coalesce-and-concat`, `condition-in-subset`, `step-already-applied-skipped`, `step-order-kept`, `reads-other-rows-not-set-based`, `sum-over-rows-not-set-based`, `operator-outside-subset-not-lowered`, `now-not-lowered`, `insert-step-keys-refused`, `maxrows-default-10000`, `maxrows-declared-carried`, `maxrows-above-ceiling-refused`, `no-in-memory-pass`, `shape-not-null-fill-refused`, `null-fill-of-one-target-lowered`, `clock-never-read` (D-17) |
| `plan/datasteps-equivalence.json` | `equal-inputs-equal-results-null-logic`, `coalesce-text-empty-string-refused`, `cat-null-operand-refused`, `cat-number-operand-refused`, `if-null-condition-selects-next`, `unary-minus-as-subtract`, `division-refused`, `date-operator-refused`, `over-38-digits-refused`, `depth-17-refused`, `nodes-257-refused` (D-17) |
| `plan/diff.json` | `first-release-no-old`, `field-added`, `field-dropped-explicit-loss`, `type-change`, `access-rule-changed`, `action-removed`, `unchanged-empty-plan` |
| `parse/tree.json` | `literal-types`, `nested-if`, `item-scope`, `arity-error`, `unknown-root`, `path-pointers` (G5) |
| `parse/serialize.json` | `round-trip-tree`, `canonical-single-argument-array`, `canonical-no-argument-null`, `canonical-key-order` |
| `parse/operators.json` | `catalogue-matches-contract-table`, `lowering-subset-flags`, `every-operator-has-arity-and-meaning` |
| `run/checks.json` | `action-step-ok`, `action-step-refused-code`, `assert-step-holds`, `assert-step-fails`, `handler-step-with-answer`, `handler-step-without-answer-not-lowered`, `report-labelled-preview` (G1) |
| `preview/reads.json` | `owner-rule-admits-own-row`, `identity-without-the-role-sees-nothing`, `no-roles-sees-nothing` (D-1), `rule-without-owner-admits-every-row-for-its-role`, `any-over-rules-admits-the-union`, `via-rule-admits-rows-of-the-persons-team`, `inverse-via-admits-teams-with-a-matching-person`, `via-row-the-person-cannot-see-does-not-admit`, `via-row-of-a-record-without-a-select-rule-does-not-admit` (D-1), `row-rules-that-read-each-other-are-listed-and-hide-the-row`, `via-over-two-relationships-is-refused`, `where-rule-admits-rows-by-field`, `where-that-fails-hides-the-row-and-is-listed`, `rows-default-to-the-samples`, `read-names-no-read-set`, `record-without-a-read-set-cannot-be-read` (D-1) and the request refusals |
| `preview/handlers.json` | `handler-answer-admitted`, `handler-undeclared-write-refused`, `handler-read-incomplete-refused`, `emit-publications-returned`, `emit-ids-from-derive`, `emit-scope-fixed-preview`, `reads-produced-by-preview`, `aggregate-result-preview-only`, `aggregate-recipe-reads-named-records-as-person`, `selector-set-with-limit`, `selector-over-limit`, `aggregate-precondition-held`, `aggregate-precondition-failed-code`, `bootstrap-membership-applied` (G2) |
| `derive/derive.json` | `same-row-value`, `nested-children-rows-are-flattened-by-the-nodes`, `one-or-optional-child-is-a-row-or-null`, `one-record-in-two-nodes-keeps-one-value`, `summarises-only-the-rows-of-the-response` (D-2), `dependency-order-not-declaration-order` and `nested-children-rows-are-flattened-by-the-nodes` (D-4), `expression-error-gives-null-and-is-listed`, `no-clock-gives-null-and-is-listed`, `user-key-root`, `user-name-comes-from-the-identity-row`, `app-root-is-name-and-version`, `clock-gives-today`, `decimal-arithmetic-is-exact`, `invalid-document-is-refused-with-its-errors`, `response-has-a-node-the-nodes-do-not-name`, `same-row-with-different-values-in-two-nodes-is-refused`, `nodes-name-an-unknown-record` and the other request refusals |

## Runs

| Run | Gate |
| --- | --- |
| The shared runner over every file except the database cases, through the Python interface and the TypeScript interface (WebAssembly in Bun and in Chromium) | CI, on every pull request |
| The same through the Go interface, once it exists | CI, once the interface exists |
| The package budget benchmark of SD-038 section 12, in Chromium and Bun, reporting size, load and call times | CI, informative: reported, not gated, until the owner sets the gate |
| The studio's JavaScript over the expression, derive and app files, reporting `reference` values and the change report | The studio's CI, informative, until the JavaScript is deleted |

A difference between the studio's JavaScript and an expected value is either one of
the listed changes or a gap in the contracts. A gap becomes a new case and a contract
amendment. It is never settled by taking the JavaScript's answer.

## The database harness and the native gate

The lowering is exact only if the database agrees. The cases run in the one test-only
database harness of [ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md) decision 4. For each case it creates an empty database, applies the lowered schema
and row rules, loads the samples under the batch audience, and runs each case of
`app.checks` through the lowered `tx/2` actions as the signed people the case names.
Each step is compared with its declared outcome, by the shared comparison. There is no
second implementation to compare with.

| Run | Who runs it | Where |
| --- | --- | --- |
| `app.checks` over a fixture document, through the harness with `python/umf_access/tests/app_checks_provider.py` (`test_app_checks_native.py`, job `python-app-lower-native`): assert steps run; action steps that bind are expected failures until Weft's `tx/2` statement program exists (SD-038 B2) | CI, PostgreSQL 18, on every pull request |
| The example app's seven checks, as two different signed people | CI | PostgreSQL 18, on every pull request that touches `umf-app` or `fixtures/app` |
| The gates: the same cases, with a stated corpus version | The host's workers, with the harness, as ADR-010 decision 4 decides | PostgreSQL 18 and the managed PostgreSQL service; the log is attached to the acceptance pull request |
| `app.preview` over the same cases | CI | Informative only, never a gate |

The gate runs are the evidence for accepting CONTRACT-091 to CONTRACT-093 under
ADR-011, once that ADR is accepted. `umf.app` 0.2.0 becomes selectable by a host only
after both gate runs pass.
Neither run has been done.

## Host acceptance cases

Some guarantees of the studio's Timesheets host tests are not function cases, because they
need two connections or a restart. They are cases of the host gate (ADR-010 decision 4),
run by the host's workers with the harness, on both databases:

| Case | Shows |
| --- | --- |
| Twelve calls at once against one daily limit, as a recipe with an aggregate `assert` once D-13 lands, and as a handler action | Exactly the calls that fit the limit commit, the rest are refused with the declared code or retried, and none is lost |
| A handler that never answers | Its transaction ends at the host's deadline, no write lock is held, and the caller gets `HANDLER_UNAVAILABLE` |
| A handler that returns an undeclared write | Nothing is applied and the caller gets `HANDLER_FAILED` |
| Kill and restart between receipt and reply | The same key replays the stored outcome and the handler is not called (SD-911 gate) |
| An action that reads the clock, called with an `issued_at` farther from the store clock than the skew bound, such as a backdated call on a not-future action | Refused with `INVALID` after the receipt decision; the same call within the bound is accepted (D-19, D-20) |
| A key replayed after the clock has moved on | The stored outcome is returned, and the bound values recomputed from the later clock are not used |
| A changed document over existing rows | The re-admitted document keeps the rows and refuses a change that loses meaning (SD-007) |

## Versioning

Changing an expected value is a contract change, with a `CHANGELOG.md` entry. Adding a
case is not. A withdrawn case is marked `withdrawn` with its reason, not deleted.
