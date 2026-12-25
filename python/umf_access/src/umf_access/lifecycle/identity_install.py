# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

import re
from typing import Any
from uuid import uuid4

from .catalog import CatalogError, _all, _execute, _one, _q
from .identity_functions import FUNCTIONS, KEYS, identity_statements, shared_profile

_FUNCTION = """SELECT p.proname::pg_catalog.text, pg_catalog.oidvectortypes(p.proargtypes),
 p.prorettype::pg_catalog.regtype::pg_catalog.text, p.prolang, p.prosecdef, p.provolatile, p.proparallel,
 p.proconfig, p.prosrc, p.proowner, pg_catalog.pg_get_function_arguments(p.oid),
 COALESCE(p.proacl, pg_catalog.acldefault('f', p.proowner))::pg_catalog.text
FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace
WHERE n.nspname=%s AND p.proname::pg_catalog.text LIKE %s ORDER BY 1, 2"""

_TABLE = """SELECT a.attnum, a.attname::pg_catalog.text, a.atttypid, a.attnotnull, a.attcollation
FROM pg_catalog.pg_attribute a WHERE a.attrelid=%s::pg_catalog.regclass AND a.attnum>0 AND NOT a.attisdropped
ORDER BY 1"""

_CONSTRAINTS = """SELECT co.contype, pg_catalog.pg_get_constraintdef(co.oid)
FROM pg_catalog.pg_constraint co WHERE co.conrelid=%s::pg_catalog.regclass ORDER BY 1, 2"""

# CONTRACT-087
_EXPOSED = """SELECT r.rolname::pg_catalog.text FROM pg_catalog.pg_roles r
WHERE NOT r.rolsuper AND r.rolname !~ '^pg_'
 AND NOT pg_catalog.pg_has_role(r.oid, (SELECT o.oid FROM pg_catalog.pg_roles o WHERE o.rolname=%s), 'MEMBER')
 AND NOT EXISTS(SELECT FROM pg_catalog.pg_roles n WHERE n.rolname::pg_catalog.text = ANY(%s::pg_catalog.text[])
  AND pg_catalog.pg_has_role(r.oid, n.oid, 'MEMBER'))
 AND EXISTS(SELECT FROM pg_catalog.pg_roles x WHERE pg_catalog.pg_has_role(r.oid, x.oid, 'MEMBER')
  AND (pg_catalog.has_table_privilege(x.oid, %s::pg_catalog.regclass,
        'SELECT,INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER,MAINTAIN')
   OR pg_catalog.has_any_column_privilege(x.oid, %s::pg_catalog.regclass, 'SELECT,INSERT,UPDATE,REFERENCES')))
ORDER BY 1"""

# CONTRACT-087
_LOGIN = """WITH l AS (SELECT oid, rolcanlogin AS plain
  FROM pg_catalog.pg_roles WHERE rolname=%s),
 reach AS (SELECT r.oid, r.rolname::pg_catalog.text AS name FROM pg_catalog.pg_roles r, l
  WHERE pg_catalog.pg_has_role(l.oid, r.oid, 'MEMBER')),
 held AS (SELECT m.member, g.rolname::pg_catalog.text AS name,
  m.set_option AND NOT m.inherit_option AND NOT m.admin_option AS set_only
  FROM pg_catalog.pg_auth_members m JOIN pg_catalog.pg_roles g ON g.oid=m.roleid
  WHERE m.member IN (SELECT oid FROM reach) AND g.rolname::pg_catalog.text = ANY(%s::pg_catalog.text[]))
SELECT l.plain AND NOT EXISTS(SELECT FROM reach x JOIN pg_catalog.pg_roles g ON g.oid=x.oid
  WHERE g.rolsuper OR g.rolbypassrls OR g.rolcreaterole OR g.rolreplication),
 ARRAY(SELECT DISTINCT h.name FROM held h WHERE h.member=l.oid AND h.set_only ORDER BY 1),
 EXISTS(SELECT FROM held h WHERE h.member<>l.oid OR NOT h.set_only OR h.name <> ALL(%s::pg_catalog.text[])),
 EXISTS(SELECT FROM reach x WHERE x.name = ANY(%s::pg_catalog.text[])),
 EXISTS(SELECT FROM reach x WHERE pg_catalog.has_table_privilege(x.oid, %s::pg_catalog.regclass,
       'SELECT,INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER,MAINTAIN')
  OR pg_catalog.has_any_column_privilege(x.oid, %s::pg_catalog.regclass, 'SELECT,INSERT,UPDATE,REFERENCES'))
FROM l"""


def _verify_identity_logins(connection: Any, cfg: dict[str, Any], keys: str) -> None:
    person, batch = cfg["personRole"], cfg["batchRole"]
    separate = cfg.get("identityBatchLogin")
    logins = [(cfg["identityHostLogin"], [person] if separate else sorted([person, batch]))]
    if separate:
        logins.append((separate, [batch]))
    configured = [cfg["ownerRole"], person, batch, *cfg["groupRoles"].values()]
    readers = cfg.get("identityKeyReaders", [])
    for login, allowed in logins:
        row = _one(connection, _LOGIN, (login, configured, allowed, readers, keys, keys))
        if row is None or row != (True, allowed, False, False, False):
            raise CatalogError("identity-login-invalid")


def _verify_identity_objects(connection: Any, source: dict[str, Any]) -> None:
    cfg = source["configuration"]
    if not shared_profile(cfg):
        return
    schema = cfg["schema"]
    statements = identity_statements(schema, person_role=cfg["personRole"], batch_role=cfg["batchRole"],
                                     host_login=cfg["identityHostLogin"], batch_login=cfg.get("identityBatchLogin"))
    if [step["sql"] for step in source["steps"] if step["kind"] == "identity"] != statements:
        raise CatalogError("identity-source-mismatch")
    keys = _q(schema) + "." + KEYS
    suffix = "_v" + uuid4().hex[:12]
    copy = [s.replace(keys, keys + suffix) for s in statements if not s.startswith("DO ")]
    for name, _ in map(_split, FUNCTIONS):
        copy = [re.sub(re.escape(_q(schema) + "." + name) + r"\(", _q(schema) + "." + name + suffix + "(", s)
                for s in copy]
    for statement in copy:
        _execute(connection, statement)
    try:
        rows = _all(connection, _FUNCTION, (schema, "umf\\_identity\\_%"))
        actual = [row for row in rows if not row[0].endswith(suffix)]
        expected = sorted(_unrenamed(row, suffix) for row in rows if row[0].endswith(suffix))
        if actual != expected:
            raise CatalogError("identity-catalog-mismatch")
        for query in (_TABLE, _CONSTRAINTS):
            if _all(connection, query, (keys,)) != [_unrenamed(row, suffix) for row in _all(connection, query, (keys + suffix,))]:
                raise CatalogError("identity-catalog-mismatch")
    finally:
        _execute(connection, "DROP FUNCTION " + ", ".join(
            _q(schema) + "." + name + suffix + "(" + args + ")" for name, args in map(_split, FUNCTIONS)))
        _execute(connection, "DROP TABLE " + keys + suffix)
    _verify_identity_logins(connection, cfg, keys)
    readers = cfg.get("identityKeyReaders", [])
    if _all(connection, _EXPOSED, (cfg["ownerRole"], readers, keys, keys)):
        raise CatalogError("identity-key-exposed")


def _split(signature: str) -> tuple[str, str]:
    name, _, rest = signature.partition("(")
    return name, rest[:-1]


def _unrenamed(row: tuple[Any, ...], suffix: str) -> tuple[Any, ...]:
    return tuple(item.replace(suffix, "") if isinstance(item, str) else item for item in row)
