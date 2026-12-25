# SPDX-License-Identifier: MIT OR Apache-2.0
TABLE_BOUNDARY = """SELECT c.relkind,c.relpersistence,c.relrowsecurity,c.relforcerowsecurity,
c.relispartition,c.relhassubclass,c.relhasrules,c.relreplident,c.relowner,c.relam,
EXISTS(SELECT FROM pg_catalog.pg_inherits i WHERE i.inhrelid=c.oid),
(SELECT count(*) FROM pg_catalog.pg_policy p WHERE p.polrelid=c.oid),
EXISTS(SELECT FROM pg_catalog.pg_trigger t
 LEFT JOIN pg_catalog.pg_constraint k ON k.oid=t.tgconstraint
 LEFT JOIN pg_catalog.pg_proc f ON f.oid=t.tgfoid
 LEFT JOIN pg_catalog.pg_namespace fn ON fn.oid=f.pronamespace
 WHERE t.tgrelid=c.oid AND (NOT t.tgisinternal OR t.tgenabled<>'O'
 OR k.oid IS NULL OR k.contype NOT IN ('f','p','u')
 OR NOT k.conrelid=ANY(%s::pg_catalog.oid[]) OR fn.nspname<>'pg_catalog')),
EXISTS(SELECT FROM pg_catalog.pg_constraint k WHERE k.contype='f' AND k.confrelid=c.oid
 AND NOT k.conrelid=ANY(%s::pg_catalog.oid[]))
FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
WHERE n.nspname=%s AND c.relname=%s"""


def policy_count(bundle, table_name):
    """Eight person and batch policies per table, plus the rule role's read policy on a membership table."""
    schema = bundle['configuration']['schema'].replace('"', '""')
    prefix = 'CREATE POLICY "umf_rule_read" ON "' + schema + '"."' + table_name.replace('"', '""') + '" '
    return 8 + sum(step['kind'] == 'policy' and step['sql'].startswith(prefix) for step in bundle['steps'])
