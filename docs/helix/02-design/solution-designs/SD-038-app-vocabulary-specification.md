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
5. **A preview store, with no server.** The studio previews an app in WebAssembly,
   with no server, as the owner decided in ADR-010 decision 4. The `umf-app`
   WebAssembly package carries one in-memory store over sample rows, data in and data
   out: `app.preview` (CONTRACT-092, "The preview store"). It applies the same lowered
   row rules and `tx/2` actions to rows passed in, and returns rows. It is never a
   host's store, and no conformance result depends on it.
6. **Checks are database cases.** `app.checks` turns a document's checks into cases of
   ADR-010's fixture format, each with its declared outcomes. ADR-010's test-only
   database harness runs them (CONTRACT-093).
7. **Team creation is a host operation, with two audiences.** As SD-035 states, the
   team row is inserted as the person and the creator's admin row under the batch
   audience, in one transaction the host owns (ADR-010 decision 1). `app.lower` marks
   that insert `bootstrap` (CONTRACT-092, "Actions").

## 4. What is cut, and who owns it instead

| Cut from this design | Now |
| --- | --- |
| The snapshot over every row of every record | The host serves read sets as the person. `app.derive` computes derived values on the response |
| Interpreted visibility, and strict mode | Row rules only, enforced by the database |
| Interpreted actions returning keyed writes for the host to apply | `app.lower` returns `tx/2` actions. The host runs Weft's statements for them, the one write path |
| The key source inside UMF | The host mints keys and passes them to `app.bind` |
| The `umf.app` memory store, with its own visibility and write logic | `app.preview`: the lowered row rules and `tx/2` actions over sample rows, for preview only |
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
| Outcome | `app.interpret` over the `tx/2` outcome or the shared classifier's result (ADR-010 decision 4) | UMF function, called by the host; the host retries on `RETRY` |
| Checks | Database cases with declared outcomes | ADR-010's database harness: in CI on PostgreSQL 18, and the host's gate runs (ADR-010 decision 4) |
| Preview | `app.preview` over sample rows | UMF function, in the studio's WebAssembly package |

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

This is the one question specific to `umf.app`. Shared questions are in ADR-010.

**Q-1.** Asked once the studio's change report on the example app exists (track A,
A7). UMF will run the studio's app language and app behaviour itself. To do that
safely, it changes two sets of behaviour, and the change report shows which screens
and numbers change. Accept both lists, as one decision?

1. **The expression fixes, C-1 to C-14 (CONTRACT-091).** Edge cases in formulas stop
   following JavaScript and follow plain rules: mixed text and numbers are an error
   instead of a guess, halves round as SQL does, decimals are exact, dates never fall
   back to the host's clock or time zone, and rows sort by key.
   *Cost:* a formula that relied on a JavaScript quirk gives a different answer or an
   error, and the report lists each one. `float` fields are refused until a later
   version.
2. **The behaviour changes, D-1 to D-11 (CONTRACT-092).** These are what a person
   sees: a record with no access rules is visible to nobody (D-1); totals and other
   derived values count only the rows the person may see (D-2); a refusal no longer
   reveals that a hidden row exists (D-3); composite keys are refused (D-9) and the
   host mints keys (D-10); action steps, data steps, notify and batches are not in
   this version (D-11).
   *Cost:* apps add access rules where they had none. Dashboards that summarised other
   people's rows show smaller numbers; a declared batch read can be added later, only
   if an app needs it. Apps that use steps or notify lose them until a later version.

*Recommendation:* yes. The alternative keeps today's behaviour, which leaks hidden
rows and cannot run inside the database.

Decided elsewhere, not asked again:

- The slice order, read-only screen first: ADR-010, "Order of work", and its decided
  question 2.
- Who runs the database gates: the host's workers, with UMF's harness (ADR-010
  decision 4).
- A preview with no server, and its store: ADR-010 decision 4.
- The crate: ADR-010 decision 5. UMF owns `umf.app` and leaves `umf.ux` and
  `umf.connect` with the studio: ADR-009 decision 1.
- Hidden-row preconditions become SD-035 refusal-coded constraints (D-3), written by
  the studio's authoring agent with the precondition: the authors' choice.

## 9. The smallest studio slice, and sizes

The order is ADR-010's: first a read-only declared app screen, a page of the example
app served by a Python host as the signed person with its derived values; then writes.
The read-only screen runs on two lanes: SD-035 (the `where` rule first, then
memberships and refusal codes), and SD-037 read sets with the interpreter. The
dependencies' sizes are taken from their designs, as the cross-design review
re-estimated them. Read sets are SD-037's design, which reaches `main` with its own
pull request; this design references it and does not restate it.

**Track A, the read-only screen.**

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
| A9 | Memberships and `memberIn`, fresh installs | SD-035 slice 2 | 2 to 3 weeks |
| A10 | Refusal codes, mapped to ADR-010's classifier | SD-035 | 1 to 1.5 weeks |
| A11 | `app.preview` for reads: sample rows, the lowered select rules, read sets | This design | 2 weeks |

- **Calendar:** about 6 to 8 weeks. The SD-035 lane is A1, A9 and A10, 4 to 5.5 weeks.
  The other lane is A2 beside A3, A4, A6, A7 and A11, then A5 and A8.
- **Effort:** 8 to 10.5 weeks of dependencies and 9.5 to 10 weeks of this design.

**Track B, writes and checks.** It follows track A.

| # | Work | Where | Size |
| --- | --- | --- | --- |
| B1 | `tx/2` as pure functions, with exact-key effects, `insert/1` and `assert` | SD-911, cut to that subset | 2 to 2.5 weeks |
| B2 | Weft's statement program for those effects | Weft | 1 to 1.5 weeks |
| B3 | `umf-app`: `lower` for actions, `bind`, `interpret`, and team creation's `bootstrap` mark | This design, after B1 | 1.5 to 2 weeks |
| B4 | `umf-app`: `samples`, `checks`, and their database cases in ADR-010's harness, in CI on PostgreSQL 18 | This design | 1.5 weeks |
| B5 | `app.preview` for writes: exact-key effects, `insert/1` and `assert`, one invocation at a time | This design | 1.5 to 2 weeks |
| B6 | The database gates (CONTRACT-093, ADR-010 decision 4) | The host's workers | 1 week |
| B7 | The studio uses the TypeScript interface for preview and authoring of these members | The studio | 1.5 weeks |

- **Effort:** 3 to 4 weeks of dependencies, 4.5 to 5.5 weeks of this design, 1 week
  of the host's and 1.5 weeks of the studio's.

**Sized in ADR-010, not here.** The one dispatch to the wheel and the WebAssembly
package, the comparison function and each generic loop: about two weeks, before any
fixture runs.

Steps, notify and data steps are a later version and are not sized. All sizes are
estimates from reading.

**What starts now, and what Q-1 gates.** Track A's A3 to A8 and A11 may be built now,
under the draft contracts, to produce the change report; its dependencies A1, A2, A9
and A10 are their own designs' work. The owner's answer to Q-1 gates two things:
accepting CONTRACT-091 and CONTRACT-092, and starting track B. Acceptance itself
follows ADR-011, once that ADR is accepted: a `Fixtures:` line under every normative
rule, the gates of B6 as evidence (ADR-010 decision 4), and the owner's approval.
`umf.app` 0.2.0 becomes selectable only after those gates pass.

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
- Neither database gate run has been done.
- Nothing here is tested by CI; every rule is a proposal until its fixtures exist.
