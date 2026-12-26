# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

import re
from typing import Any
from uuid import uuid4

from .catalog import CatalogError, _all, _execute, _one, _q

# CONTRACT-081
_LOOKUP = re.compile(r'CREATE FUNCTION ("(?:[^"]|"")*")\."((?:[^"]|"")*)"\(')
_COLUMN_GRANT = re.compile(r'GRANT SELECT \((.*)\) ON ("(?:[^"]|"")*")\."((?:[^"]|"")*)" TO ')

_FUNCTION = """SELECT p.proname::pg_catalog.text, pg_catalog.oidvectortypes(p.proargtypes),
 p.prorettype::pg_catalog.regtype::pg_catalog.text, p.prolang, p.prosecdef, p.provolatile, p.proparallel,
 p.proconfig, p.prosrc, pg_catalog.pg_get_function_arguments(p.oid), p.proretset, p.proisstrict, p.proleakproof
FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace
WHERE n.nspname=%s AND p.proname::pg_catalog.text LIKE 'umf\\_member\\_%%' ORDER BY 1, 2"""

_FUNCTION_ACL = """SELECT p.proname::pg_catalog.text, o.rolname::pg_catalog.text, gr.rolname::pg_catalog.text,
 ge.rolname::pg_catalog.text, x.privilege_type, x.is_grantable
FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace
JOIN pg_catalog.pg_roles o ON o.oid=p.proowner,
LATERAL pg_catalog.aclexplode(COALESCE(p.proacl, pg_catalog.acldefault('f', p.proowner))) x
LEFT JOIN pg_catalog.pg_roles gr ON gr.oid=x.grantor LEFT JOIN pg_catalog.pg_roles ge ON ge.oid=x.grantee
WHERE n.nspname=%s AND p.proname::pg_catalog.text LIKE 'umf\\_member\\_%%' ORDER BY 1, 3, 4, 5"""

_ROLE = """SELECT r.rolcanlogin, r.rolsuper, r.rolbypassrls, r.rolcreaterole, r.rolreplication, r.rolcreatedb,
 EXISTS(SELECT FROM pg_catalog.pg_auth_members m WHERE m.member=r.oid),
 EXISTS(SELECT FROM pg_catalog.pg_auth_members m JOIN pg_catalog.pg_roles o ON o.oid=m.member
  WHERE m.roleid=r.oid AND o.rolname=%s AND m.inherit_option),
 EXISTS(SELECT FROM pg_catalog.pg_auth_members m JOIN pg_catalog.pg_roles o ON o.oid=m.member
  WHERE m.roleid=r.oid
   AND NOT (o.rolname=%s AND m.set_option AND NOT m.inherit_option AND NOT m.admin_option)
   AND NOT (m.admin_option AND NOT m.set_option AND NOT m.inherit_option AND m.grantor=10
    AND NOT EXISTS(SELECT FROM pg_catalog.pg_auth_members x WHERE x.roleid=m.member))),
 (SELECT pg_catalog.count(*) FROM pg_catalog.pg_auth_members m
  WHERE m.roleid=r.oid AND m.admin_option AND NOT m.set_option AND NOT m.inherit_option) > 1
FROM pg_catalog.pg_roles r WHERE r.rolname=%s"""

_OWNED = """SELECT d.classid::pg_catalog.regclass::pg_catalog.text, d.objid
FROM pg_catalog.pg_shdepend d JOIN pg_catalog.pg_roles r ON r.oid=d.refobjid
WHERE d.refclassid='pg_catalog.pg_authid'::pg_catalog.regclass AND d.deptype='o' AND r.rolname=%s
 AND d.dbid=(SELECT oid FROM pg_catalog.pg_database WHERE datname=pg_catalog.current_database())
ORDER BY 1, 2"""

_LOOKUP_OIDS = """SELECT 'pg_proc', p.oid FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace
WHERE n.nspname=%s AND p.proname::pg_catalog.text LIKE 'umf\\_member\\_%%' ORDER BY 2"""

_TABLE_PRIVILEGES = """SELECT c.relname::pg_catalog.text FROM pg_catalog.pg_class c
JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
WHERE n.nspname=%s AND c.relkind IN ('r','p','v','m','f','S')
 AND pg_catalog.has_table_privilege(%s, c.oid, 'SELECT,INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER,MAINTAIN')
ORDER BY 1"""

_COLUMN_READS = """SELECT c.relname::pg_catalog.text, a.attname::pg_catalog.text FROM pg_catalog.pg_attribute a
JOIN pg_catalog.pg_class c ON c.oid=a.attrelid JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
WHERE n.nspname=%s AND c.relkind IN ('r','p') AND a.attnum>0 AND NOT a.attisdropped
 AND pg_catalog.has_column_privilege(%s, c.oid, a.attnum, 'SELECT') ORDER BY 1, 2"""

_COLUMN_WRITES = """SELECT c.relname::pg_catalog.text FROM pg_catalog.pg_class c
JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
WHERE n.nspname=%s AND c.relkind IN ('r','p') AND pg_catalog.has_any_column_privilege(%s, c.oid, 'INSERT,UPDATE,REFERENCES')
ORDER BY 1"""


def _unquote(name: str) -> str:
    return name[1:-1].replace('""', '"')


def _expected_columns(source: dict[str, Any], rule: str) -> list[tuple[str, str]]:
    suffix = " TO " + _q(rule)
    columns: list[tuple[str, str]] = []
    for step in source["steps"]:
        if step["kind"] != "grant" or not step["sql"].endswith(suffix):
            continue
        match = _COLUMN_GRANT.match(step["sql"])
        if match is None:
            continue
        for column in match.group(1).split('", "'):
            columns.append((match.group(3).replace('""', '"'), column.strip('"').replace('""', '"')))
    return sorted(columns)


def _verify_membership_objects(connection: Any, source: dict[str, Any]) -> None:
    lookups = [step for step in source["steps"] if step["kind"] == "lookup"]
    configuration = source["configuration"]
    rule = configuration.get("ruleRole")
    if not lookups:
        return
    if rule is None:
        raise CatalogError("source-mismatch")
    schema, owner, person = configuration["schema"], configuration["ownerRole"], configuration["personRole"]
    role = _one(connection, _ROLE, (owner, owner, rule))
    if role != (False, False, False, False, False, False, False, False, False, False):
        raise CatalogError("rule-role-invalid")
    suffix = "_v" + uuid4().hex[:12]
    names = []
    for step in lookups:
        match = _LOOKUP.match(step["sql"])
        if match is None or _unquote(match.group(1)) != schema:
            raise CatalogError("source-mismatch")
        name = match.group(2)
        names.append(name)
        _execute(connection, step["sql"].replace('."' + name + '"(', '."' + name + suffix + '"(', 1))
    try:
        rows = _all(connection, _FUNCTION, (schema,))
        actual = [row for row in rows if not row[0].endswith(suffix)]
        expected = sorted(tuple(item.replace(suffix, "") if isinstance(item, str) else item for item in row)
                          for row in rows if row[0].endswith(suffix))
        if actual != expected or sorted(row[0] for row in actual) != sorted(names):
            raise CatalogError("membership-catalog-mismatch")
    finally:
        for step, name in zip(lookups, names):
            arguments = "pg_catalog.text" if "(person pg_catalog.text)" in step["sql"] else ""
            _execute(connection, "DROP FUNCTION " + _q(schema) + "." + _q(name + suffix) + "(" + arguments + ")")
    acl = [row for row in _all(connection, _FUNCTION_ACL, (schema,)) if not row[0].endswith(suffix)]
    wanted = sorted((name, rule, rule, grantee, "EXECUTE", False) for name in names for grantee in (rule, person))
    if sorted(acl, key=repr) != sorted(wanted, key=repr):
        raise CatalogError("membership-acl-mismatch")
    if _all(connection, _OWNED, (rule,)) != _all(connection, _LOOKUP_OIDS, (schema,)):
        raise CatalogError("rule-role-invalid")
    if _all(connection, _TABLE_PRIVILEGES, (schema, rule)) or _all(connection, _COLUMN_WRITES, (schema, rule)):
        raise CatalogError("membership-grant-mismatch")
    if _all(connection, _COLUMN_READS, (schema, rule)) != _expected_columns(source, rule):
        raise CatalogError("membership-grant-mismatch")
