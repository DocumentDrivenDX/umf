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
    - id: CONTRACT-911
      kind: references
---

# CONTRACT-093: App vocabulary conformance corpus

**Profile:** `umf.app.conformance/1`. **Status:** proposed. No fixture, schema or
runner exists yet; this contract says what they will be.

The corpus is how an implementation of [CONTRACT-091](CONTRACT-091-app-expression-language.md)
and [CONTRACT-092](CONTRACT-092-app-runtime-semantics.md) shows it conforms. UMF has
one implementation, the Rust core, and one thin interface per language: Python (a
package with native Rust binaries), TypeScript (a package with WebAssembly binaries,
for Bun, Node and browsers), and Go (cgo over a C ABI to the native core), which is
decided but not built yet. The
same files run against the core and through every interface, to show that each
interface is faithful to the core and the core to the contracts. Each language's
adapter uses only that language's interface: no adapter calls another language. While
the studio's JavaScript exists, the files also run against it as a reference. No implementation's output is the expected result. Expected
results come from the contracts. Where the contracts do not settle a case, the case
waits on a contract change.

## Layout

| Path | Holds |
| --- | --- |
| `spec/extensions/app/conformance.schema.json` | The schema every file below validates against |
| `fixtures/app/expr/<operator>.json` | Expression cases, one file per operator or topic |
| `fixtures/app/runtime/<topic>.json` | Scenarios: a document, rows, an identity, a clock, and steps |
| `fixtures/app/validation/<topic>.json` | Documents and the diagnostics the validator must give |
| `fixtures/app/apps/<app>.umf.json` | Whole app documents used by scenarios |
| `fixtures/app/README.md` | The adapter rules below, and a table of files |

## Expression case

```json
{
  "id": "round-negative-half",
  "contract": "CONTRACT-091#arithmetic",
  "expression": {"round": [-2.5]},
  "scope": {"row": {}},
  "clock": "2026-11-12T10:00:00Z",
  "expect": {"value": -2}
}
```

- `expression` is the tree, not the rule string. A case MAY instead give `rule`, the
  full `{language, version, expression}` shape, to test parsing.
- `scope` holds roots as JSON. A `rows` member, `{"<record>": [rows]}`, plus a
  `relationships` member, give the data scope for `rows` and `related`; without them
  the data scope is absent and those operators raise `EXPR_SCOPE`.
- `expect` is exactly one of `{"value": v}`, `{"error": "EXPR_…"}` or
  `{"invalid": [{"path": "…", "code": "EXPR_INVALID"}]}` for validation.
- Values that JSON cannot carry use tokens: `{"$nan": true}` for NaN, `{"$missing":
  true}` for a missing value. A literal object in JSON that is not a token is not
  allowed in expected values.
- `open` names an open item (`"O-14"`) when the case depends on it. Such a case also
  carries `reference`, the value the studio's JavaScript gives today, and is not
  scored until the owner decides the item. It then gets `expect` and loses `open`.

## Runtime scenario

```json
{
  "id": "step-update-where-bound",
  "contract": "CONTRACT-092#action-steps",
  "document": {"$ref": "../apps/steps-small.umf.json"},
  "rows": {"entry": [{"id": "e1", "hours": 2}]},
  "keys": "counter",
  "clock": "2026-11-25T15:00:00Z",
  "steps": [
    {"as": {"id": "m1", "roles": ["member"], "key": "p1"},
     "run": {"action": "approve-all", "params": {}},
     "expect": {"outcome": {"ok": false, "code": "TOO_MANY_ROWS"},
                "rows": {"entry": [{"id": "e1", "hours": 2}]}}},
    {"as": {"id": "m1", "roles": ["member"], "key": "p1"},
     "snapshot": true,
     "expect": {"visible": {"entry": ["e1"]},
                "derived": {"entry": {"e1": {"week": "2026-11-23"}}}}}
  ]
}
```

- A step is one of `run` (one action), `runEach` (several runs, all or nothing),
  `snapshot` (the visible rows and derived values for that identity), `check` (run one
  of the document's checks), `dataStep` (run one data step), or `setup` (write rows
  directly, outside any action).
- `expect.outcome` compares `ok`, `code`, `field`, `created`, `changed` and
  `notifications`. Message text is never compared.
- `expect.rows` is the full state of the named records after the step, in row order.
- `keys: "counter"` makes the key source give `<record>-1`, `<record>-2`, and so on,
  per record, in minting order. A scenario MAY name the keys it expects instead.
- The clock is fixed per scenario and MAY change in a `setup` step.

## Validation case

A validation case gives a document (inline or by `$ref`) and the exact list of
`{code, path, severity}` the semantic validator must give, in any order. Messages are
not compared.

## Adapter rules

An adapter turns a file into calls on one implementation and compares the results.

1. It validates the file against the schema, and fails on an unknown member.
2. It supplies the clock, the key source and the identity from the file, and nothing
   from the host: no host clock, time zone, locale, randomness or environment.
3. It compares values exactly: numbers by IEEE equality with NaN equal to NaN, text by
   code point, lists in order, rows by member set.
4. For a store, it uses the implementation's in-memory store. A native adapter (Python
   on PostgreSQL) runs the same scenarios on the database through the lowering of
   CONTRACT-092 and must give the same outcomes and rows. A scenario MAY set
   `"native": false` when it exercises something that is always interpreted.
5. It reports per case: passed, failed (with both values), or skipped with the open
   item's id. Nothing else may skip a case.

## Implementations that run it

| Runs on | How | Gate |
| --- | --- | --- |
| The Rust core | `cargo test` reading the files | CI |
| The Python interface | A `python/tests` adapter over the installed `umf-core` wheel | CI, Linux |
| The TypeScript interface, in Bun and Node | A TypeScript adapter in `tests/app/` loading the package's WebAssembly entry, not the Node native addon | CI |
| The TypeScript interface, in a browser | The same cases in Chromium, as the existing browser scripts do | CI |
| The Go interface, once it exists | A Go adapter reading the same files through the Go interface only, over cgo | CI on Linux x86_64 when the interface ships; other targets nightly |
| Python on PostgreSQL | The native adapter of rule 4 | Nightly, with the slow suites |
| The studio's JavaScript | An adapter in the studio's repository, reporting `reference` values | The studio's CI; informative only, until it is retired |

The interfaces add no semantics: they convert values and errors. So an interface that
passes fewer cases than the core has a conversion bug. The value tokens (`$nan`,
`$missing`) exist so that conversion can be tested. The file format is plain JSON and
the adapter rules name no language feature, so a Go adapter needs nothing new.

**Differential runs.** Beyond the fixed cases, a generator produces random expression
trees within the CONTRACT-091 limits and random scopes, and runs them through every
interface and, while it exists, the studio's JavaScript. A difference between
interfaces is an interface bug. A difference between UMF and the studio's JavaScript is triaged as a
bug in one of them, or as a case the contracts do not settle, which becomes a new open
item and a new fixture. A difference is never settled by taking either side's answer
as right.

## Fixtures UMF already shares across languages

For comparison, of the action corpora today:

| Corpus | Run by Rust | Run through Python | Run by TypeScript |
| --- | --- | --- | --- |
| `fixtures/actions/approve.json` | Yes, `umf-codegen` unit tests | Yes, `test_action_rule_native.py` | Yes, by the TypeScript reference executor in `scripts/actions-reference` |
| `fixtures/actions/create-link.json` | Yes, `umf-codegen` unit tests | No | Yes, the same reference executor |
| `fixtures/actions/cases.json` | No | No | Yes, `tests/actions/case-corpus.ts` and its browser run |
| `fixtures/actions-tx` | Yes, by a simulator inside a unit test | Schema validation only | No |
| `fixtures/actions-binding` | Yes | Yes | No |
| `fixtures/saga/portable.json` | No | No | Yes, `tests/saga/portable-oracle.test.ts` |
| `docs/helix/03-test/fixtures/saga/supported-action.json` | Yes, `umf-cli` tests | Yes, `test_saga_runtime.py` | Not found |

The app corpus starts with every row filled.

## What the corpus starts with

The first cases come from what the studio tests and ships today, not from new examples.

| Source in the studio | Becomes |
| --- | --- |
| The written-values test (`number`, `duration-hours`, `parse-date`, `split`, `trim`): 14 assertions | `fixtures/app/expr/written-values.json` |
| The try-expression tests (unknown operator, arity, `$now`, `related` with derived values) | `expr/validation.json`, `runtime/try-expression.json` |
| The engine test (deploy, read with access and derived values, actions with preconditions) | `runtime/read-and-act.json` |
| The steps and board tests (17 tests) | `runtime/steps-*.json` |
| The data-steps test (fill a new field once; a refusing step publishes nothing) | `runtime/data-steps.json` |
| The check-messages test (which part of an assertion failed) | `runtime/checks.json`; messages are not compared, only the step that fails |
| The work-queue and week-grid tests, for the steps they run | `runtime/queue.json`, `runtime/week-grid.json` |
| The example timesheets app: 85 derived values, 25 access rules, 27 actions, 7 checks with 54 steps | `apps/timesheets.umf.json`, with the sample people's names replaced by role labels; one scenario per check, each step expected as the studio gives it today |
| Each open item O-1 to O-17 and R-1 to R-18 | At least one case with `open` and `reference` |

Named cases the first files hold, as examples of the coverage:

| File | Cases |
| --- | --- |
| `expr/equality.json` | `eq-number-text` (`"1.0" == 1` is true), `eq-exponent-text` (`"1e3" == 1000` is false), `eq-null-null`, `eq-lists-never` (O-5), `ne-nan` |
| `expr/compare.json` | `lt-null-five` (true, O-7), `gt-text-digits` (`"10" > "9"` false, O-7), `lt-dates-text` |
| `expr/arithmetic.json` | `plus-float` (`0.1 + 0.2`), `plus-text-nan` (`{"$nan": true}`), `div-zero-null`, `round-negative-half`, `round-epsilon` (`round(1.005, 2)` is 1.01) |
| `expr/lists.json` | `distinct-bracket-text` (O-12, reference: throws), `min-mixed` (5), `count-null-list` (0), `all-empty-true`, `sum-field-path` |
| `expr/dates.json` | `add-days-null` (O-14, reference `NaN-NaN-NaN`), `start-of-week-sunday`, `short-date-other-year` (`9 Nov 2025` under a 2026 clock), `parse-date-impossible` (`2/30/2026` is null), `parse-date-words` (O-15) |
| `expr/scope.json` | `var-default-missing`, `var-default-null` (O-2), `var-dollar-now` (O-6), `var-object-member` (O-6, `row.constructor`), `outer-one-level` |
| `runtime/derived.json` | `derived-same-row-order`, `derived-chain-depth-3`, `derived-chain-depth-4` (R-8), `derived-error-null`, `derived-reads-hidden-rows` (R-9) |
| `runtime/access.json` | `no-rules-visible-anonymous`, `role-only`, `when-error-hidden`, `union-of-rules`, `entity-param-hidden-not-found` |
| `runtime/steps.json` | `create-from-each`, `update-where-visible-only`, `step-sees-prior-step`, `created-row-hidden` (R-12), `bound-256-refuses`, `refusal-undoes-all`, `optional-input-skipped` (R-13), `where-error-drops-row` (R-7) |
| `runtime/notify.json` | `notify-per-row`, `recipients-dedup-trim`, `recipients-over-256`, `value-too-long`, `no-messages-on-refusal` |
| `runtime/order.json` | `rows-key-order` (R-3), `first-after-insert` |

## Versioning

The corpus is versioned with the contracts. A case's `contract` names the section it
tests. Changing an expected value is a contract change, reviewed as one, with a
`CHANGELOG.md` entry. Adding a case is not. Cases are never deleted; a withdrawn case is
marked `withdrawn` with the reason.
