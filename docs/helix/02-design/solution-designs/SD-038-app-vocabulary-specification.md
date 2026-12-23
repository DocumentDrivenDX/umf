---
ddx:
  id: SD-038
  type: solution-design
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: ADR-006
      kind: informed_by
    - id: ADR-009
      kind: informed_by
    - id: CONTRACT-081
      kind: informed_by
    - id: CONTRACT-087
      kind: informed_by
    - id: CONTRACT-091
      kind: informed_by
    - id: CONTRACT-092
      kind: informed_by
    - id: CONTRACT-093
      kind: informed_by
    - id: CONTRACT-911
      kind: informed_by
---

# SD-038: Specifying and lowering the app vocabulary

**Status:** proposed, for the owner's review. Design only: no code, schema or fixture
is added. The decision is [ADR-009](../adr/ADR-009-app-vocabulary-in-umf.md). The rules
are [CONTRACT-091](../contracts/CONTRACT-091-app-expression-language.md) (expressions),
[CONTRACT-092](../contracts/CONTRACT-092-app-lowering-and-interpretation.md) (the
functions) and [CONTRACT-093](../contracts/CONTRACT-093-app-conformance-corpus.md)
(the corpus).

This design follows [ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md): one Rust core of pure functions, one
interface per language, the host doing all execution. It does not restate those rules.
It adds only what is specific to `umf.app`.

## 1. The terms

| Term | Meaning |
| --- | --- |
| The studio | The app builder that registers `umf.app`, `umf.ux` and `umf.connect` today and runs them in JavaScript |
| App document | A UMF document whose `umf.app` extension describes an app |
| Host | The server process that serves an app to people. It runs Python only and calls UMF through the Python interface |
| Lowering | Turning a construct into UMF's native forms (row rules, `tx/2` actions, read sets), so that the database decides |
| Interpreter | The `umf-app` crate: the pure functions of CONTRACT-092 |

## 2. The problem

An app document is declarative, but nobody has written down what it declares. Its only
definition is the studio's JavaScript, so a Python host cannot serve it, and nothing
can check that two readings agree.

**Evidence.** Read from the studio's repository at commit `704c79c` and from UMF `main`
at `460c8dbf`.

- **The meaning is code.** `expr.mjs` (310 lines), `engine.mjs` (590), `steps.mjs`
  (107), `model.mjs` (161), `checks.mjs` (118), `notify.mjs` (84), and the `umf.app`
  half of `semantics.mjs` (788 lines with `umf.ux`). The package files carry one
  paragraph of prose each.
- **The corpus is thin.** There is one example app (`timesheets.umf.json`, 284 KB).
  It has 85 derived values, 25 access rules, 27 actions and 7 checks with 54 steps.
  All 27 actions are `graph-write` recipes; there are no action steps or data steps.
  One studio test of 14 assertions covers the parsing operators.
- **The studio's two stores disagree.** In memory, rows come in insertion order. In
  PostgreSQL they come `ORDER BY` the key under the database's collation.
- **Answers depend on the host.** When the studio's `expr.mjs` is evaluated on its own:
  - `{"var": "row.constructor"}` returns a JavaScript function;
  - `now` reads the host clock when none is given;
  - `parse-date` falls back to the host's parser and time zone;
  - keys are minted from the time and a random number.
- **Answers look wrong.** Some examples:
  - `add-days` of null is `NaN-NaN-NaN`;
  - `null < 5` is true;
  - `"10" > "9"` is false;
  - NaN crosses JSON as null;
  - derived values stop after three passes with no diagnostic.
- **Visibility is computed after reading everything.** The engine reads every row,
  computes derived values over all of them, then filters. Its coercions also stop
  access rules from lowering to row rules: `"1.0" == 1` and `null < 5` have no
  equivalent in a SQL policy.
- **The studio asks for this move.** Its upstream proposal 6 asks UMF to own `umf.app`
  "with the studio as its first host and its test suite as the conformance tests".

## 3. The proposal

1. **UMF owns `umf.app`.** Its package and schema move to `spec/extensions/app/`, with
   the version raised to 0.2.0. `umf.ux` and `umf.connect` stay with the studio.
2. **One expression version, typed.** `umf.app.expr/2` keeps the studio's operators
   and replaces coercion with typed values and SQL null logic, so that its comparison
   and boolean subset means what CONTRACT-081's `Expr` means. UMF does not implement
   version 1. CONTRACT-091 lists each change (C-1 to C-14).
3. **The database decides; UMF lowers.** Access rules lower to row rules. Actions lower
   to `tx/2` actions: exact-key effects, `insert/1` and `assert`. The records a page
   shows lower to read sets. A construct that does not lower is refused by name
   (`APP_NOT_LOWERED`). There is no interpreted visibility and no strict mode.
4. **The interpreter is a pure crate.** `umf-app` holds the functions:
   `validate`, `evaluate`, `lower`, `bind`, `interpret`, `derive`, `samples` and
   `checks`. It sits outside `umf-core` and is shipped through the Python and
   TypeScript interfaces.
5. **The preview uses the same path.** The browser preview runs the lowered row rules
   and `tx/2` actions on the shared in-memory reference store. Visibility and writes
   therefore have one meaning on the host and in the preview.
6. **Checks are fixtures.** `app.checks` turns a document's checks into fixtures for
   the shared runner.

## 4. What is cut, and who owns it instead

| Cut from this design | Now |
| --- | --- |
| The snapshot over every row of every record | The host serves read sets as the person. `app.derive` computes derived values on the response |
| Interpreted visibility, and strict mode | Row rules only, natively and in the reference store |
| Interpreted actions returning keyed writes for the host to apply | `app.lower` returns `tx/2` actions. The host runs Weft's statements for them, the one write path |
| The key source inside UMF | The host mints keys and passes them to `app.bind` |
| The `umf.app` memory store | The shared in-memory reference store |
| Action steps, data steps, notify, batches of runs, `umf.connect` handlers | Not in this version. The studio keeps its JavaScript for them until a later version specifies and lowers them |
| Per-language adapters that compare for themselves, and differential runs between interfaces | The shared runner. Only the run against the studio's JavaScript remains, until that code is deleted |
| The NaN and missing-value tokens | Gone: version 2 has no NaN, and a missing value is null |
| Two versions of the language side by side | One version |
| The open-behaviour lists O-1 to O-17 and R-1 to R-18 | Answered as the change lists C-1 to C-14 and D-1 to D-11, which the owner accepts as one list (section 8) |
| The rule, its deviations, the Go risks, and the Node addon, `tx/2` executor and reference-executor questions | The shared interface ADR |

## 5. The boundary with UMF actions and the host

| Construct | Lowered to | Owner of execution |
| --- | --- | --- |
| Access rules | `memberOfRole`, `owner`, `via`/`related`, and SD-035's `where` and `memberIn` | The database's row policies |
| Recipe effects | `tx/2` exact-key effects and `insert/1` | The host, running Weft's statement program |
| Preconditions | `tx/2` `assert` carrying the failure code; hidden-row conditions as SD-035 refusal-coded constraints | The host and the database |
| Page data | SD-037 read sets, one per record shown, children per parent | The host |
| Derived values | Not lowered: `app.derive` over the read-set response | UMF function, called by the host |
| Outcome | `app.interpret` over the `tx/2` outcome or the core's classified failure | UMF function, called by the host |
| Checks | Fixtures for the shared runner, on the reference store | The runner; on a live database, the host's harness |

## 6. Alternatives rejected

| Alternative | Why not |
| --- | --- |
| A Python port of the JavaScript | Two readings of an unwritten vocabulary, forever |
| Keep the JavaScript's coercions as version 1 in Rust | They block lowering, and the installed base is one example app; the change report covers it |
| Interpret visibility and writes in UMF | Makes UMF an application runtime and a second write path |
| Compile everything, derived values included, to SQL | Derived values over related rows have no exact SQL form in this slice. They are computed on rows already read as the person |
| Fold the studio's steps into recipes now | No app in the corpus uses steps. They wait for their own version |

## 7. Compatibility and versioning

- Core document version 0.10.0 is unchanged.
- `umf.app` 0.2.0 and `umf.app.expr/2` are what UMF implements. The studio publishes
  0.1.0 and `/1` today, which UMF validates structurally and refuses to lower, naming
  the version.
- **Migration is the studio's.** The studio runs a migration that rewrites its
  documents to 0.2.0. Its reference adapter runs both versions on each document's
  samples and checks, and reports every value that differs, so that no meaning changes
  silently. The report has not been produced yet.
- The studio's diagnostic codes are kept. New codes are `EXPR_TYPE`,
  `APP_DERIVED_CYCLE`, `APP_KEY_COMPOSITE` and `APP_NOT_LOWERED`.
- `CHANGELOG.md` gets an `Unreleased` entry in each stage that ships code. This design
  adds none.

## 8. Questions for the owner

These are specific to `umf.app`. Shared questions are in ADR-010.

| Id | Question | Recommendation |
| --- | --- | --- |
| Q-1 | Accept the change lists C-1 to C-14 (CONTRACT-091) and D-1 to D-11 (CONTRACT-092) as one decision, before the contracts are normative? | Yes, after the studio's change report on the example app |
| Q-2 | Derived values see only the person's rows (D-2). Is that acceptable, or must some derived values summarise hidden rows through a declared read? | Accept D-2 for this version. Add a declared read as the batch role later, only if an app needs it |
| Q-3 | Uniqueness and other hidden-row preconditions become SD-035 refusal-coded constraints (D-3), declared in the document. Accept? | Yes. The studio's authoring agent writes the constraint when it writes such a precondition |
| Q-4 | Action steps, data steps and notify are left out of this version (D-11), so the studio keeps its JavaScript for them meanwhile. Accept? | Yes. The example app uses none, and steps need their own lowering to `sets/1` |
| Q-5 | UMF owns `umf.app` and leaves `umf.ux` and `umf.connect` with the studio? | Yes |

## 9. The smallest studio slice, and sizes

The studio's example app on a Python host needs these, in order. The dependencies'
sizes are taken from their designs, as the cross-design review re-estimated them.

| # | Work | Where | Size |
| --- | --- | --- | --- |
| 1 | The `where` row rule | SD-035 slice 1 | 1 week |
| 2 | `tx/2` as pure functions, with exact-key effects, `insert/1` and `assert` | SD-911, cut to that subset | 2 to 2.5 weeks |
| 3 | Weft's statement program for those effects | Weft | 1 to 1.5 weeks |
| 4 | Memberships and `memberIn`, fresh installs | SD-035 slice 2 | 2 to 3 weeks |
| 5 | Refusal codes and the failure classifier | SD-035 | 1 to 1.5 weeks |
| 6 | Read sets, children per parent | SD-037 | 4 to 5 weeks |
| 7 | The corpus from the studio's tests and example app, and the studio's reference adapter and change report | This design, UMF and the studio | 1.5 weeks |
| 8 | `umf-app`: `evaluate` and validation of `umf.app.expr/2` | This design | 2 weeks |
| 9 | `umf-app`: the package, `validate`, `samples`, `checks` | This design | 1 week |
| 10 | `umf-app`: `lower` for access, actions and read sets; `bind`; `interpret` | This design, after 1 to 6 | 2.5 to 3 weeks |
| 11 | `umf-app`: `derive` | This design | 1 week |
| 12 | The functions through the Python and TypeScript interfaces, and the corpus through both | This design | 1 week |
| 13 | The native gate (CONTRACT-093): the seven checks on PostgreSQL 18 and on Lakebase, as two people | The host | 1 week |
| 14 | The studio uses the TypeScript interface for previews and authoring of these members | The studio | 1.5 weeks |

- **Dependencies (1 to 6):** about 11 to 14.5 weeks, already in their own designs.
- **This design (7 to 12):** about 9 to 9.5 weeks. Items 7 to 9 and 11 can run beside
  the dependencies.
- **The gate (13):** about 1 week of the host's.
- **The studio (14):** about 1.5 weeks.

Steps, notify and data steps are a later version and are not sized. All sizes are
estimates from reading.

**Acceptance gate.** The design is not accepted until item 13 passes on both
databases.

## 10. Not verified

- No UMF code was written or run.
- The studio's tests were read, not run. Its `expr.mjs` was evaluated alone to confirm
  section 2.
- The example app's 25 access rules and 27 actions were not lowered one by one. That
  they all fit section 5 is an expectation, not a result.
- The effect of C-1 to C-14 and D-1 to D-11 on the example app is unknown until the
  studio's change report exists. Q-2's effect on what a team member sees is the
  largest unknown.
- The dependencies' sizes are other designs' estimates.
- Neither native gate run has been done.
