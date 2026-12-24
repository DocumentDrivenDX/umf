# Row-rule fixtures

`teams.json` is the source. `inspection.cases.json` and `vectors-0.1.cases.json` are operation cases run by the
three generic loops. `native.cases.json` holds database cases for `scripts/db-harness/run.py`; its install
statements must equal the compiled bundle in `vectors-0.1.cases.json`, which
`crates/umf-core-wire/tests/row_rules_fixtures.rs` checks.

## Targets

A database case may carry `"targets": ["postgresql"]`. It then runs only on a self-managed PostgreSQL and a
harness run against the managed service reports it as skipped, with this reason, instead of passing it. A case
without `targets` runs everywhere. The three signed-identity cases (`signed-published-readable`, `bad-identity`,
`bad-identity-insert`) declare it: their setup uses `SET SESSION AUTHORIZATION teams_host`, which needs a
superuser, and the signed-identity check requires `SESSION_USER` to equal the configured host login.

Signed identity on the managed service is an open gap. A case that covers it has to run its statements on a
connection made as the host login role itself (a second session whose connection user is `teams_host`), instead
of switching the session user.

## Connection options

The managed service's installer role has BYPASSRLS, so policies apply only after the harness's `SET LOCAL ROLE`.
On PostgreSQL 16 and later a role gets no `SET` option on the roles it creates, so a case's own `CREATE ROLE`
statements are not enough to `SET ROLE` to them. Connect with
`options='-c createrole_self_grant=set,inherit'` (for a DSN, `options=-c%20createrole_self_grant%3Dset%2Cinherit`).
