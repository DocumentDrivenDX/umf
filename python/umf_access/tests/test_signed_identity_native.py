# SPDX-License-Identifier: MIT OR Apache-2.0
"""Verifying functions of the proposed `umf.signed-identity/0.1` on PostgreSQL 18 (SD-034 slice 1).

Fabricated people and keys, on a Unix-socket-only cluster that never listens on TCP. Needs the
PostgreSQL 18 server binaries (`initdb`, `pg_ctl`); skips without them. CI runs it in the
`python-tolerated-native` job.
"""
from __future__ import annotations

import hashlib
import hmac
import json
import os
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

import psycopg
import pytest
from psycopg import sql
from umf_access.lifecycle.identity_functions import (
    FACTS_SQL,
    READ_ONLY_FACTS_SQL,
    SET_SQL,
    identity_statements,
    insert_key_sql,
)
from umf_access.unified.signed_identity import (
    MAX_LIFETIME_SECONDS,
    IdentityStatement,
    TransactionFacts,
    body,
    expires_at,
    key_pads,
    message,
    sign_identity,
)

VECTORS = json.loads((Path(__file__).resolve().parents[3] / "fixtures/signed-identity/vectors-0.1.json").read_text())
PORT = "54719"  # a Unix-socket file name only
SCHEMA, OWNER, PERSON, BATCH, LOGIN = "sid_app", "sid_owner", "sid_person", "sid_batch", "sid_login"
KEY = bytes(range(100, 132))
OTHER_KEY = bytes(range(200, 232))
ALICE = IdentityStatement("person", "p-alice", ("editor",), ("100", "a,200"))
BATCH_JOB = IdentityStatement("batch", "batch:application")


def _binaries() -> Path:
    for candidate in (shutil.which("initdb"), "/opt/homebrew/opt/postgresql@18/bin/initdb"):
        if candidate and Path(candidate).exists():
            return Path(candidate).parent
    pytest.skip("PostgreSQL 18 binaries are not installed")


@pytest.fixture(scope="module")
def cluster():
    bindir = _binaries()
    work = Path(tempfile.mkdtemp(prefix="umf-identity-"))
    data, sockets = work / "data", work / "sock"
    sockets.mkdir()
    env = {**os.environ, "LC_ALL": "en_US.UTF-8"}
    subprocess.run([bindir / "initdb", "-D", data, "-A", "trust", "-U", "umf_test", "-E", "UTF8"],
                   check=True, capture_output=True, env=env)
    subprocess.run([bindir / "pg_ctl", "-D", data, "-w", "-l", work / "log", "-o",
                    f"-c listen_addresses='' -c port={PORT} -c unix_socket_directories='{sockets}'", "start"],
                   check=True, capture_output=True, env=env)
    try:
        with psycopg.connect(host=str(sockets), port=PORT, dbname="postgres", user="umf_test", autocommit=True) as admin:
            if admin.execute("SELECT current_setting('server_version_num')::int/10000").fetchone() != (18,):
                pytest.skip("PostgreSQL 18 is required")
            for role in (OWNER, PERSON, BATCH):
                admin.execute(sql.SQL("CREATE ROLE {} NOLOGIN").format(sql.Identifier(role)))
            admin.execute(sql.SQL("CREATE ROLE {} LOGIN").format(sql.Identifier(LOGIN)))
            admin.execute(sql.SQL("GRANT {}, {} TO {} WITH SET TRUE, INHERIT FALSE").format(
                sql.Identifier(PERSON), sql.Identifier(BATCH), sql.Identifier(LOGIN)))
            admin.execute(sql.SQL("CREATE SCHEMA {} AUTHORIZATION {}").format(sql.Identifier(SCHEMA), sql.Identifier(OWNER)))
            admin.execute(sql.SQL("GRANT USAGE ON SCHEMA {} TO {}, {}").format(
                sql.Identifier(SCHEMA), sql.Identifier(PERSON), sql.Identifier(BATCH)))
            with admin.transaction():
                admin.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(OWNER)))
                for statement in identity_statements(SCHEMA, person_role=PERSON, batch_role=BATCH, host_login=LOGIN):
                    admin.execute(statement)
                keys = {"k1": KEY, "k2": OTHER_KEY}
                keys.update({c["keyId"]: bytes.fromhex(c["keyHex"]) for c in VECTORS["cases"]})
                for key_id, key in keys.items():
                    admin.execute(insert_key_sql(SCHEMA), (key_id, *key_pads(key)))
            yield {"admin": admin, "sockets": str(sockets)}
    finally:
        subprocess.run([bindir / "pg_ctl", "-D", data, "-m", "immediate", "stop"], capture_output=True, env=env, check=False)
        shutil.rmtree(work, ignore_errors=True)


@pytest.fixture()
def login(cluster):
    with psycopg.connect(host=cluster["sockets"], port=PORT, dbname="postgres", user=LOGIN, autocommit=True) as connection:
        yield connection


def _facts(row) -> TransactionFacts:
    return TransactionFacts(pid=row[0], started=row[1], vxid=row[2])


def _f(name):
    return f'"{SCHEMA}".{name}'


RULES = f"SELECT {_f('umf_identity_person()')}, {_f('umf_identity_person_verified()')}, {_f('umf_identity_roles()')}, {_f('umf_identity_groups()')}"


def _answers(connection, role, value):
    """Rule-function answers and the session function's outcome, as `role`, with `value` stated."""
    connection.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(role)))
    if value is not None:
        connection.execute(SET_SQL, (value,))
    if role == PERSON:
        rules = connection.execute(RULES).fetchone()
    else:
        rules = connection.execute(f"SELECT {_f('umf_identity_batch_verified()')}").fetchone()
    connection.execute("SAVEPOINT session_check")
    try:
        session = connection.execute(f"SELECT {_f('umf_identity_session(%s)')}", (role == PERSON and "person" or "batch",)).fetchone()[0]
    except psycopg.Error as error:
        session = (error.sqlstate, error.diag.message_primary)
        connection.execute("ROLLBACK TO SAVEPOINT session_check")
    return rules, session


NO_ACCESS = (None, False, [], [])


def _sign(connection, statement=ALICE, *, key_id="k1", key=KEY, schema=SCHEMA, lifetime=60, facts=None):
    facts = facts or _facts(connection.execute(FACTS_SQL).fetchone())
    return sign_identity(key_id, key, statement, schema=schema, facts=facts, lifetime_seconds=lifetime)


def _raw(key_id: str, key: bytes, body: str) -> str:
    return f"{key_id}.{hmac.new(key, message(key_id, body), hashlib.sha256).hexdigest()}.{body}"


@pytest.mark.parametrize("case", VECTORS["cases"], ids=[c["name"] for c in VECTORS["cases"]])
def test_database_and_signer_agree_on_every_fixed_example(cluster, case):
    row = cluster["admin"].execute(f"SELECT {_f('umf_identity_signature(%s, %s)')}", (case["keyId"], case["body"])).fetchone()
    assert row == (case["signature"],)


def test_signed_person_is_verified_in_a_read_only_transaction(login):
    with login.transaction():
        row = login.execute(READ_ONLY_FACTS_SQL).fetchone()
        value = sign_identity("k1", KEY, ALICE, schema=SCHEMA, facts=_facts(row))
        rules, session = _answers(login, PERSON, value)
        assert login.execute("SHOW transaction_read_only").fetchone() == ("on",)
    assert rules == ("p-alice", True, ["editor"], ["100", "a,200"])
    assert session == {"kind": "person", "subject": "p-alice", "roles": ["editor"], "groups": ["100", "a,200"]}


def test_facts_in_a_repeatable_read_snapshot_need_their_own_statement(login):
    with login.transaction():
        login.execute("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        value = _sign(login)
        assert _answers(login, PERSON, value)[0][1] is True


def test_names_with_commas_quotes_and_non_latin_letters_survive_exactly(login):
    case = VECTORS["cases"][2]
    s = case["statement"]
    statement = IdentityStatement("person", s["subject"], tuple(s["roles"]), tuple(s["groups"]))
    with login.transaction():
        rules, session = _answers(login, PERSON, _sign(login, statement))
    assert rules == (s["subject"], True, s["roles"], s["groups"])
    assert session["subject"] == s["subject"] and session["groups"] == s["groups"]


def test_signed_batch_identity_works_only_for_the_batch_kind(login):
    with login.transaction():
        value = _sign(login, BATCH_JOB)
        assert _answers(login, BATCH, value) == ((True,), {"kind": "batch", "subject": "batch:application", "roles": [], "groups": []})
        rules, session = _answers(login, PERSON, value)
    assert rules == NO_ACCESS and session[1] == "umf identity refused: wrong-kind"
    with login.transaction():
        rules, session = _answers(login, BATCH, _sign(login))
    assert rules == (False,) and session[1] == "umf identity refused: wrong-kind"


def _changed(connection, old, new):
    value = _sign(connection)
    assert old in value
    return value.replace(old, new, 1)


BAD = {
    "not stated": ("not-stated", lambda c: None),
    "empty": ("not-stated", lambda c: ""),
    "garbage": ("malformed", lambda c: "garbage"),
    "only separators": ("malformed", lambda c: "..."),
    "changed person": ("not-signed", lambda c: _changed(c, '"p-alice"', '"p-bob"')),
    "added group": ("not-signed", lambda c: _changed(c, '"groups":["100"', '"groups":["100","200"')),
    "changed expiry": ("not-signed", lambda c: _changed(c, '"expires":"', '"expires":"9')),
    "signed with another key": ("not-signed", lambda c: _sign(c, key=OTHER_KEY)),
    "key name changed to another key": ("not-signed", lambda c: "k2" + _sign(c)[2:]),
    "unknown key name": ("not-signed", lambda c: _sign(c, key_id="k9")),
    "signed for another schema": ("wrong-schema", lambda c: _sign(c, schema="other_app")),
    "signed body that is not JSON": ("malformed", lambda c: _raw("k1", KEY, "not json")),
    "signed JSON array": ("malformed", lambda c: _raw("k1", KEY, "[1]")),
    "signed body with a repeated member": ("malformed", lambda c: _raw("k1", KEY, '{"kind":"person","kind":"person"}')),
    "signed body with an extra member": ("malformed", lambda c: _raw("k1", KEY, _sign(c).split(".", 2)[2][:-1] + ',"zz":"x"}')),
    "signed body without a member": ("malformed", lambda c: _raw("k1", KEY, json.dumps({k: v for k, v in json.loads(_sign(c).split(".", 2)[2]).items() if k != "vxid"}))),
    "signed roles that are not a list": ("malformed", lambda c: _raw("k1", KEY, _sign(c).split(".", 2)[2].replace('"roles":["editor"]', '"roles":"editor"'))),
    "signed group that is not text": ("malformed", lambda c: _raw("k1", KEY, _sign(c).split(".", 2)[2].replace('"groups":["100"', '"groups":[100'))),
    "signed unknown kind": ("malformed", lambda c: _raw("k1", KEY, _sign(c).split(".", 2)[2].replace('"person"', '"admin"'))),
    # Signed bodies that would make parsing raise if they reached it (review of #253).
    "signed number too large for numeric": ("malformed", lambda c: _raw("k1", KEY, '{"a":1e1000000}')),
    "signed deep nesting": ("malformed", lambda c: _raw("k1", KEY, '{"a":' + "[" * 30000 + "]" * 30000 + "}")),
    "signed deep nesting of objects": ("malformed", lambda c: _raw("k1", KEY, '{"a":' * 20000 + '"x"' + "}" * 20000)),
    "signed expiry as a number": ("malformed", lambda c: _raw("k1", KEY, _with(c, "expires", 99999999999))),
    "signed expiry as a huge number": ("malformed", lambda c: _raw("k1", KEY, _with(c, "expires", 10 ** 400))),
    "signed list of lists": ("malformed", lambda c: _raw("k1", KEY, _with(c, "roles", [["editor"]]))),
    "signed object member": ("malformed", lambda c: _raw("k1", KEY, _with(c, "subject", {"id": "p-alice"}))),
    "signed true and null": ("malformed", lambda c: _raw("k1", KEY, _with(c, "groups", [True, None]))),
    "signed escaped NUL": ("malformed", lambda c: _raw("k1", KEY, _with(c, "subject", r"p-\u0000alice", raw=True))),
    "signed lone surrogate": ("malformed", lambda c: _raw("k1", KEY, _with(c, "subject", r"p-\ud800alice", raw=True))),
    "signed bad escape": ("malformed", lambda c: _raw("k1", KEY, _with(c, "subject", r"p-\qalice", raw=True))),
    "signed body with white space": ("malformed", lambda c: _raw("k1", KEY, _sign(c).split(".", 2)[2].replace(",", ", ", 1))),
    "signed lifetime beyond the maximum": ("expired", lambda c: _too_long(c)),
}


def _with(connection, member, value, *, raw=False):
    """A correctly signed body of this transaction with one member replaced, as signed JSON text."""
    members = json.loads(_sign(connection).split(".", 2)[2])
    members[member] = "@@" if raw else value
    text = json.dumps(members, separators=(",", ":"), ensure_ascii=False)
    return text.replace('"@@"', '"' + value + '"') if raw else text


def _too_long(connection):
    facts = _facts(connection.execute(FACTS_SQL).fetchone())
    expires = str(int(expires_at(facts.started, MAX_LIFETIME_SECONDS)) + 1)
    return _raw("k1", KEY, body(ALICE, SCHEMA, facts, expires))


@pytest.mark.parametrize("role", [PERSON, BATCH])
@pytest.mark.parametrize("name", BAD)
def test_every_bad_value_is_no_access_for_rules_and_an_error_for_the_session(login, name, role):
    cause, make = BAD[name]
    with login.transaction():
        rules, session = _answers(login, role, make(login))
    assert rules == (NO_ACCESS if role == PERSON else (False,))
    assert session == ("28000", f"umf identity refused: {cause}")


def test_the_longest_lifetime_the_signer_allows_is_accepted(login):
    with login.transaction():
        assert _answers(login, PERSON, _sign(login, lifetime=MAX_LIFETIME_SECONDS))[0][1] is True


def _one_fact_changed(connection, member, change):
    """Rule and session answers for a value signed with this transaction's facts but one."""
    facts = _facts(connection.execute(FACTS_SQL).fetchone())
    assert _answers(connection, PERSON, _sign(connection, facts=facts))[0][1] is True
    changed = TransactionFacts(**{**facts.__dict__, member: change(getattr(facts, member))})
    assert changed != facts
    return _answers(connection, PERSON, _sign(connection, facts=changed))


def test_value_signed_for_another_connection_number_alone_is_refused(login):
    with login.transaction():
        rules, session = _one_fact_changed(login, "pid", lambda pid: str(int(pid) + 1))
    assert rules == NO_ACCESS and session[1] == "umf identity refused: wrong-transaction"


def test_value_signed_for_a_start_one_microsecond_off_alone_is_refused(login):
    def later(started):
        whole, _, fraction = started.partition(".")
        micros = int(whole) * 10 ** 6 + int(fraction.ljust(6, "0")) + 1
        return f"{micros // 10 ** 6}.{micros % 10 ** 6:06d}"
    with login.transaction():
        rules, session = _one_fact_changed(login, "started", later)
    assert rules == NO_ACCESS and session[1] == "umf identity refused: wrong-transaction"


def test_value_from_an_earlier_transaction_in_the_same_message_is_refused_by_its_virtual_id(login):
    # Same connection and same start time: only the virtual transaction id tells them apart.
    rows = []
    with login.cursor() as cursor:
        cursor.execute(f"BEGIN; {FACTS_SQL}; COMMIT; BEGIN; {FACTS_SQL}")
        while True:
            if cursor.description is not None:
                rows.extend(cursor.fetchall())
            if not cursor.nextset():
                break
    try:
        earlier, current = _facts(rows[0]), _facts(rows[1])
        assert (earlier.pid, earlier.started) == (current.pid, current.started) and earlier.vxid != current.vxid
        rules, session = _answers(login, PERSON, _sign(login, facts=earlier))
        assert _answers(login, PERSON, _sign(login, facts=current))[0][1] is True
    finally:
        login.execute("ROLLBACK")
    assert rules == NO_ACCESS and session[1] == "umf identity refused: wrong-transaction"


def test_expired_value_is_refused(login):
    with login.transaction():
        value = _sign(login, lifetime=1)
        started = float(login.execute(FACTS_SQL).fetchone()[1])
        time.sleep(max(0.0, started + 2.1 - time.time()))
        rules, session = _answers(login, PERSON, value)
    assert rules == NO_ACCESS and session[1] == "umf identity refused: expired"


def test_value_used_on_a_login_the_installation_does_not_name_is_refused(cluster):
    admin = cluster["admin"]
    with admin.transaction():
        value = _sign(admin)
        rules, session = _answers(admin, PERSON, value)
    assert rules == NO_ACCESS and session[1] == "umf identity refused: wrong-login"


def test_value_from_another_connection_is_refused(cluster, login):
    with (psycopg.connect(host=cluster["sockets"], port=PORT, dbname="postgres", user=LOGIN, autocommit=True) as other,
          other.transaction(), login.transaction()):
        value = _sign(other)
        rules, session = _answers(login, PERSON, value)
    assert rules == NO_ACCESS and session[1] == "umf identity refused: wrong-transaction"


def test_value_does_not_work_in_a_later_transaction(login):
    with login.transaction():
        value = _sign(login)
    with login.transaction():
        rules, session = _answers(login, PERSON, value)
    assert rules == NO_ACCESS and session[1] == "umf identity refused: wrong-transaction"


def test_value_left_on_the_connection_for_the_whole_session_is_refused_next_time(login):
    with login.transaction():
        login.execute("SELECT pg_catalog.set_config('umf.identity', %s, false)", (_sign(login),))
    with login.transaction():
        rules, session = _answers(login, PERSON, None)
    assert rules == NO_ACCESS and session[1] == "umf identity refused: wrong-transaction"
    login.execute("RESET umf.identity")


def test_transactions_sent_in_one_message_share_a_start_time_but_not_a_virtual_id(login):
    with login.cursor() as cursor:
        cursor.execute(f"BEGIN; {FACTS_SQL}; COMMIT; BEGIN; {FACTS_SQL}; COMMIT AND CHAIN; {FACTS_SQL}; COMMIT")
        rows = []
        while True:
            if cursor.description is not None:
                rows.extend(cursor.fetchall())
            if not cursor.nextset():
                break
    assert len(rows) == 3 and len({r[1] for r in rows}) == 1 and len({r[2] for r in rows}) == 3


def test_value_does_not_work_after_commit_and_chain(login):
    login.execute("BEGIN")
    try:
        value = _sign(login)
        login.execute("COMMIT AND CHAIN")
        rules, session = _answers(login, PERSON, value)
    finally:
        login.execute("ROLLBACK")
    assert rules == NO_ACCESS and session[1] == "umf identity refused: wrong-transaction"


def test_value_does_not_work_after_commit_in_the_same_message(login):
    login.execute("BEGIN")
    value = _sign(login)
    quoted = value.replace("'", "''")
    with login.cursor() as cursor:
        cursor.execute(f"COMMIT; BEGIN; SET LOCAL ROLE {PERSON}; SELECT pg_catalog.set_config('umf.identity', '{quoted}', true); {RULES}")
        while cursor.nextset():
            pass
        row = cursor.fetchone()
    login.execute("ROLLBACK")
    assert row == NO_ACCESS


def test_nothing_carries_over_after_an_error(login):
    with pytest.raises(psycopg.errors.DivisionByZero), login.transaction():
        login.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(PERSON)))
        login.execute(SET_SQL, (_sign(login),))
        login.execute("SELECT 1/0")
    with login.transaction():
        assert _answers(login, PERSON, None)[1][1] == "umf identity refused: not-stated"


def test_keys_and_internal_functions_are_out_of_reach(login):
    for role, statement in [
        (PERSON, f"SELECT * FROM {_f('umf_identity_keys')}"),
        (BATCH, f"SELECT * FROM {_f('umf_identity_keys')}"),
        (None, f"SELECT * FROM {_f('umf_identity_keys')}"),
        (PERSON, f"SELECT {_f('umf_identity_check(%s)')}"),
        (PERSON, f"SELECT {_f('umf_identity_signature(%s, %s)')}"),
        (BATCH, f"SELECT {_f('umf_identity_person()')}"),
        (None, f"SELECT {_f('umf_identity_session(%s)')}"),
    ]:
        with pytest.raises(psycopg.errors.InsufficientPrivilege), login.transaction():
            if role:
                login.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(role)))
            login.execute(statement, ("person",) * statement.count("%s"))


def test_catalog_marks_every_function_restricted_definer_and_owned_by_the_owner(cluster):
    rows = cluster["admin"].execute("""SELECT p.proname, p.proparallel, p.prosecdef, p.provolatile, r.rolname, p.proconfig
FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
JOIN pg_catalog.pg_roles r ON r.oid = p.proowner WHERE n.nspname = %s ORDER BY 1""", (SCHEMA,)).fetchall()
    assert len(rows) == 8
    assert all(row[1:] == ("r", True, "s", OWNER, ["search_path=pg_catalog, pg_temp"]) for row in rows)
