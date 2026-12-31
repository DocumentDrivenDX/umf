---
ddx:
  id: CONTRACT-091
  type: contract
  activity: design
  status: draft
  authoring:
    home: repo
  links:
    - id: SD-038
      kind: informed_by
    - id: ADR-009
      kind: informed_by
    - id: CONTRACT-065
      kind: references
    - id: CONTRACT-066
      kind: references
    - id: CONTRACT-081
      kind: references
    - id: CONTRACT-092
      kind: references
    - id: CONTRACT-093
      kind: references
---

# CONTRACT-091: App expression language `umf.app.expr/2`

**Profile:** `umf.app.expr/2`. **Status:** draft. The `umf-app` crate implements `app.evaluate` and the validation below (SD-038 slices A3); `app.parse`, `app.operators` and `app.serialize` are not built. The owner accepted the change list C-1 to C-14 on 2026-12-30 (SD-038 Q-1: "Accept both lists").
The contract is accepted under ADR-011 when a `Fixtures:` line stands under every
normative rule and its evidence passes.

This is one version of the language. It keeps the studio's JavaScript language
(`umf.app.expr/1`, defined only by `expr.mjs`) operator for operator, and replaces its
coercions with typed values and SQL null logic. Then the comparison and boolean subset
means what UMF's typed table `Expr` means ([CONTRACT-081](CONTRACT-081-table-lifecycle.md),
"Typed expressions and row rules"), and an access rule or precondition either lowers
exactly or is refused. UMF does not implement version 1. Every place where version 2
answers differently from the JavaScript is in "Changes from version 1".

Evaluation is a pure function: tree, scope, data, clock in; a value or an error code
out. Where it is evaluated, and with which scope and data, is in
[CONTRACT-092](CONTRACT-092-app-lowering-and-interpretation.md).

## Encoding

A rule is UMF's rule shape `{language, version, expression, references}`. `language`
MUST be `umf.app.expr` (else `EXPR_LANGUAGE`), `version` MUST be `"2"` (else
`EXPR_VERSION`), and `expression` holds one JSON text, the tree (else `EXPR_JSON`).
`references` is kept and not interpreted.

A tree is a literal (JSON string, number, boolean or `null`), an array of trees (a list
value), or an object with exactly one member, whose name is the operator. An operator's
arguments are its value when that is an array; `null` means none; any other value is one
argument. Any other object is `EXPR_INVALID`; an unknown operator is `EXPR_INVALID`.

## Values and types

| Type | Values | From |
| --- | --- | --- |
| null | `null` | Literals, missing paths, null fields |
| boolean | `true`, `false` | Literals, `boolean` fields |
| number | Exact decimals, at most 38 significant digits | JSON numbers without an exponent; `integer`, `decimal` fields. `float` fields are refused in this version **[change C-1]** |
| text | Unicode scalar values | JSON strings; `string`, `uuid` fields |
| date | A Gregorian date (CONTRACT-066) | `date` fields; text passed to a date operator, which must parse or the result is `EXPR_TYPE` |
| instant | An RFC 3339 exact instant (CONTRACT-065) | `timestamp` fields; `now` |
| list | Ordered items of any type | Array trees, `rows`, `related`, list operators |
| row | Field and derived-value names to values, plus `$key` and `$record` | `rows`, `related`, scope roots |

Field values carry their field's type. A literal's type is its JSON type. Where both
sides of an operator have types known from the document, a mismatch is reported at
validation (`EXPR_TYPE`); otherwise at evaluation.

## Null logic and truth

- Comparisons, arithmetic and `in` with a null operand give null.
- `and`, `or` and `not` are three-valued, as in SQL: `false and null` is false,
  `true and null` is null, `true or null` is true, `not null` is null.
- A condition **holds** only when it is `true`. `if`, `filter`, `count` with a
  condition, `some`, `all`, access `when` and preconditions use this. So `null` and
  `false` both fail a condition, as a SQL `WHERE` and a row policy do.
- `present(x)` is false for null, for `""` and for the empty list, and true otherwise.
  It never gives null.

## Text against a date

Comparing text with a date or an instant is a comparison of different types, so it is an
error (`EXPR_TYPE`) under C-3, accepted on 2026-12-30: `row.week_start == "2026-11-23"` is
`EXPR_TYPE`. This is a clarification of C-3, not a new decision. Text becomes a date only
through a date operator, which accepts text as the operator table says: `date` of text that
parses gives the date, and text that does not parse gives `EXPR_TYPE` (C-13).
`row.week_start == date("2026-11-23")` holds when the field is that date. `parse-date` is
the operator for written dates that may not parse, and gives null instead.

## Operators

Arity is `[min, max]`, `*` for no maximum, checked at validation.

### Scope and data

| Operator | Arity | Meaning |
| --- | --- | --- |
| `var` | 1–2 | A dotted path, which MUST be a literal text. The first part MUST be a root the context gives (CONTRACT-092 "Scopes"), else `EXPR_INVALID`. Later parts read a row member or a list index. A missing member gives null. With argument 1, a null result gives argument 1 **[change C-2]** |
| `rows` | 1–2 | The rows of the named record in the context's data, in ascending key order. With argument 1, the rows for which it holds, evaluated in item scope. No data in the context: `EXPR_SCOPE` |
| `related` | 1–2 | The rows related to the scope's `row` through the named relationship (id, or name from either end), in ascending key order, compared by key with the field's type. No `row`: empty. Filter as `rows` |

**Item scope.** Operators that evaluate an inner tree per item set `row` and `item` to
the item and `outer` to the enclosing `row`, one level only.

### Comparison and logic

| Operator | Arity | Meaning |
| --- | --- | --- |
| `==`, `!=` | 2 | Equal or not, within one type: numbers by value (`1.0 == 1`), text by code point, dates and instants by value, booleans. Different types: `EXPR_TYPE`. Lists and rows: `EXPR_TYPE` **[change C-3]** |
| `<`, `<=`, `>`, `>=` | 2 | Numbers, text (code point order), dates, instants. Other or mixed types: `EXPR_TYPE` **[change C-3]** |
| `and`, `or` | 1–* | Three-valued over booleans and null; left to right, stopping when decided. A non-boolean argument is `EXPR_TYPE` **[change C-4]** |
| `not` | 1 | Three-valued negation of a boolean |
| `if` | 3–* (odd) | Condition and value pairs, then an else value. The first condition that holds chooses; only the chosen value is evaluated |
| `in` | 2 | With a list: whether the value equals an item of the same type. With text: whether the first text is a substring of the second. Null operand: null **[change C-5]** |
| `present` | 1 | As "Null logic and truth" |

### Arithmetic and numbers

| Operator | Arity | Meaning |
| --- | --- | --- |
| `+`, `*` | 1–*, 2–* | Exact sum or product of numbers. Text or booleans: `EXPR_TYPE` **[change C-6]** |
| `-` | 1–2 | Negation, or difference |
| `/` | 2 | Exact quotient rounded half away from zero to 16 decimal places; division by zero gives null |
| `round` | 1–2 | Round to `n` places (default 0), half away from zero, as SQL `round(numeric)` **[change C-7]** |
| `number` | 1 | Text as people write numbers (white space and `$ € £ ¥ %` removed; parentheses negative; `1.234,50` and `12,5` decimal comma; other commas dropped), as a number, or null |
| `duration-hours` | 1 | `h:mm`, `h:mm:ss`, `1h 30m`, `90m`, `45 min`, `30s`, or `number`, as hours rounded to 4 places, or null |

### Lists

| Operator | Arity | Meaning |
| --- | --- | --- |
| `filter`, `map` | 2 | Items for which argument 1 holds; argument 1 for each item. A null list is empty |
| `sum` | 1–2 | Sum of the numbers, or of each item's field (literal text path) or of argument 1 in item scope. Nulls are skipped; empty is 0; other types `EXPR_TYPE` |
| `count` | 1–2 | Number of items, or of items for which argument 1 holds |
| `min`, `max` | 1–2 | Projected as `sum`; nulls and `""` skipped; all remaining of one comparable type, else `EXPR_TYPE`; empty is null **[change C-8]** |
| `some`, `all` | 2 | Whether argument 1 holds for some item, or for every item (`all` of empty is true) |
| `first`, `last` | 1 | First or last item; null when empty |
| `distinct` | 1 | Items without repeats by value equality, first kept; lists and rows by canonical JSON **[change C-9]** |
| `join` | 1–2 | Text of each non-null, non-empty item, joined by argument 1 (default `", "`) |
| `split` | 2 | Parts of the text, trimmed, empty parts dropped; null or `""` is empty |

### Text

| Operator | Arity | Meaning |
| --- | --- | --- |
| `cat` | 1–* | Concatenates the text of each argument: null as `""`; numbers in plain decimal notation without exponent or trailing zeros; booleans `true`/`false`; dates and instants as their text. Lists and rows: `EXPR_TYPE` **[change C-10]** |
| `coalesce` | 1–* | The first argument neither null nor `""`, else null |
| `lower` | 1 | Unicode default lower case; null stays null |
| `trim` | 1 | Removes leading and trailing Unicode `White_Space`; null stays null |

### Dates and times

| Operator | Arity | Meaning |
| --- | --- | --- |
| `today` | 0 | The clock's UTC date |
| `now` | 0 | The clock. No clock in the context: `EXPR_SCOPE` **[change C-11]** |
| `date` | 1 | The date part of an instant, or a date; text that parses as a date or an instant gives its date, other text is `EXPR_TYPE` **[change C-13]** |
| `month` | 1 | `YYYY-MM` text of a date or instant |
| `start-of-month`, `start-of-week` | 1 | The first day of the month, or the Monday on or before the date |
| `add-days` | 2 | The date `n` days later; `n` a whole number |
| `hours` | 2 | Hours from the first instant to the second, rounded to 2 places |
| `short-date` | 1 | `D Mon` in English, with ` YYYY` when the year is not the clock's |
| `parse-date` | 1–2 | A written date as a date: ISO dates and instants; `a/b/c`, `a.b.c`, `a-b-c` by `order` (`MDY` default, `DMY`, `YMD`; a 4-digit first part is the year; a 2-digit year is `20yy`). Anything else, or an impossible date, is null **[change C-12]** |

Null input gives null for every date operator. Text that is not a valid date or
instant gives `EXPR_TYPE` **[change C-13]**. All date arithmetic is UTC on the
proleptic Gregorian calendar. No host clock, time zone or locale takes part.

## The evaluate operation

`app/evaluate` takes `{rule, scope?, data?, clock?}` and returns `{value}` or `{diagnostics: [{code, path, message}]}`.
`path` is a pointer into the expression JSON, or into the request for a request fault (`INVALID`). `scope` maps each root
the caller gives (`user`, `app`, `row`, `params`) to a JSON value; those names are the roots `var` may start with, and
`row`, `item` and `outer` are also roots inside item scope. `data` is
`{records: {name: {key, types?, rows}}, relationships: [{id, name?, reverseName?, source, field, target}]}`: the rows of a
record, the field that is its key, the declared type of each `date` and `timestamp` field (a `float` field is `EXPR_TYPE`),
and the relationships by the source field that holds the target key. A row read from `data` carries `$record` and `$key`.
`related` by relationship id reads forward from the source record and backward from the target; by name it reads from the end
the name belongs to. An unknown record or relationship is `EXPR_INVALID`. `clock` is an RFC 3339 instant. Number literals in the expression text and the numbers the evaluation computes are exact decimals of at most 38 significant
digits, and the crate returns every digit. The shared transport reads a number result as binary64, so on every face a
wide number result must be returned as text (for example with `cat`), as the corpus does. Numbers in `scope` and `data`
cross the shared transport as JSON numbers that `umf_core` reads as binary64 (`Value::Number` is an `f64`), so they are
exact only to about 15 significant digits. Until a decimal carrier for the shared transport is specified, a decimal field
of more than about 15 significant digits is passed as text, and is text, not a number, in the evaluation. That carrier is an
open gap, tracked in ROADMAP.md and in SD-038 section 13.

The limits of "Errors and limits" (4,096 nodes, depth 64, 100,000 items in a list, 1 MiB of text, 1,000,000 operator
applications) are the only constants the crate holds, and it does not export them.

Fixtures: `fixtures/app/expr/*.cases.json` (CONTRACT-093).

## Parse, catalogue and serialiser

An authoring tool needs the tree, the operators and a writer, so that it keeps no second
parser **[G5]**. Three pure functions expose them, from the same tables as this contract:

- `app.parse` takes a rule and returns the typed tree, or the `EXPR_LANGUAGE`,
  `EXPR_VERSION`, `EXPR_JSON`, `EXPR_INVALID` and `EXPR_LIMIT` diagnostics with their
  paths. A node is `{op, args, path}`, `{lit, type, path}` or `{list, items, path}`, where
  `path` is a pointer into the expression JSON. It checks arity and roots, and type
  where the document gives it (`EXPR_TYPE`); it does not evaluate.
- `app.operators` returns the catalogue: for each operator its name, its group (the
  headings above), its arity `[min, max]`, its argument and result types, whether it is in
  the lowering subset, the contexts that give its roots, and a one-line meaning in English, for refusal text only.
  A tool builds its menus and its plain-words rendering from the tree and this list; the
  words themselves are the tool's.
- `app.serialize` takes a typed tree and returns the rule, in the canonical form: one
  compact JSON text, the argument array, or `null` when there are none, and no member besides
  the operator name. `app.parse(app.serialize(t))` is `t` without paths, and
  `app.serialize(app.parse(r))` is the canonical form of `r`.

## Lowering subset

These forms have the same meaning as CONTRACT-081's `Expr` for every input, so the
lowering in CONTRACT-092 may emit them: literals; `var` of a row field, `user.key`,
`user.roles`, or an input; `==`, `!=`, `<`, `<=`, `>`, `>=`; `and`, `or`, `not`; `in` with
a list of literals; `present` on a field; and, through relationships,
`some(related(r), …)` and `count(related(r), …)` compared with a literal. The widenings of CONTRACT-092 D-18 to D-22 add `params.<entity>.<field>` and its to-one
relationships, `in(<literal>, user.roles)`, checks over inputs alone, and the aggregate forms
of D-19. Every other
form is evaluated only by the interpreter (CONTRACT-092). `sum` and `count` over `rows`
filtered by equality, compared with a bound, are accepted for this subset with an
aggregate `assert` (CONTRACT-092 D-13, owner 2026-12-30), and are not in it until
CONTRACT-912 carries one.

## Errors and limits

| Code | When |
| --- | --- |
| `EXPR_LANGUAGE`, `EXPR_VERSION`, `EXPR_JSON` | Parsing |
| `EXPR_INVALID` | Shape, unknown operator, arity, even `if`, unknown root, non-literal path |
| `EXPR_TYPE` | Mismatched or unsupported types, at validation when known, else at evaluation |
| `EXPR_SCOPE` | `rows`, `related`, `now` or `today` without data or clock |
| `EXPR_LIMIT` | Over a limit below |

| Limit | Value (proposed) |
| --- | --- |
| Nodes in one tree | 4,096 |
| Nesting depth | 64 |
| Items in one list | 100,000 |
| One text value | 1 MiB of UTF-8 |
| Operator applications in one evaluation | 1,000,000 |

Evaluation stops at the first error. What an error means in each context is in
CONTRACT-092.

## Changes from version 1

The cases are in [CONTRACT-093](CONTRACT-093-app-conformance-corpus.md), in the fixture
format and runner of [ADR-010](../adr/ADR-010-pure-functions-one-interface-per-language.md) decision 4.


Each change replaces an answer of the studio's JavaScript, recorded in the corpus as a
`reference` value. The studio's reference adapter reports which values of the example
app change (CONTRACT-093); that report has not been produced yet.

| Id | Version 1 (the JavaScript) | Version 2 |
| --- | --- | --- |
| C-1 | All numbers are binary64: `0.1 + 0.2` is `0.30000000000000004` | Exact decimals; `float` fields refused until a later version |
| C-2 | `var` reads any member of the scope, including `$now` and JavaScript object members such as `constructor`; the default applies only to a missing path | Declared roots only, literal paths; the default applies to null |
| C-3 | `"1.0" == 1` is true; `"10" > "9"` is false (text order); `null < 5` is true (null as 0); lists are never equal | Same-type comparison; mixed types are `EXPR_TYPE`; null gives null |
| C-4 | `and`/`or` return an operand, coerced by truthiness (`[]` false, `0` false) | Booleans and null only |
| C-5 | `null in "a null b"` is true | Null |
| C-6 | `"abc" + 1` is NaN, which crosses JSON as null | `EXPR_TYPE`; no NaN exists |
| C-7 | `round(-2.5)` is `-2` (halves up, with an `EPSILON` nudge) | `-3`, half away from zero, as SQL |
| C-8 | `min`/`max` over mixed text and numbers ignore the text | `EXPR_TYPE` |
| C-9 | `distinct` throws on text such as `"[x"`, and parses JSON-looking text | Text is text |
| C-10 | `cat` of a row is `[object Object]`; numbers in ECMAScript notation | `EXPR_TYPE`; plain decimals |
| C-11 | `now` and `today` read the host clock when none is given | `EXPR_SCOPE` |
| C-12 | `parse-date` falls back to the host's date parser and time zone | Null |
| C-13 | `add-days` and `start-of-week` of an invalid date give the text `NaN-NaN-NaN` | `EXPR_TYPE` |
| C-14 | Row order is insertion order in memory and the database's collation in PostgreSQL | Ascending key, typed, text by code point |
