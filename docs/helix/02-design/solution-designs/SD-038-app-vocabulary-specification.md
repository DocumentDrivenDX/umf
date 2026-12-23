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
5. **No in-memory store.** Checks and the studio's preview read through the lowered
   row rules on a PostgreSQL database: the host's, or a local one for authoring. This
   design does not depend on the shared in-memory reference store. Whether the
   preview must run without a server is the owner's question Q-3.
6. **Checks are database cases.** `app.checks` turns a document's checks into cases of
   the shared fixture format, each with its declared outcomes. One test-only harness in
   UMF's repository runs them on PostgreSQL 18 (CONTRACT-093).
7. **Team creation is a host operation, with two audiences.** As SD-035 states, the
   team row is inserted as the person and the creator's admin row under the batch
   audience, in one transaction the host owns. `app.lower` marks that insert `bootstrap`; it is not part of a single
   person's `tx/2` action (CONTRACT-092, "Actions").

## 4. What is cut, and who owns it instead

| Cut from this design | Now |
| --- | --- |
| The snapshot over every row of every record | The host serves read sets as the person. `app.derive` computes derived values on the response |
| Interpreted visibility, and strict mode | Row rules only, enforced by the database |
| Interpreted actions returning keyed writes for the host to apply | `app.lower` returns `tx/2` actions. The host runs Weft's statements for them, the one write path |
| The key source inside UMF | The host mints keys and passes them to `app.bind` |
| The `umf.app` memory store | A PostgreSQL database, through the lowered rules |
| Action steps, data steps, notify, batches of runs, `umf.connect` handlers | Not in this version. The studio keeps its JavaScript for them until a later version specifies and lowers them |
| Per-language adapters that compare for themselves, and differential runs between interfaces | The shared runner. Only the run against the studio's JavaScript remains, until that code is deleted |
| The NaN and missing-value tokens | Gone: version 2 has no NaN, and a missing value is null |
| Two versions of the language side by side | One version |
| The open-behaviour lists O-1 to O-17 and R-1 to R-18 | Answered as the change lists C-1 to C-14 and D-1 to D-11, which the owner accepts as one list (section 8) |
| The rule, its deviations, the Go risks, and the Node addon and `tx/2` executor questions | The shared interface ADR |

## 5. The boundary with UMF actions and the host

| Construct | Lowered to | Owner of execution |
| --- | --- | --- |
| Access rules | `memberOfRole`, `owner`, `via`/`related`, and SD-035's `where` and `memberIn` | The database's row policies |
| Recipe effects | `tx/2` exact-key effects and `insert/1` | The host, running Weft's statement program |
| Preconditions | `tx/2` `assert` carrying the failure code; hidden-row conditions as SD-035 refusal-coded constraints | The host and the database |
| Page data | SD-037 read sets, one per record shown, each one statement | The host |
| Derived values | Not lowered: `app.derive` over the read-set response | UMF function, called by the host |
| Outcome | `app.interpret` over the `tx/2` outcome or the shared classifier's name (`CONFLICT`, `RETRY`, `NATIVE_FAILURE`, ADR-010) | UMF function, called by the host; the host retries on `RETRY` |
| Checks | Database cases with declared outcomes | UMF's test-only harness, in CI on PostgreSQL 18; the host's workers on Lakebase |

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

These are specific to `umf.app`. The shared questions, among them when execution
moves out of `umf_access` and the promotion rule's own pull request, are in ADR-010.

| Id | Question | Recommendation |
| --- | --- | --- |
| Q-1 | Accept, as one decision after the studio's change report on the example app: the change lists C-1 to C-14 (CONTRACT-091) and D-1 to D-11 (CONTRACT-092); that derived values see only the person's rows (D-2); and that action steps, data steps and notify wait for a later version (D-11)? | Yes. Add a declared read under the batch role later, only if an app needs hidden rows summarised. Steps need their own lowering to `sets/1` |
| Q-2 | Build the read-only screen (track A, section 9) before writes (track B)? | Yes. It needs only SD-035's `where` and SD-037, and it gives the studio's change report a real host |
| Q-3 | Must the studio's preview run without a server, in WebAssembly alone? | No: preview on a local PostgreSQL. If yes, this design takes on the smallest data-in, data-out store, sized in section 9 |
| Q-4 | Who runs the native gate? | UMF's CI on PostgreSQL 18; the host's workers on PostgreSQL 18 and Lakebase with UMF's harness, attaching the log to the promotion pull request |

Decided, not asked: hidden-row preconditions become SD-035 refusal-coded constraints
(D-3), written by the studio's authoring agent with the precondition. UMF owns
`umf.app` and leaves `umf.ux` and `umf.connect` with the studio (ADR-009 decision 1;
the crate is ADR-010 decision 5).

## 9. The smallest studio slice, and sizes

The first slice is a read-only declared app screen: a page of the example app, served
by a Python host as the signed person, with its derived values. Writes follow. Each
track has two lanes that run side by side: the dependencies and `umf-app`. The
dependencies' sizes are taken from their designs, as the cross-design review
re-estimated them.

**Track A, the read-only screen.** The `where` rule comes first, because access
lowering and read sets both need it.

| # | Work | Where | Size |
| --- | --- | --- | --- |
| A1 | The `where` row rule | SD-035 slice 1 | 1 week |
| A2 | Read sets, one statement per read set | SD-037 | 4 to 5 weeks |
| A3 | `umf-app`: `evaluate` and validation of `umf.app.expr/2` | This design | 2 weeks |
| A4 | `umf-app`: the package, `validate` | This design | 1 week |
| A5 | `umf-app`: `lower` for access and read sets | This design, after A1 and A2 | 1.5 weeks |
| A6 | `umf-app`: `derive` | This design | 1 week |
| A7 | The corpus for A3 to A6, and the studio's reference adapter and change report | This design, UMF and the studio | 1.5 weeks |
| A8 | A3 to A6 through the Python and TypeScript interfaces | This design | 0.5 to 1 week |

- **Calendar:** about 6 to 8 weeks. The dependency lane is A1 then A2, 5 to 6 weeks.
  The `umf-app` lane is A3, A4, A6 and A7 meanwhile, then A5 and A8.
- **Effort:** 5 to 6 weeks of dependencies and 7.5 to 8 weeks of this design.

**Track B, writes and checks.** It starts when track A's dependency lane is free.

| # | Work | Where | Size |
| --- | --- | --- | --- |
| B1 | `tx/2` as pure functions, with exact-key effects, `insert/1` and `assert` | SD-911, cut to that subset | 2 to 2.5 weeks |
| B2 | Weft's statement program for those effects | Weft | 1 to 1.5 weeks |
| B3 | Memberships and `memberIn`, fresh installs, and the first membership row under the batch audience | SD-035 slice 2 | 2 to 3 weeks |
| B4 | Refusal codes, and the classifier's names | SD-035 and ADR-010 | 1 to 1.5 weeks |
| B5 | `umf-app`: `lower` for actions, `bind`, `interpret` | This design, after B1 and B4 | 1.5 to 2 weeks |
| B6 | `umf-app`: `samples`, `checks`, and the test-only database harness in CI on PostgreSQL 18 | This design | 1.5 weeks |
| B7 | The native gate on PostgreSQL 18 and on Lakebase (CONTRACT-093) | The host's workers | 1 week |
| B8 | The studio uses the TypeScript interface for authoring these members | The studio | 1.5 weeks |

- **Effort:** 6 to 8.5 weeks of dependencies, 3 to 3.5 weeks of this design, 1 week
  of the host's and 1.5 weeks of the studio's.

**Not sized here.** The shared parts of ADR-010 that both tracks use: the dispatch
through each interface, the fixture runner and the comparison function. They are sized
nowhere yet. If the owner answers yes to Q-3, this design also takes on the smallest
in-memory store: rows in and rows out, row rules of CONTRACT-091's lowering subset,
exact-key effects, `insert/1` and `assert`, one transaction at a time, with the same
database cases as its corpus. That is about 3 to 4 weeks more.

Steps, notify and data steps are a later version and are not sized. All sizes are
estimates from reading.

**Approval and promotion.** The build is approved once Q-1 is answered. CONTRACT-091 to
CONTRACT-093 become normative, and `umf.app` 0.2.0 becomes selectable, only after B7
passes on both databases.

## 10. Not verified

- No UMF code was written or run.
- The studio's tests were read, not run. Its `expr.mjs` was evaluated alone to confirm
  section 2.
- The example app's 25 access rules and 27 actions were not lowered one by one. That
  they all fit section 5 is an expectation, not a result.
- The effect of C-1 to C-14 and D-1 to D-11 on the example app is unknown until the
  studio's change report exists. D-2's effect on what a team member sees is the
  largest unknown.
- Whether the example app creates teams, and so needs the first membership row, was
  not checked action by action.
- The dependencies' sizes are other designs' estimates.
- Neither native gate run has been done.
