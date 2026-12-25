# Membership fixtures

`studio.json` is the source. `inspection.cases.json` and `vectors-0.1.cases.json` are operation cases run by the
three generic loops. `native.cases.json` holds database cases for `scripts/db-harness/run.py`; its install
statements must equal the compiled bundle in `vectors-0.1.cases.json`, which
`crates/umf-core-wire/tests/row_rules_fixtures.rs` checks. The host creates `teams_rules` and gives the owner role
`SET TRUE, INHERIT FALSE` membership in it before the install; the bundle does not.

The two `postgres-*-cycle` cases use hand-written policies, not a compiled bundle. The three `signed-*` cases
declare `"targets": ["postgresql"]` for the reason given in `fixtures/table-lifecycle/row-rules/README.md`.

`lakebase-rule-role-creator-holds-admin` declares `"targets": ["lakebase"]`. It records the ADMIN-only membership the
creating role holds on `ruleRole` (design proof P5) and has run only on a local PostgreSQL 18, not on a Lakebase
instance. Whether the role-scope check accepts that membership on the managed service is unproven.

The three `creator-*` and `revoked-creator-*` cases show why the guard refuses the creator's ADMIN row and what removing it does (SD-035, "The creator's row"). They ran on a local PostgreSQL 18 only.
