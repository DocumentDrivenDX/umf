# Fixture files

A fixture file is JSON named `*.cases.json`. Every interface runs the same files through one generic loop:
`crates/umf-core-wire/tests/fixtures_corpus.rs` (Rust), `python/tests/test_fixtures_corpus.py` with
`scripts/db-harness/umf_fixture_loop.py` (the Python wheel) and `tests/fixtures-corpus.test.ts` (Bun over
WebAssembly). A loop reads the files, calls each operation case's operation through its interface and sends the
response to the core operation `fixtures/compare`. The comparison lives only in the core.

```json
{"profile": "umf.fixtures/1", "corpus": "name", "version": "1", "cases": []}
```

## Operation case

```json
{"kind": "operation", "id": "unique within the file", "operation": "fixtures/compare", "input": {}, "expect": {}}
```

The loop sends `{"op": operation, ...input}` to the shared request dispatch. `expect` holds exactly one of:

- `{"result": value}`: the operation succeeded and its decoded result equals `value`. Objects compare without
  regard to member order; arrays compare in order.
- `{"codes": ["CODE", ...]}`: the operation's error code, or the `code` of each entry in the `diagnostics` array
  of its result, equals this list in order.

## Database case

```json
{"kind": "database", "id": "...", "statements": [{"sql": "...", "params": [], "role": "r", "settings": {"a.b": "c"}}],
 "expect": {}}
```

Only the database harness runs these; the generic loops skip them. The harness (`scripts/db-harness/run.py
--dsn ... --corpus <dir>`) runs the statements in order inside one transaction that it rolls back. It applies
`role` with `SET LOCAL ROLE` and each `settings` entry with `set_config(..., true)` before that statement. A
failure in any statement but the last stops the case. The last statement is observed. Values that are not JSON
render as text, so cast them in the statement. `expect` holds exactly one of:

- `{"rows": [{"column": value}], "unordered": false}`: the rows, in order unless `unordered` is true.
- `{"failure": {"sqlstate": "23505", "constraint": "name", "message": "text"}}`: every member given must equal
  the observed native failure. Members left out are not compared.

## Verdict

`fixtures/compare` takes `{"case": case, "observed": observed}`. For an operation case `observed` is the response
envelope text; for a database case it is `{"rows": [...]}` or `{"failure": {...}}`. It returns
`{"pass": bool, "differences": [{"path": "/json/pointer", "expected": v, "observed": v}]}`.
A malformed case refuses with `FIXTURE_CASE` and a malformed observation with `FIXTURE_OBSERVED`.

`fixtures/fixtures-selftest/` tests the comparison with itself: its operation cases call `fixtures/compare`.
Its `database.cases.json` is for the harness.
