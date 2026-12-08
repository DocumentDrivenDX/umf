# UMF PostgreSQL migration runtime

Apply or inspect a prepared UMF table migration on PostgreSQL 18. The
administrator supplies the artifact SHA-256, final plan digest, and expected
native history head. The PostgreSQL connection and transaction belong to the
administrator.

Build a wheel from the UMF checkout with
`uv build --wheel python/umf_migration_runtime`. It packages the shared native
lifecycle verifier and installs with Psycopg. The authoring package issues
prepared artifacts in the build environment.

The current profile accepts transactional `umf.table-migration/0.1` plans
without seed effects or backfills. Historical `umf.prepared-table-migrations/1`
envelopes can be applied when every seed program is null and the exact artifact
bytes are independently approved.
