# Row-rule fixtures

`teams.json` is the source. `inspection.cases.json` and `vectors-0.1.cases.json` are operation cases run by the
three generic loops. `native.cases.json` holds database cases for `scripts/db-harness/run.py`; its install
statements must equal the compiled bundle in `vectors-0.1.cases.json`, which
`crates/umf-core-wire/tests/row_rules_fixtures.rs` checks.

## Signed identity on the managed service

The three signed-identity cases (`signed-published-readable`, `bad-identity`, `bad-identity-insert`) declare
`"targets": ["postgresql"]` (see `fixtures/README.md`): their setup uses `SET SESSION AUTHORIZATION teams_host`,
which needs a superuser. Signed identity on the managed service is an open gap. A case that covers it has to run
its statements on a connection made as the host login role itself, instead of switching the session user.
