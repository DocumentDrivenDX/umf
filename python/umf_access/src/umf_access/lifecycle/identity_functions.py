# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

from typing import Any

from .identity_profile import (
    MAX_LIFETIME_SECONDS,
    MAX_VALUE_BYTES,
    MEMBERS,
    PROFILE,
    SETTING,
    TRANSACTION_MEMBERS,
    key_pads,
)
from .catalog import CatalogError

KEYS = "umf_identity_keys"

# CONTRACT-087
REFUSALS = ("not-stated", "malformed", "not-signed", "wrong-schema", "wrong-transaction",
            "expired", "wrong-kind", "wrong-login")

_FACTS = """pg_catalog.pg_backend_pid()::pg_catalog.text,
EXTRACT(EPOCH FROM pg_catalog.transaction_timestamp())::pg_catalog.text,
(SELECT l.virtualtransaction FROM pg_catalog.pg_locks l
 WHERE l.pid = pg_catalog.pg_backend_pid() AND l.locktype = 'virtualxid' AND l.granted)"""
FACTS_COLUMNS = _FACTS
FACTS_SQL = "SELECT " + _FACTS
READ_ONLY_FACTS_SQL = "SELECT " + _FACTS + ",\npg_catalog.set_config('transaction_read_only', 'on', true)"
SET_SQL = "SELECT pg_catalog.set_config('" + SETTING + "', %s, true)"
INSERT_KEY_SQL = "INSERT INTO {keys} (key_id, inner_pad, outer_pad) VALUES (%s, %s, %s)"
# CONTRACT-087
KEY_LOGGED_SQL = """SELECT (pg_catalog.current_setting('log_parameter_max_length')::pg_catalog.int4 <> 0
  AND (pg_catalog.current_setting('log_statement') IN ('all', 'mod')
   OR s.duration >= 0
   OR (s.sampled >= 0 AND pg_catalog.current_setting('log_statement_sample_rate')::pg_catalog.float8 > 0)
   OR pg_catalog.current_setting('log_transaction_sample_rate')::pg_catalog.float8 > 0))
 OR pg_catalog.current_setting('log_parameter_max_length_on_error')::pg_catalog.int4 <> 0
FROM (SELECT
  (SELECT setting::pg_catalog.int4 FROM pg_catalog.pg_settings WHERE name = 'log_min_duration_statement') AS duration,
  (SELECT setting::pg_catalog.int4 FROM pg_catalog.pg_settings WHERE name = 'log_min_duration_sample') AS sampled) s"""

_SIGNATURE_SQL = """pg_catalog.encode(pg_catalog.sha256(k.outer_pad OPERATOR(pg_catalog.||) pg_catalog.sha256(
  k.inner_pad OPERATOR(pg_catalog.||) pg_catalog.convert_to(
   '""" + PROFILE + """' OPERATOR(pg_catalog.||) pg_catalog.chr(10) OPERATOR(pg_catalog.||) key_id
   OPERATOR(pg_catalog.||) pg_catalog.chr(10) OPERATOR(pg_catalog.||) body, 'UTF8'))), 'hex')"""

_TRANSACTION_CHECKS = {
    "pid": "j->>'pid' IS DISTINCT FROM pg_catalog.pg_backend_pid()::pg_catalog.text",
    "started": ("j->>'started' IS DISTINCT FROM "
                "EXTRACT(EPOCH FROM pg_catalog.transaction_timestamp())::pg_catalog.text"),
    "vxid": """j->>'vxid' IS DISTINCT FROM (SELECT l.virtualtransaction FROM pg_catalog.pg_locks l
   WHERE l.pid = pg_catalog.pg_backend_pid() AND l.locktype = 'virtualxid' AND l.granted)""",
}

_STRING = r'"(?:[^"\\]|\\.)*"'
_VALUE = r'(?:' + _STRING + r'|\[(?:' + _STRING + r'(?:,' + _STRING + r')*)?\])'
BODY_SHAPE = r'^\{' + _STRING + ':' + _VALUE + '(?:,' + _STRING + ':' + _VALUE + r')*\}$'

_COMMON = "STABLE PARALLEL RESTRICTED SECURITY DEFINER SET search_path = pg_catalog, pg_temp"


def _q(identifier: str) -> str:
    if type(identifier) is not str or not identifier or "\0" in identifier or len(identifier.encode()) > 63:
        raise ValueError("a native identifier of 1 to 63 bytes is required")
    if "$umf$" in identifier:
        raise ValueError("an identifier containing $umf$ cannot be used")
    return '"' + identifier.replace('"', '""') + '"'


def _literal(text: str) -> str:
    if "\0" in text:
        raise ValueError("text literal contains NUL")
    return "'" + text.replace("'", "''") + "'"


def _login_check(host_login: str, batch_login: str | None) -> str:
    if batch_login is None:
        return f"SESSION_USER::pg_catalog.text IS DISTINCT FROM {_literal(host_login)}"
    return (f"SESSION_USER::pg_catalog.text IS DISTINCT FROM (CASE j->>'kind' WHEN 'batch' THEN "
            f"{_literal(batch_login)} ELSE {_literal(host_login)} END)")


def identity_statements(schema: str, *, person_role: str, batch_role: str, host_login: str,
                        batch_login: str | None = None) -> list[str]:
    s = _q(schema)
    login = _login_check(host_login, batch_login)
    members = "ARRAY[" + ",".join(_literal(m) for m in sorted(MEMBERS)) + "]::pg_catalog.text[]"
    transaction = "\n   OR ".join(_TRANSACTION_CHECKS[m] for m in TRANSACTION_MEMBERS) or "false"
    lifetime = (f"(j->>'expires')::pg_catalog.numeric OPERATOR(pg_catalog.-) (j->>'started')::pg_catalog.numeric"
                f" >= {MAX_LIFETIME_SECONDS + 1}" if "started" in TRANSACTION_MEMBERS else "false")
    strings = " AND ".join(f"pg_catalog.jsonb_typeof(j->{_literal(m)}) = 'string'"
                           for m in MEMBERS if m not in ("roles", "groups"))
    statements = [
        f"""CREATE TABLE {s}.{KEYS} (
 key_id pg_catalog.text COLLATE pg_catalog."C" PRIMARY KEY CHECK (key_id ~ '^[a-z0-9_-]{{1,32}}$'),
 inner_pad pg_catalog.bytea NOT NULL CHECK (pg_catalog.octet_length(inner_pad) = 64),
 outer_pad pg_catalog.bytea NOT NULL CHECK (pg_catalog.octet_length(outer_pad) = 64))""",
        f"REVOKE ALL PRIVILEGES ON TABLE {s}.{KEYS} FROM PUBLIC",
        # CONTRACT-087
        f"""DO $umf$
DECLARE g pg_catalog.oid;
BEGIN
 FOR g IN SELECT DISTINCT x.grantee FROM pg_catalog.pg_class c, pg_catalog.aclexplode(c.relacl) x
  WHERE c.oid = {_literal(_q(schema) + "." + KEYS)}::pg_catalog.regclass AND x.grantee <> c.relowner AND x.grantee <> 0 LOOP
  EXECUTE pg_catalog.format('REVOKE ALL PRIVILEGES ON TABLE %s FROM %s',
   {_literal(_q(schema) + "." + KEYS)}, g::pg_catalog.regrole::pg_catalog.text);
 END LOOP;
END
$umf$""",
        f"""CREATE FUNCTION {s}.umf_identity_signature(key_id pg_catalog.text, body pg_catalog.text)
RETURNS pg_catalog.text LANGUAGE sql {_COMMON} AS $umf$
SELECT {_SIGNATURE_SQL} FROM {s}.{KEYS} k WHERE k.key_id = $1
$umf$""",
        f"""CREATE FUNCTION {s}.umf_identity_check(expected pg_catalog.text,
 OUT cause pg_catalog.text, OUT body pg_catalog.jsonb)
LANGUAGE plpgsql {_COMMON} AS $umf$
DECLARE
 v pg_catalog.text := pg_catalog.current_setting({_literal(SETTING)}, true);
 key_id pg_catalog.text; given pg_catalog.text; raw pg_catalog.text; computed pg_catalog.text;
 j pg_catalog.jsonb;
BEGIN
 IF v IS NULL OR v = '' THEN cause := 'not-stated'; RETURN; END IF;
 IF pg_catalog.octet_length(v) > {MAX_VALUE_BYTES}
    OR v !~ '^[a-z0-9_-]{{1,32}}[.][0-9a-f]{{64}}[.]' THEN cause := 'malformed'; RETURN; END IF;
 key_id := pg_catalog.split_part(v, '.', 1);
 given := pg_catalog.split_part(v, '.', 2);
 raw := pg_catalog.substr(v, pg_catalog.length(key_id) + 67);
 computed := {s}.umf_identity_signature(key_id, raw);
 -- Compare digests of both sides, so an ordinary comparison reveals nothing about the signature.
 IF computed IS NULL OR pg_catalog.sha256(pg_catalog.convert_to(computed, 'UTF8'))
    IS DISTINCT FROM pg_catalog.sha256(pg_catalog.convert_to(given, 'UTF8')) THEN
  cause := 'not-signed'; RETURN;
 END IF;
 IF raw !~ {_literal(BODY_SHAPE)} OR NOT (raw IS JSON OBJECT WITH UNIQUE KEYS) THEN
  cause := 'malformed'; RETURN;
 END IF;
 j := raw::pg_catalog.jsonb;
 IF (SELECT pg_catalog.array_agg(k ORDER BY k COLLATE "C") FROM pg_catalog.jsonb_object_keys(j) AS k)
    IS DISTINCT FROM {members}
    OR NOT ({strings})
    OR pg_catalog.jsonb_typeof(j->'roles') IS DISTINCT FROM 'array'
    OR pg_catalog.jsonb_typeof(j->'groups') IS DISTINCT FROM 'array' THEN
  cause := 'malformed'; RETURN;
 END IF;
 -- Separate statement: the array functions below raise on a non-array.
 IF EXISTS (SELECT FROM pg_catalog.jsonb_array_elements(j->'roles') AS r(x) WHERE pg_catalog.jsonb_typeof(r.x) <> 'string')
    OR EXISTS (SELECT FROM pg_catalog.jsonb_array_elements(j->'groups') AS g(x) WHERE pg_catalog.jsonb_typeof(g.x) <> 'string')
    OR j->>'kind' NOT IN ('person', 'batch')
    OR j->>'expires' !~ '^[0-9]{{1,12}}$' THEN
  cause := 'malformed'; RETURN;
 END IF;
 IF j->>'schema' IS DISTINCT FROM {_literal(schema)} THEN cause := 'wrong-schema'; RETURN; END IF;
 IF {transaction} THEN
  cause := 'wrong-transaction'; RETURN;
 END IF;
 IF {lifetime} OR (j->>'expires')::pg_catalog.numeric <= EXTRACT(EPOCH FROM pg_catalog.clock_timestamp()) THEN
  cause := 'expired'; RETURN;
 END IF;
 IF j->>'kind' IS DISTINCT FROM expected THEN cause := 'wrong-kind'; RETURN; END IF;
 IF {login} THEN cause := 'wrong-login'; RETURN; END IF;
 body := j;
END
$umf$""",
        f"""CREATE FUNCTION {s}.umf_identity_person() RETURNS pg_catalog.text LANGUAGE sql {_COMMON} AS $umf$
SELECT c.body->>'subject' FROM {s}.umf_identity_check('person') c
$umf$""",
        f"""CREATE FUNCTION {s}.umf_identity_person_verified() RETURNS pg_catalog.bool LANGUAGE sql {_COMMON} AS $umf$
SELECT c.cause IS NULL FROM {s}.umf_identity_check('person') c
$umf$""",
        f"""CREATE FUNCTION {s}.umf_identity_roles() RETURNS pg_catalog.text[] LANGUAGE sql {_COMMON} AS $umf$
SELECT COALESCE((SELECT pg_catalog.array_agg(r.x ORDER BY r.n) FROM {s}.umf_identity_check('person') c,
 pg_catalog.jsonb_array_elements_text(c.body->'roles') WITH ORDINALITY AS r(x, n)), '{{}}')
$umf$""",
        f"""CREATE FUNCTION {s}.umf_identity_groups() RETURNS pg_catalog.text[] LANGUAGE sql {_COMMON} AS $umf$
SELECT COALESCE((SELECT pg_catalog.array_agg(g.x ORDER BY g.n) FROM {s}.umf_identity_check('person') c,
 pg_catalog.jsonb_array_elements_text(c.body->'groups') WITH ORDINALITY AS g(x, n)), '{{}}')
$umf$""",
        f"""CREATE FUNCTION {s}.umf_identity_batch_verified() RETURNS pg_catalog.bool LANGUAGE sql {_COMMON} AS $umf$
SELECT c.cause IS NULL FROM {s}.umf_identity_check('batch') c
$umf$""",
        f"""CREATE FUNCTION {s}.umf_identity_batch() RETURNS pg_catalog.text LANGUAGE sql {_COMMON} AS $umf$
SELECT c.body->>'subject' FROM {s}.umf_identity_check('batch') c
$umf$""",
        f"""CREATE FUNCTION {s}.umf_identity_session(expected pg_catalog.text) RETURNS pg_catalog.jsonb
LANGUAGE plpgsql {_COMMON} AS $umf$
DECLARE c record;
BEGIN
 SELECT * INTO c FROM {s}.umf_identity_check(expected);
 IF c.cause IS NOT NULL THEN
  RAISE EXCEPTION 'umf identity refused: %', c.cause USING ERRCODE = '28000';
 END IF;
 RETURN pg_catalog.jsonb_build_object('kind', c.body->'kind', 'subject', c.body->'subject',
  'roles', c.body->'roles', 'groups', c.body->'groups');
END
$umf$""",
    ]
    functions = ["umf_identity_signature(pg_catalog.text, pg_catalog.text)",
                 "umf_identity_check(pg_catalog.text)", "umf_identity_person()",
                 "umf_identity_person_verified()", "umf_identity_roles()", "umf_identity_groups()",
                 "umf_identity_batch_verified()", "umf_identity_batch()", "umf_identity_session(pg_catalog.text)"]
    statements += [f"REVOKE ALL ON FUNCTION {s}.{f} FROM PUBLIC" for f in functions]
    person, batch = _q(person_role), _q(batch_role)
    statements += [
        (f"GRANT EXECUTE ON FUNCTION {s}.umf_identity_person(), {s}.umf_identity_person_verified(), "
         f"{s}.umf_identity_roles(), {s}.umf_identity_groups(), {s}.umf_identity_session(pg_catalog.text) TO {person}"),
        (f"GRANT EXECUTE ON FUNCTION {s}.umf_identity_batch_verified(), {s}.umf_identity_batch(), "
         f"{s}.umf_identity_session(pg_catalog.text) TO {batch}"),
    ]
    return statements


FUNCTIONS = ("umf_identity_batch()", "umf_identity_batch_verified()", "umf_identity_check(text)", "umf_identity_groups()",
             "umf_identity_person()", "umf_identity_person_verified()", "umf_identity_roles()",
             "umf_identity_session(text)", "umf_identity_signature(text, text)")


def shared_profile(configuration: dict[str, object]) -> bool:
    return configuration.get("identityProfile") == PROFILE


def identity_functions(configuration: dict[str, object]) -> list[str]:
    return list(FUNCTIONS) if shared_profile(configuration) else []


def identity_relations(configuration: dict[str, object]) -> list[str]:
    return [KEYS] if shared_profile(configuration) else []


def insert_key_sql(schema: str) -> str:
    return INSERT_KEY_SQL.format(keys=_q(schema) + "." + KEYS)


def write_identity_key(connection: Any, schema: str, key_id: str, key: bytes) -> None:
    if connection.execute(KEY_LOGGED_SQL).fetchone()[0]:
        raise CatalogError("identity-key-logged")
    connection.execute(insert_key_sql(schema), (key_id, *key_pads(key)))


def remove_identity_key(connection: Any, schema: str, key_id: str) -> None:
    connection.execute("DELETE FROM " + _q(schema) + "." + KEYS + " WHERE key_id = %s", (key_id,))
