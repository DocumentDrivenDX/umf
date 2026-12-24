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
{"kind": "operation", "id": "unique within the file", "operation": "codegen/inspectActions", "input": {},
 "resources": {"coreSchema": "spec/core/schema.json"}, "expect": {}}
```

The loop sends `{"op": operation, ...input, "resources": {...}}` to the shared request dispatch. `resources` maps each
resource name to a repository-relative JSON file the loop reads. A file may carry a top-level `resources` member that
its cases inherit unless they declare their own. `expect` holds exactly one of:

- `{"result": value}`: the operation succeeded and its decoded result equals `value`. Objects compare without
  regard to member order; arrays compare in order.
- `{"codes": ["CODE", ...]}`: the codes of the operation's diagnostics, in order.
- `{"diagnostics": [{"code": "CODE", "path": "/pointer"}, ...]}`: the diagnostics themselves, in order and in
  number. Each expected entry names the members to compare; members it leaves out are not compared.

The diagnostics of an operation are its error (`code` and `path` from the error envelope), or the array found in
its result at `expect.at`, a JSON pointer that defaults to `/diagnostics`. A codegen result wrapped as
`{ok, result}` uses `"at": "/result/diagnostics"`. If nothing is found there, the list is empty.

## Database case

```json
{"kind": "database", "id": "...", "setup": ["sql"], "teardown": ["sql"],
 "statements": [{"sql": "...", "params": [], "role": "r", "settings": {"a.b": "c"},
                 "session": "main", "observe": "name", "logged": true}],
 "expect": {}}
```

Only the database harness runs these; the generic loops skip them. The harness (`scripts/db-harness/run.py
--dsn ... --corpus <dir>`) runs the statements in order.

- **Sessions.** Each `session` name (default `main`) is its own connection and transaction, opened when first used
  and rolled back at the end. `setup` and `teardown` are plain statements run on a separate autocommit connection
  before and after the case; `teardown` always runs. Use them when a case needs committed state.
- **Concurrent steps.** A statement entry of the form `{"concurrent": [statement, ...]}` runs its members at the
  same time, each on its own distinct session, and waits for all of them before the next entry.
- **Context.** `role` is applied with `SET LOCAL ROLE` and each `settings` entry with `set_config(..., true)`
  before that statement.
- **Observation.** The last statement is always observed, as the case's final outcome. A statement with `observe`
  is also recorded under that name. An outcome is `{"rows": [...]}` or `{"failure": {"sqlstate", "constraint",
  "message"}}`. A statement that fails without being observed or last stops the case. Values that are not JSON
  render as text, so cast them in the statement.
- **Statement log.** The `sql` of each statement marked `logged` is appended to the log, in declaration order.

`expect` combines any of these members:

- `rows`, `failure` or `result` (exactly one of them) for the final outcome. `rows` is the list of rows, in order
  unless `"unordered": true`. `failure` names the members of the failure that must match; members left out are
  not compared. `result` is the raw-result oracle: the one column of the one row, compared as a JSON value.
- `steps`: an object from an `observe` name to an outcome expectation of the same three forms.
- `log`: the exact list of logged statements.

## Verdict

`fixtures/compare` takes `{"case": case, "observed": observed}`. For an operation case `observed` is the response
envelope text; for a database case it is the final outcome plus `steps` and `log` when present. It returns
`{"pass": bool, "differences": [{"path": "/json/pointer", "expected": v, "observed": v}]}`.
A malformed case refuses with `FIXTURE_CASE` and a malformed observation with `FIXTURE_OBSERVED`.

`fixtures/fixtures-selftest/` tests the comparison with itself: its operation cases call `fixtures/compare`.
Its `database.cases.json` is for the harness.

## Read-set fixtures

`fixtures/read-sets/` and `fixtures/failures/classify-cases.cases.json` hold the CONTRACT-090 cases.

- **Operation cases** (`readSets/admit`, `readSets/decode`, `readSets/decodeCursor`, `readSets/encodeCursor`,
  `failures/classify`) run in the three generic loops. Their expectations are reviewed data: a refusal is
  `expect.diagnostics` as `[{code, path}]`, a success is `expect.result`.
- **Database cases** carry the raw-result oracle of the one lowered statement. A statement has a `lowered` member
  (`module`, `readSet`, `inputs`, optional `continue`) in place of `sql`, because the lowering is a separate
  deliverable, and the harness installs the file's `model` and `rows` first. A statement with an `action` member
  names a step the harness performs (committing a migration). These oracles are unverified: they come from a
  reviewed simulation of the contract, not from PostgreSQL, and stay provisional until the database gate has run
  and compared the raw results. A difference is resolved by correcting the oracle or the contract.
- **Collation.** Ordering and cursor comparison are by the database's collation. The lowering pins one collation
  for string ordering Fields and uses it in the `ORDER BY` and in the cursor predicate; the fixtures use ASCII
  values that sort the same under any collation.
