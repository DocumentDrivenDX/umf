# Fixture files

A fixture file is JSON named `*.cases.json`. Every interface runs the same files through one generic loop:
`crates/umf-core-wire/tests/fixtures_corpus.rs` (Rust), `python/tests/test_fixtures_corpus.py` with
`scripts/db-harness/umf_fixture_loop.py` (the Python wheel) and `tests/fixtures-corpus.test.ts` (Bun over
WebAssembly). A loop reads the files, calls each operation case's operation through its interface and sends the
response to the core operation `fixtures/compare`. The comparison lives only in the core. The Go interface (`bindings/core/go/fixtures_test.go`, run by
`scripts/go-interface.sh` with `UMF_FIXTURES_DIR`) is a fourth loop, over the JSON face, and writes the SHA-256 of every
result envelope. `fixtures/json-face/edge-cases.json` is not a `*.cases.json` file: it pins the JSON face's envelopes
for `-0`, the extreme doubles, depth 256 and 257, duplicate keys and lone surrogates, and is run by
`crates/umf-core-wire/tests/json_face_edge_cases.rs` and by Go.

```json
{"profile": "umf.fixtures/1", "corpus": "name", "version": "1", "cases": []}
```

## Operation case

```json
{"kind": "operation", "id": "unique within the file", "operation": "codegen/inspectActions", "input": {},
 "resources": {"coreSchema": "spec/core/schema.json"}, "expect": {}}
```

A case may also carry `section` (the contract section it tests), `change` (the id of the contract change it depends on) and
`reference` (the answer of the code the contract replaced); the comparison ignores them (CONTRACT-093).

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
`{ok, result}` uses `"at": "/result/diagnostics"`. If `at` is given and no array is found there, that is a difference; only the default may be absent.

### Binary64 cases

JSON cannot spell NaN or the infinities, so a case that needs one calls the core operation `fixtures/binary64`:
`{"bits": "<16 hex digits of the IEEE 754 value>", "place": "root" | "nested", "surface": "copy" | "json" | "yaml"}`.
The core builds the number (nested as `{"a": [number]}`) and sends it through the value copy or the plain JSON or
YAML writer. `copy` returns `{"bits"}`; the writers return `{"text"}`. `fixtures/core/binary64-boundary.cases.json`
states what CONTRACT-001 requires of each.

## Database case

```json
{"kind": "database", "id": "...", "setup": ["sql"], "teardown": ["sql"],
 "statements": [{"sql": "...", "params": [], "role": "r", "settings": {"a.b": "c"},
                 "session": "main", "observe": "name", "logged": true}],
 "expect": {}}
```

The comparison refuses a case, expectation, statement or observation that uses members outside this document (`FIXTURE_CASE`, `FIXTURE_OBSERVED`), and `targets` must be an array of strings. Only the database harness runs these; the generic loops skip them. The harness (`scripts/db-harness/run.py
--dsn ... --corpus <dir>`) runs the statements in order.

- **Sessions.** Each `session` name (default `main`) is its own connection and transaction, opened when first used
  and rolled back at the end. `setup` and `teardown` are plain statements run on a separate autocommit connection
  before and after the case; `teardown` always runs. Use them when a case needs committed state.
- **Concurrent steps.** A statement entry of the form `{"concurrent": [statement, ...]}` runs its members at the
  same time, each on its own distinct session, and waits for all of them before the next entry.
- **Context.** `role` is applied with `SET LOCAL ROLE` and each `settings` entry with `set_config(..., true)`
  for that statement only: the harness resets the role and every earlier setting before each statement.
- **Failures.** Each statement, including an `action`, runs inside a savepoint (an action that commits ends it), so an observed failure leaves the session usable for the
  next statement. A statement with `"commit": true` commits its session after it runs; use `teardown` to remove
  what it committed. A concurrent group is how two sessions race: members that block each other wait for the
  other's commit or lock.
- **Observation.** The last statement is always observed, as the case's final outcome. A statement with `observe`
  is also recorded under that name. An outcome is `{"rows": [...]}` or `{"failure": {"sqlstate", "constraint",
  "message"}}`. A statement that fails without being observed or last stops the case. Values that are not JSON
  render as text, so cast them in the statement.
- **Statement log.** The `sql` of each statement marked `logged` is appended to the log, in declaration order.

- **Targets.** A case may carry `"targets": ["postgresql"]` and then runs only when the harness is started with
  one of those targets (`--target`, default `postgresql`). A case without `targets` runs on every target. The
  harness prints `SKIP <case>: <reason>` for every case it leaves out and records it with a `skipped` reason in
  the `--log` file (`{corpora, target, server_version, results}`); a skipped case is never a pass, and a run in which no case ran fails. Operation cases have
  no targets: every interface runs them.

- **Installed model and rows.** A file may carry `model`, a list of SQL statements, and `rows`, an object from a
  table name (`schema.table`) to a list of row objects. The harness runs `model` and inserts `rows` on an
  autocommit connection once, before the first of that file's cases, and runs the file's `teardown` list right after the
  last of that file's cases, always, even after failures. Files are identified by their path relative to the corpus
  directory, so same-named files in different directories are separate. Cases see the committed state; their own sessions roll back. A JSON object or array in a row
  becomes a `jsonb` value.
- **Host plug points.** A statement carries `sql`, `lowered` or `action`.
  `lowered` is `{"module": ..., "readSet": ..., "inputs": ..., "continue": ...}`. The harness passes it to the
  host's lowerer, `--lowerer <module or .py file>`, whose `lower(lowered)` returns `{"sql": ..., "params": [...]}`;
  the result runs as the statement, and `logged` logs the lowered `sql`.
  `action` is an object, such as `{"name": "commit"}`, for a host step like committing a migration. The host's
  `--actions <module or .py file>` provides `run(action, connection)`, which acts on the statement's session
  connection and returns an outcome (`{"rows": ...}` or `{"failure": ...}`) or `None` for no rows.
  UMF holds no lowering or host logic. A case that needs a provider that was not given is skipped with
  `needs --lowerer, which was not given` (or `--actions`), printed and logged as any skip, never a pass.
  `scripts/db-harness/stub_providers.py` is the stub the self-test uses.

`expect` combines any of these members:

- `rows`, `failure` or `result` (exactly one of them) for the final outcome. `rows` is the list of rows, in order
  unless `"unordered": true`. `failure` names the members of the failure that must match; members left out are
  not compared. `result` is the raw-result oracle: the one column of the one row, compared as a JSON value.
- `steps`: an object from an `observe` name to an outcome expectation of the same three forms.
- `log`: the exact list of logged statements.

### Connecting to the managed service

The harness takes any libpq DSN. On the managed Lakebase service, add the connection option
`createrole_self_grant=set,inherit`, for example `options='-c createrole_self_grant=set,inherit'` in the DSN, so a
role that creates roles can `SET ROLE` to them. An installer that creates roles and then `SET ROLE`s to them needs
this option on its connection.

## Verdict

`fixtures/compare` takes `{"case": case, "observed": observed}`. For an operation case `observed` is the response
envelope text, of profile `umf.core-wire/1` or `umf.core-json/1`; for a database case it is the final outcome plus `steps` and `log` when present. It returns
`{"pass": bool, "differences": [{"path": "/json/pointer", "expected": v, "observed": v}]}`.
A malformed case refuses with `FIXTURE_CASE` and a malformed observation with `FIXTURE_OBSERVED`.

`fixtures/fixtures-selftest/` tests the comparison with itself: its operation cases call `fixtures/compare`.
Its `database.cases.json` is for the harness.

## Regenerating `table-lifecycle/verify-deployment.cases.json`

Its bundle is the output of `umf_codegen.compile_table_deployment` for `table-lifecycle/legal/initial.json` with
`table-lifecycle/legal/configuration.json`, and the pass case expects the same bundle back. When the tables package or
the deployment compiler changes, recompile it, replace the `bundle` of each case (the refusal cases change one member
of it), and rerun the three loops.

## Read-set fixtures

`fixtures/read-sets/` and `fixtures/failures/classify-cases.cases.json` hold the CONTRACT-090 cases.

- **Operation cases** (`readSets/admit`, `readSets/decode`, `readSets/decodeCursor`, `readSets/encodeCursor`,
  `failures/classify`, which covers all five names and the refusal table) run in the three generic loops. Their expectations are reviewed data: a refusal is
  `expect.diagnostics` as `[{code, path}]`, a success is `expect.result`.
- **Database cases** carry the raw-result oracle of the one lowered statement, through the host plug points above:
  each statement is a `lowered` call and the steps of `migration-during-call` and `single-state` are `action`
  objects (`commit-migration`, `open-call`, `commit-paired-update`) that the host's `--actions` provider
  performs. A read-set file holds its UMF document as `source` and its seed rows as `seed`, and not as the
  harness's `model` and `rows`, which are SQL. The host's providers create the tables from `source` and load
  `seed`. A refusal the host makes before any business statement (a stale schema) is a `failure` whose `message`
  is the UMF code. These oracles are unverified: they come from a reviewed simulation of the contract, not from
  PostgreSQL, and stay provisional until the database gate has run and compared the raw results. A difference is
  resolved by correcting the oracle or the contract.
- **Collation.** Ordering and cursor comparison are by the database's collation. The lowering pins one collation
  for string ordering Fields and uses it in the `ORDER BY` and in the cursor predicate; the fixtures use ASCII
  values that sort the same under any collation.
