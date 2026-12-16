# Cloudflare D1 from a UMF source

Build the artifacts where `umf-access` is installed, and deploy only the JSON files. The supported source and the
guarantees are in [CONTRACT-081](../../02-design/contracts/CONTRACT-081-table-lifecycle.md#cloudflare-d1-target).

## Build

```sh
umf-prepare-d1 model.umf.json read.json --policy worker-owner/1
umf-prepare-d1-writes model.umf.json read.json write.json --policy worker-owner/1 --writable-fields fields.json
```

`fields.json` lists each writable Record with all of its Fields except the Key and the owner:

```json
{"Note": ["amount", "enabled", "payload"]}
```

`--policy worker-owner/1` states that your application enforces ownership, because D1 has no row-level security.
Record the SHA-256 of each file and deliver it separately from the file.

## Install

`batch` is your function. It MUST run all statements in one `batch()` call on a fresh primary session
(`withSession("first-primary")`), raise on any error, and return one list of rows for each statement.

```python
from umf_access.d1 import inspect_prepared_d1, install_prepared_d1

head = await install_prepared_d1(read, expected_sha256=read_sha256, batch=batch)
```

For writes, then run the `install` statements of `write.json` in one batch.

## Migrate

```sh
umf-prepare-d1-migration model.umf.json next.umf.json migration.json --policy worker-owner/1
```

To add, drop or convert columns, also pass `--column-changes changes.json`:

```json
{"add": {"Note.label": "none"}, "drop": ["Note.enabled"], "convert": ["Note.amount"]}
```

```python
from umf_access.d1 import apply_prepared_d1_migration

await apply_prepared_d1_migration(
    migration, expected_sha256=migration_sha256, expected_head=head, batch=batch
)
```

Build the successor's read and write artifacts and deploy them with the migration. The old ones stop working once
it commits.

If the response is lost, do not retry. Inspect with the successor's read artifact, and then with the
predecessor's. The one that succeeds tells you which schema is installed.

A refused migration reports `NOT NULL constraint failed: umf_d1_history.head` and changes nothing. The usual
cause is an object that the model does not declare, such as a view, an index or another table. List them with
`SELECT type, name FROM sqlite_schema`. D1's own `_cf_` tables and the `sqlite_stat` tables that `PRAGMA optimize`
creates are accepted. The `d1_migrations` table that `wrangler d1 migrations` creates is not, so do not use that
command on a database that UMF migrates.
