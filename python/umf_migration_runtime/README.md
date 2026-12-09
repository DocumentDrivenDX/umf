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
without seed effects or backfills. The runtime recomputes the plan digest and
the deployment bundle digest from the artifact body, so an edited statement
cannot keep a previously approved digest. `umf.prepared-table-migrations/1`
envelopes are refused.
