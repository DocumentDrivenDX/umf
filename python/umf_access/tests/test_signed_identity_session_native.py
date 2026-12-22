# SPDX-License-Identifier: MIT OR Apache-2.0
"""Sessions on the `umf.signed-identity/0.1` profile, on PostgreSQL 18 (CONTRACT-087 Session, SD-034 slice 3).

Many people through one person role: each lease signs for its own transaction, the database
verifies before any operation, nothing carries over to the next use of the connection, and a
caller's transaction has one identity. Fabricated people and keys, on the Unix-socket-only
cluster of `test_tolerated_functions_native.py`.
"""
from __future__ import annotations

import asyncio
import contextlib
import threading

import psycopg
import pytest
from psycopg import sql
from test_signed_identity_install_native import (  # noqa: F401 -- `host_login` is a fixture
    KEY,
    _install,
    host_login,
)
from test_tolerated_functions_native import admin, cli_database, world  # noqa: F401 -- fixtures
from umf_access.lifecycle.identity_functions import (
    FACTS_SQL,
    SET_SQL,
    remove_identity_key,
    write_identity_key,
)
from umf_access.lifecycle.outcome_schema import _outcome_steps
from umf_access.unified import SessionPolicy
from umf_access.unified.session_async import AsyncSession
from umf_access.unified.session_policy import SessionError
from umf_access.unified.session_sync import SyncSession
from umf_access.unified.shared_session import SharedRolePolicy
from umf_access.unified.signed_identity import (
    IdentitySigner,
    IdentityStatement,
    TransactionFacts,
)

ALICE = IdentityStatement("person", "u:1001", roles=("reviewer",), groups=("g:team",))
BOB = IdentityStatement("person", "u:1002")
JOB = IdentityStatement("batch", "batch:application")
OTHER_KEY = bytes(range(128, 160))


@pytest.fixture()
def shared(world, cli_database, host_login):  # noqa: F811
    with psycopg.connect(cli_database, autocommit=True) as db:
        yield _install(db, world)


def _policy(shared, **changes):
    cfg = shared.cfg
    values = {"person_role": cfg["personRole"], "batch_role": cfg["batchRole"], "schema": cfg["schema"],
              "signer": IdentitySigner("k1", KEY), "host_login": "sid_host"}
    return SharedRolePolicy(**{**values, **changes})


def _dsn(shared, user="sid_host"):
    info = shared.db.info
    return f"host={info.host} port={info.port} dbname={info.dbname} user={user}"


def _session(shared, *, owner="adapter", connection=None, **changes):
    @contextlib.contextmanager
    def factory(_identity):
        if connection is not None:
            yield connection
        else:
            with psycopg.connect(_dsn(shared), autocommit=True) as db:
                yield db
    return SyncSession(factory, _policy(shared, **changes), transaction_owner=owner)


def _notes(shared):
    return sql.SQL("{}.notes").format(sql.Identifier(shared.cfg["schema"]))


def _ids(native, shared):
    return sorted(r[0] for r in native.execute(sql.SQL("SELECT id FROM {}").format(_notes(shared))))


def _seed(session, shared):
    for person, ids in ((ALICE, ("a1", "a2")), (BOB, ("b1",))):
        with session.open(person, read_only=False) as native:
            for note in ids:
                native.execute(sql.SQL("INSERT INTO {} (id, owner) VALUES (%s, %s)").format(_notes(shared)),
                               (note, person.subject))


def test_people_stay_apart_also_with_one_prepared_statement(shared):
    with psycopg.connect(_dsn(shared), autocommit=True) as db:
        session = _session(shared, owner="caller", connection=db)
        _seed(_session(shared), shared)
        query = sql.SQL("SELECT id FROM {} ORDER BY id").format(_notes(shared))
        for person, expected in ((ALICE, ["a1", "a2"]), (BOB, ["b1"]), (ALICE, ["a1", "a2"])):
            with db.transaction():
                db.execute("SET TRANSACTION READ ONLY")
                with session.open(person) as native:
                    assert [r[0] for r in native.execute(query, prepare=True)] == expected
        with _session(shared).open(JOB) as native:
            assert _ids(native, shared) == ["a1", "a2", "b1"]


def test_a_bad_identity_is_an_error_for_a_umf_call_also_on_an_empty_table(shared):
    for changes in ({"signer": IdentitySigner("k9", KEY)}, {"signer": IdentitySigner("k1", OTHER_KEY)}):
        with pytest.raises(SessionError, match="signed identity refused"), _session(shared, **changes).open(ALICE):
            pytest.fail("a lease opened under a key the installation does not hold")


def test_a_lease_runs_only_on_the_named_login(admin, shared):  # noqa: F811
    with pytest.raises(SessionError), _session(shared, host_login="sid_elsewhere").open(ALICE):
        pytest.fail("a lease opened on a login the installation does not name")
    admin.execute("CREATE ROLE sid_jobs LOGIN")
    admin.execute(sql.SQL("GRANT {} TO sid_jobs WITH SET TRUE, INHERIT FALSE").format(
        sql.Identifier(shared.cfg["batchRole"])))
    with pytest.raises(SessionError), _session(shared, batch_login="sid_jobs").open(JOB):
        pytest.fail("a batch lease opened on the host login while a batch login is named")


class _CountingSigner(IdentitySigner):
    signed: list[str]

    def __post_init__(self) -> None:
        super().__post_init__()
        object.__setattr__(self, "signed", [])

    def sign(self, statement, *, schema, facts):
        self.signed.append(statement.subject)
        return super().sign(statement, schema=schema, facts=facts)


def test_nothing_is_signed_for_a_connection_on_another_login(shared):
    signer = _CountingSigner("k1", KEY)
    with pytest.raises(SessionError), _session(shared, host_login="sid_elsewhere", signer=signer).open(ALICE):
        pytest.fail("a lease opened on a login the policy does not name")
    assert signer.signed == []


def test_a_policy_naming_a_login_the_installation_does_not_name_gets_no_access(admin, shared):  # noqa: F811
    admin.execute("CREATE ROLE sid_other LOGIN")
    admin.execute(sql.SQL("GRANT {} TO sid_other WITH SET TRUE, INHERIT FALSE").format(
        sql.Identifier(shared.cfg["personRole"])))
    _seed(_session(shared), shared)

    @contextlib.contextmanager
    def other(_identity):
        with psycopg.connect(_dsn(shared, "sid_other"), autocommit=True) as db:
            yield db

    session = SyncSession(other, _policy(shared, host_login="sid_other"))
    with pytest.raises(SessionError, match="signed identity refused"), session.open(ALICE):
        pytest.fail("a lease opened on a login the installation does not name")
    with psycopg.connect(_dsn(shared, "sid_other"), autocommit=True) as db, db.transaction():
        db.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(shared.cfg["personRole"])))
        facts = db.execute(FACTS_SQL).fetchone()
        value = IdentitySigner("k1", KEY).sign(ALICE, schema=shared.cfg["schema"], facts=TransactionFacts(*facts))
        db.execute(SET_SQL, (value,))
        assert _ids(db, shared) == []


def _left_over(db):
    return db.execute("SELECT current_user, pg_catalog.current_setting('umf.identity', true)").fetchone()


def test_nothing_carries_over_after_commit_error_or_cancel(shared):
    session_user = "sid_host"
    _seed(_session(shared), shared)
    with psycopg.connect(_dsn(shared), autocommit=True) as db:
        session = _session(shared, connection=db)
        with session.open(ALICE) as native:
            assert _ids(native, shared) == ["a1", "a2"]
        assert _left_over(db) in ((session_user, ""), (session_user, None))
        with pytest.raises(ZeroDivisionError), session.open(ALICE):
            raise ZeroDivisionError
        assert _left_over(db) in ((session_user, ""), (session_user, None))
        timer = threading.Timer(0.5, db.cancel)
        timer.start()
        with pytest.raises(psycopg.errors.QueryCanceled), session.open(ALICE) as native:
            native.execute("SELECT pg_catalog.pg_sleep(5)")
        timer.cancel()
        assert _left_over(db) in ((session_user, ""), (session_user, None))


def test_a_value_set_for_the_whole_session_identifies_nobody(shared):
    _seed(_session(shared), shared)
    with psycopg.connect(_dsn(shared), autocommit=True) as db:
        captured = []
        with _session(shared, connection=db).open(ALICE) as native:
            captured.append(native.execute("SELECT pg_catalog.current_setting('umf.identity')").fetchone()[0])
        db.execute("SELECT pg_catalog.set_config('umf.identity', %s, false)", (captured[0],))
        with db.transaction():
            db.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(shared.cfg["personRole"])))
            assert _ids(db, shared) == []
        with _session(shared, connection=db).open(ALICE) as native:
            assert _ids(native, shared) == ["a1", "a2"]


def test_a_changed_value_during_the_lease_is_refused_at_its_end(shared):
    with pytest.raises(SessionError, match="identity changed"), _session(shared).open(ALICE) as native:
        native.execute("SELECT pg_catalog.set_config('umf.identity', '', true)")


def test_read_only_and_snapshot_leases_work(shared):
    _seed(_session(shared), shared)
    with _session(shared).open(ALICE) as native:
        assert native.execute("SHOW transaction_read_only").fetchone() == ("on",)
        assert _ids(native, shared) == ["a1", "a2"]

    async def snapshot():
        @contextlib.asynccontextmanager
        async def factory(_identity):
            async with await psycopg.AsyncConnection.connect(_dsn(shared), autocommit=True) as db:
                yield db
        session = AsyncSession(factory, _policy(shared))
        async with session._open_snapshot(ALICE) as native:
            isolation = await (await native.execute("SHOW transaction_isolation")).fetchone()
            rows = await (await native.execute(sql.SQL("SELECT id FROM {} ORDER BY id").format(_notes(shared)))).fetchall()
        async with session.open(BOB) as native:
            bob = await (await native.execute(sql.SQL("SELECT id FROM {}").format(_notes(shared)))).fetchall()
        with pytest.raises(SessionError, match="signed identity refused"):
            async with AsyncSession(factory, _policy(shared, signer=IdentitySigner("k9", KEY))).open(ALICE):
                pytest.fail("an async lease opened under a key the installation does not hold")
        return isolation, [r[0] for r in rows], [r[0] for r in bob]

    assert asyncio.run(snapshot()) == (("repeatable read",), ["a1", "a2"], ["b1"])


def test_a_caller_transaction_has_one_identity_and_gets_its_values_back(shared):
    _seed(_session(shared), shared)
    with psycopg.connect(_dsn(shared), autocommit=True) as db:
        session = _session(shared, owner="caller", connection=db)
        with db.transaction():
            db.execute("SELECT pg_catalog.set_config('umf.identity', 'before', true)")
            before = db.execute("SELECT current_user, pg_catalog.current_setting('search_path')").fetchone()
            for _ in range(2):
                with session.open(ALICE, read_only=False) as native:
                    assert _ids(native, shared) == ["a1", "a2"]
                assert _left_over(db) == ("sid_host", "before")
                assert db.execute("SELECT current_user, pg_catalog.current_setting('search_path')").fetchone() == before
            with pytest.raises(SessionError, match="one transaction has one identity"), session.open(BOB, read_only=False):
                pytest.fail("a second person in one transaction")
        with db.transaction(), session.open(BOB, read_only=False) as native:
            assert _ids(native, shared) == ["b1"]


def test_a_key_change_adds_switches_and_removes(shared):
    _seed(_session(shared), shared)
    with shared.db.transaction():
        shared.db.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(shared.cfg["ownerRole"])))
        write_identity_key(shared.db, shared.cfg["schema"], "k2", OTHER_KEY)
    for signer in (IdentitySigner("k1", KEY), IdentitySigner("k2", OTHER_KEY)):
        with _session(shared, signer=signer).open(ALICE) as native:
            assert _ids(native, shared) == ["a1", "a2"]
    with shared.db.transaction():
        shared.db.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(shared.cfg["ownerRole"])))
        remove_identity_key(shared.db, shared.cfg["schema"], "k1")
    with pytest.raises(SessionError, match="signed identity refused"), _session(shared).open(ALICE):
        pytest.fail("a lease opened under a removed key")
    with _session(shared, signer=IdentitySigner("k2", OTHER_KEY)).open(ALICE) as native:
        assert _ids(native, shared) == ["a1", "a2"]


def test_cursor_secrets_bind_the_signed_roles_and_groups(shared):
    policy, secret = _policy(shared), bytes(32)
    same = policy.cursor_secret(IdentityStatement("person", "u:1001", ("reviewer",), ("g:team",)), secret)
    assert same == policy.cursor_secret(ALICE, secret)
    for other in (IdentityStatement("person", "u:1001", (), ("g:team",)),
                  IdentityStatement("person", "u:1001", ("reviewer",), ()),
                  IdentityStatement("person", "u:1002", ("reviewer",), ("g:team",))):
        assert policy.cursor_secret(other, secret) != same


def test_the_per_person_policy_still_refuses_two_people_with_one_role(shared):
    with pytest.raises(ValueError, match="distinct native role"):
        SessionPolicy(people={"u:1001": shared.cfg["personRole"], "u:1002": shared.cfg["personRole"]},
                      batches={}, schema=shared.cfg["schema"])


def _outcomes(shared, native, owner, action, key_digest="a" * 64, row=None):
    steps = _outcome_steps(shared.cfg["schema"], owner, key_digest, action, row)
    value = None
    try:
        query = next(steps)
        while True:
            cursor = native.execute(query.statement, query.parameters)
            value = cursor.fetchone() if query.kind == "one" else None
            query = steps.send(value)
    except StopIteration as done:
        return done.value


_RECEIPT = {"invocationDigest": "1" * 64, "scopeDigest": "2" * 64, "payload": "{}", "signature": "3" * 64}
_ALICE, _BOB, _JOB = ("person", ALICE.subject), ("person", BOB.subject), ("batch", JOB.subject)


def test_a_saved_result_is_found_by_its_subject_and_written_once(shared):
    with _session(shared).open(ALICE, read_only=False) as native:
        _outcomes(shared, native, _ALICE, "lock")
        assert _outcomes(shared, native, _ALICE, "read") is None
        _outcomes(shared, native, _ALICE, "insert", row=_RECEIPT)
    with _session(shared).open(ALICE, read_only=False) as native:
        assert _outcomes(shared, native, _ALICE, "read") == ("1" * 64, "2" * 64, "{}", "3" * 64)
        native.execute("SAVEPOINT retry")
        with pytest.raises(psycopg.errors.UniqueViolation):
            _outcomes(shared, native, _ALICE, "insert", row=_RECEIPT)
        native.execute("ROLLBACK TO SAVEPOINT retry")


def test_another_subject_with_the_same_key_cannot_see_or_replay_a_saved_result(shared):
    with _session(shared).open(ALICE, read_only=False) as native:
        _outcomes(shared, native, _ALICE, "insert", row=_RECEIPT)
    for statement, owner in ((BOB, _BOB), (JOB, _JOB)):
        with _session(shared).open(statement, read_only=False) as native:
            assert _outcomes(shared, native, owner, "read") is None
            assert _outcomes(shared, native, _ALICE, "read") is None
            native.execute("SAVEPOINT replay")
            with pytest.raises(psycopg.errors.InsufficientPrivilege):
                _outcomes(shared, native, _ALICE, "insert", row=_RECEIPT)
            native.execute("ROLLBACK TO SAVEPOINT replay")
            _outcomes(shared, native, owner, "insert", row=_RECEIPT)


def test_direct_sql_sees_only_the_signed_subjects_saved_results(shared):
    for statement, owner in ((ALICE, _ALICE), (JOB, _JOB)):
        with _session(shared).open(statement, read_only=False) as native:
            _outcomes(shared, native, owner, "insert", row=_RECEIPT)
    outcomes = sql.SQL("SELECT subject_kind, subject FROM {}.umf_lifecycle_outcomes").format(
        sql.Identifier(shared.cfg["schema"]))
    with psycopg.connect(_dsn(shared), autocommit=True) as db:
        for role, value, expected in ((shared.cfg["personRole"], None, []),
                                      (shared.cfg["batchRole"], None, []),
                                      (shared.cfg["personRole"], BOB, []),
                                      (shared.cfg["personRole"], ALICE, [_ALICE]),
                                      (shared.cfg["batchRole"], JOB, [_JOB])):
            with db.transaction():
                db.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(role)))
                if value is not None:
                    facts = TransactionFacts(*db.execute(FACTS_SQL).fetchone())
                    db.execute(SET_SQL, (IdentitySigner("k1", KEY).sign(value, schema=shared.cfg["schema"], facts=facts),))
                assert [tuple(r) for r in db.execute(outcomes)] == expected
