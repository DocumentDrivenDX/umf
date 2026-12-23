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
    - id: CONTRACT-066
      kind: references
    - id: CONTRACT-081
      kind: references
    - id: CONTRACT-092
      kind: references
    - id: CONTRACT-093
      kind: references
---

# CONTRACT-091: App expression language `umf.app.expr`

**Profile:** `umf.app.expr/1`. **Status:** proposed. Nothing in UMF implements it.
Today its only definition is the studio's JavaScript evaluator (`expr.mjs`). This
contract writes that behaviour down so that UMF's one Rust core can be built from it,
used through each language's interface (Python, TypeScript over WebAssembly, and Go
once it exists), and checked through every interface with the shared corpus in
[CONTRACT-093](CONTRACT-093-app-conformance-corpus.md). This contract is the authority,
not the Rust code and not the studio's JavaScript: where two of them disagree on a case
the contract does not settle, the contract has a bug, and it is fixed here first.
Where the JavaScript is nondeterministic or looks wrong, this contract does not choose.
It marks the case **[open]** and lists it in section "Open behaviour" with a
recommendation, for the owner to decide. [SD-038](../solution-designs/SD-038-app-vocabulary-specification.md)
explains why.

## Scope

This contract covers what an expression means: its encoding, its values, every
operator, the evaluation order, its errors and its limits. Where expressions are
evaluated, with which scope and with which data (derived values, access rules,
preconditions, steps, checks), is in [CONTRACT-092](CONTRACT-092-app-runtime-semantics.md).

It is not UMF's typed table `Expr` ([CONTRACT-081](CONTRACT-081-table-lifecycle.md),
"Typed expressions and row rules"). That language has no coercion and keeps SQL null
logic. This one coerces, and has its own null rules. A lowering from this language to
that one is allowed only where both give the same answer for every input. CONTRACT-092
section "Lowering" says where that holds.

## Encoding

A rule is UMF's rule shape `{language, version, expression, references}`:

- `language` MUST be `umf.app.expr`, else `EXPR_LANGUAGE`.
- `version` MUST be `"1"`, else `EXPR_VERSION`.
- `expression` is a string holding one JSON text, the expression tree, else `EXPR_JSON`.
- `references` is kept and not interpreted.

An expression tree is one of:

- a literal: a JSON string, number, boolean or `null`;
- an array of expressions, which evaluates to the array of their values;
- an operator object: a JSON object with exactly one member. The member's name is the
  operator, and its value holds the arguments.

An operator's arguments are its value when that value is an array. A `null` value means
no arguments. Any other value is one argument. So `{"var": "row.id"}` is
`{"var": ["row.id"]}`, and `{"today": null}` and `{"today": []}` both mean `today()`.

An object with zero or more than one member is invalid (`EXPR_INVALID`). The language
has no object literal. An unknown operator is invalid at validation and at evaluation
(`EXPR_OPERATOR`).

## Values

| Kind | Notes |
| --- | --- |
| null | Also produced when a path is missing (see `var`) |
| boolean | |
| number | IEEE 754 binary64. No integer or decimal kind **[open: O-1]** |
| text | A sequence of Unicode scalar values. Dates are text `YYYY-MM-DD`; instants are RFC 3339 text |
| list | Ordered; items are any value |
| row | A mapping from field and derived-value names to values, plus the members `$key` and `$record`. Rows come only from scope and from `rows`/`related` |

A missing value (JavaScript `undefined`) is not a separate kind. It is null, with one
exception: `var` with a default uses the default only when the path is missing, not
when the value at the path is null **[open: O-2]**.

### Coercions

These four functions are used by the operators below.

**truthy(v).** A list is truthy when it is not empty. Otherwise: null, `false`, `0`,
NaN and `""` are falsy; every other value is truthy.

**num(v).** A number is itself. Text that is not blank and parses as a JavaScript
`Number(text)` is that number. `true` is 1 and `false` is 0. Null is 0. Anything else
is NaN. JavaScript `Number(text)` accepts surrounding white space, a sign, decimals,
exponents, `0x`, `0o` and `0b` prefixes and `Infinity` **[open: O-3]**.

**norm(v).** Text matching `^-?\d+(\.\d+)?$` is converted to its number. Any other
value is unchanged. `==`, `!=` and `in` compare normalized values.

**text(v).** Null is `""`. A number is formatted by the ECMAScript `Number::toString`
algorithm (shortest round trip; `1e21` and above, and below `1e-6`, in exponent form;
NaN as `NaN`). Booleans are `true`/`false`. A list is its items' texts joined by `,`
(ECMAScript `Array.prototype.join`). A row is `[object Object]` **[open: O-4]**.

### Equality

`a == b` is true when `norm(a)` and `norm(b)` are the same kind and equal. Numbers
compare by IEEE equality, so NaN is never equal to itself. Text compares by code
points. Lists and rows compare by identity in the JavaScript, which means two equal
lists are not equal **[open: O-5]**. Null equals null.

## Operators

The arity column is `[min, max]`; `*` means no maximum. Arity is checked at validation
(`EXPR_INVALID`). The evaluator does not check it again, so an expression that skipped
validation gets the behaviour in the "Too few arguments" column.

### Data and scope

| Operator | Arity | Meaning |
| --- | --- | --- |
| `var` | 1–2 | Evaluates argument 0 to a path. Splits `text(path)` on `.` and walks the scope: each step reads a member of a row or scope object, or an index of a list. A missing member, or a step from null, gives missing. With argument 1, a missing result gives argument 1's value. Roots are listed in CONTRACT-092 section "Scopes" **[open: O-6]** |
| `rows` | 1–2 | The rows of the record named by argument 0 (record id or name), from the scope's data. With argument 1, keeps the rows for which argument 1 is truthy, evaluated with that row as the item scope. No data scope: `EXPR_SCOPE` |
| `related` | 1–2 | The rows related to the scope's `row` through the relationship named by argument 0 (relationship id, or name from either end). The many-to-one direction gives the zero or one target rows whose key equals the row's foreign key; the one-to-many direction gives the source rows whose foreign key equals the row's key. Keys compare as text. No `row`, or no such relationship: an empty list. Filter as `rows`. No data scope: `EXPR_SCOPE` |

**Item scope.** `filter`, `map`, `sum`, `min`, `max`, `count`, `some`, `all`, `rows` and
`related` evaluate an inner expression once per item. The inner scope is the outer
scope with `row` and `item` set to the item and `outer` set to the outer scope's `row`.
`outer` is one level only: inside two nested item scopes, `outer` is the middle row.

### Logic and comparison

| Operator | Arity | Meaning |
| --- | --- | --- |
| `==`, `!=` | 2 | Equality above, and its negation |
| `<`, `<=`, `>`, `>=` | 2 | When both values are text, compare by UTF-16 code units. Otherwise compare `num(a)` with `num(b)`; any NaN gives false. So `"10" > "9"` is false, and `null < 5` is true **[open: O-7]** |
| `and` | 1–* | Evaluates left to right. Returns the first falsy value, or the last value. Not coerced to boolean |
| `or` | 1–* | Evaluates left to right. Returns the first truthy value, or the last value |
| `not` | 1 | `!truthy(a)`, a boolean |
| `if` | 3–* (odd) | Pairs of condition and value, then an else value. Evaluates conditions in order and returns the value of the first truthy one, evaluating only that value; otherwise the else value. An even count is invalid; unvalidated, the missing else is null |
| `in` | 2 | When argument 1 is a list: whether `norm(a)` equals the `norm` of some item, by the equality above except that NaN is found in a list holding NaN (ECMAScript `SameValueZero`). When it is text: whether `text(a)` is a substring, so `null` is found in `"a null b"` **[open: O-8]**. Otherwise false |
| `present` | 1 | False for null, `""` and the empty list; true otherwise. `0` and `false` are present |

### Arithmetic

| Operator | Arity | Meaning |
| --- | --- | --- |
| `+` | 1–* | `0 + num(a) + num(b) …`, left to right |
| `-` | 1–2 | One argument: `-num(a)`. Two: `num(a) - num(b)` |
| `*` | 2–* | `1 * num(a) * num(b) …`, left to right |
| `/` | 2 | When `num(b)` is 0, null. Otherwise `num(a) / num(b)` |
| `round` | 1–2 | With `p = 10^num(n)` (`n` defaults to 0): `floor((num(a) + 2^-52) * p + 0.5) / p`, which is JavaScript `Math.round((a + Number.EPSILON) * p) / p`. Halves round up, so `-2.5` gives `-2` **[open: O-9]** |
| `number` | 1 | Text as people write numbers: removes white space and `$ € £ ¥ %`; parentheses make it negative; `1.234,50` and `12,5` use a decimal comma; otherwise commas are dropped. Null when not a number, for null and for booleans. `"15%"` is 15 |
| `duration-hours` | 1 | A length of time as decimal hours, rounded to 4 places: `h:mm`, `h:mm:ss`, `1h 30m`, `90m`, `45 min`, `30s`, or a number by `number`. Null when not one |

Arithmetic on a value that is not a number gives NaN, which JSON cannot carry. A result
crossing an interface or a fixture MUST be shown as the token `{"$nan": true}`, not as
null **[open: O-10]**.

### Lists

| Operator | Arity | Meaning |
| --- | --- | --- |
| `filter` | 2 | Items for which argument 1 is truthy (item scope). A null list is empty |
| `map` | 2 | Argument 1 evaluated for each item (item scope) |
| `sum` | 1–2 | Sum of `num` of each item, or of each item's field when argument 1 is text (a dotted path read from the item), or of argument 1 evaluated in item scope. Empty: 0 |
| `count` | 1–2 | Number of items; with argument 1, of items for which it is truthy. Null list: 0 |
| `min`, `max` | 1–2 | Projects as `sum`, then drops null and `""`. When every remaining value is text that `Number` cannot parse, compares them as text. Otherwise the smallest or largest `num` that is not NaN, or null when none **[open: O-11]** |
| `some`, `all` | 2 | Whether argument 1 holds for some item, or every item. `all` of an empty list is true |
| `first`, `last` | 1 | First or last item; null when the list is empty or the value is not a list |
| `distinct` | 1 | Items without repeats, first occurrence kept. Lists and rows compare by their JSON text. A text item starting with `[` or `{` is parsed as JSON, which throws for text that is not JSON **[open: O-12]** |
| `join` | 1–2 | Drops null and `""`, then joins `text` of each item with argument 1 (default `", "`) |
| `split` | 2 | Splits `text(a)` on `text(b)`, trims each part and drops empty parts. Null or `""`: an empty list |

### Text

| Operator | Arity | Meaning |
| --- | --- | --- |
| `cat` | 1–* | Concatenates `text` of each argument |
| `coalesce` | 1–* | The first argument that is neither null nor `""`, else null. Evaluates in order and stops |
| `lower` | 1 | Unicode lower case of `text(a)` (ECMAScript `toLowerCase`, locale independent). Null stays null |
| `trim` | 1 | ECMAScript `trim` of `text(a)`. Null stays null |

### Dates and times

Dates are text `YYYY-MM-DD`. All date arithmetic is in UTC on the proleptic Gregorian
calendar, matching [CONTRACT-066](CONTRACT-066-gregorian-date-operations.md) for valid
dates. No host time zone or locale takes part, except where marked.

| Operator | Arity | Meaning |
| --- | --- | --- |
| `today` | 0 | The first 10 characters of the scope's clock |
| `now` | 0 | The scope's clock, an RFC 3339 instant. With no clock the JavaScript reads the host's clock **[open: O-13]** |
| `date` | 1 | The first 10 characters of `text(a)`. Null stays null. Not validated |
| `month` | 1 | The first 7 characters. Null and `""` give null |
| `start-of-month` | 1 | The first 7 characters followed by `-01` |
| `add-days` | 2 | The date `num(n)` days after `a`. An invalid `a` gives the text `NaN-NaN-NaN` **[open: O-14]** |
| `start-of-week` | 1 | The Monday on or before `a`. Invalid as `add-days` |
| `hours` | 2 | `(b - a)` in hours, rounded to 2 places, for instants or dates. Invalid input gives NaN |
| `short-date` | 1 | `D Mon` (English month abbreviation, no leading zero), with ` YYYY` added when the year differs from the clock's year. Null and `""` give null |
| `parse-date` | 1–2 | A written date as `YYYY-MM-DD`. ISO dates and instants keep their first 10 characters. `a/b/c`, `a.b.c` and `a-b-c` read by `order` (`MDY` default, `DMY`, `YMD`; a 4-digit first part is always the year; a 2-digit year is `20yy`); an impossible date is null. Anything else goes to the host's date parser and its local time zone **[open: O-15]** |

## Evaluation

- **Order.** Arguments are evaluated left to right, and only when the operator reads
  them. `and`, `or`, `if` and `coalesce` stop early. Every other operator evaluates
  all its arguments.
- **No side effects.** An expression reads its scope and its data. It cannot write,
  loop without bound, call out, or read anything else. It always terminates.
- **Determinism.** Given the same tree, scope, data, clock and data order, two
  conforming evaluators MUST give the same value, except for cases marked
  **[open: O-13]** and **[open: O-15]**, which read the host. The data order of
  `rows` and `related` is set in CONTRACT-092 **[open: O-16]**.

## Errors

| Code | When | Raised at |
| --- | --- | --- |
| `EXPR_LANGUAGE` | The rule names another language | Parsing |
| `EXPR_VERSION` | The rule names another version | Parsing |
| `EXPR_JSON` | `expression` is not JSON | Parsing |
| `EXPR_INVALID` | Unknown operator, wrong arity, even `if`, an object that is not one operator, or an unknown root in `var` | Validation |
| `EXPR_OPERATOR` | Unknown operator | Evaluation |
| `EXPR_SCOPE` | `rows` or `related` with no data scope | Evaluation |
| `EXPR_LIMIT` | A limit below is exceeded | Validation or evaluation (proposed) |

Validation reports a diagnostic with a JSON pointer into the tree. Evaluation stops at
the first error. What a caller does with an error (null, false, a refusal) depends on
where the expression is, and is in CONTRACT-092.

## Limits

The JavaScript has no limits except a 512-node budget when it prepares guards for
SQL. This contract proposes these, as **[open: O-17]**:

| Limit | Proposed value |
| --- | --- |
| Nodes in one expression tree | 4,096 |
| Nesting depth | 64 |
| Items in one list value | 100,000 |
| Length of one text value | 1 MiB of UTF-8 |
| Operator applications in one evaluation | 1,000,000 |

Exceeding a limit is `EXPR_LIMIT`. Limits are part of the profile, so a host may not
raise them silently.

## Open behaviour

Each item is a place where the JavaScript is nondeterministic, surprising, or
inconsistent with the rest of the language. Each recommendation is a proposal for the
owner; SD-038 section 7 says how decisions apply to versions. Nothing is decided.

| Id | Behaviour today | Recommendation |
| --- | --- | --- |
| O-1 | All numbers are binary64, so `0.1 + 0.2` is `0.30000000000000004`, and money is summed inexactly | Keep binary64 in `/1` for parity. Consider exact decimals in `/2` |
| O-2 | `var` default applies only to a missing path, not to null | Keep, and test both |
| O-3 | `num` accepts `0x10`, `1e3`, `Infinity` and padded text | Keep `num` as is in `/1`; `norm` and `num` disagree on `"1e3"`, so write the case down |
| O-4 | `text` of a row is `[object Object]` | Refuse with `EXPR_INVALID` at evaluation in `/2`; keep in `/1` |
| O-5 | Lists and rows are never `==` | Keep in `/1` |
| O-6 | `var` reads any member of the scope, including `$now`, `$rows`, `$related` and JavaScript object members such as `constructor`. The studio's own test reads `$now` | Allow exactly the named roots of CONTRACT-092, and `$now` as a read-only alias of `now`. Refuse every other `$` root and every path step naming a member that is not data |
| O-7 | Number text compares as text when both sides are text: `"10" > "9"` is false; null compares as 0 | Keep in `/1`; add a validation warning when a comparison mixes a numeric field with text |
| O-8 | `in` on text converts null to `"null"` | Make `null in text` false |
| O-9 | `round` rounds halves up, so negative halves move toward zero; the `EPSILON` nudge changes some results | Keep exactly, since stored values depend on it |
| O-10 | NaN becomes null when sent as JSON, so a host cannot tell "not a number" from "nothing" | Carry NaN as a token across interfaces and fixtures |
| O-11 | `min`/`max` over mixed text and numbers ignore the text | Keep in `/1` |
| O-12 | `distinct` throws on text starting with `[` or `{` that is not JSON, and turns JSON-looking text into lists | Treat text as text; compare lists and rows by canonical JSON |
| O-13 | `now` and `today` read the host clock when the scope has none | Every caller supplies a clock; no clock is `EXPR_SCOPE` |
| O-14 | `add-days` and `start-of-week` on an invalid date give `NaN-NaN-NaN` | Give null |
| O-15 | `parse-date` falls back to the host's date parser and time zone | Remove the fallback (null), or fix it to a named grammar; the corpus records what the JavaScript gives today |
| O-16 | Row order differs between the studio's two stores: insertion order in memory, primary key order under the database's collation in PostgreSQL | Define order as ascending primary key by exact typed comparison (text by code point), in CONTRACT-092 |
| O-17 | No limits | Adopt the table above |
