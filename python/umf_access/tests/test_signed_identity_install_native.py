# SPDX-License-Identifier: MIT OR Apache-2.0
"""Installing the proposed `umf.signed-identity/0.1` profile on PostgreSQL 18 (CONTRACT-087, SD-034 slice 2).

A new installation on the profile: people nobody prepared reach only their own rows, every rule
verifies the signed identity, batch rules need a batch identity, and the lifecycle checks refuse a
changed function or an exposed key. Fabricated people and keys, on the Unix-socket-only cluster of
`test_tolerated_functions_native.py`.
"""
from __future__ import annotations

import contextlib
import json
import uuid

import psycopg
import pytest
from psycopg import sql
from test_tolerated_change_native import Installation
from test_tolerated_functions_native import (  # noqa: F401 -- `admin`, `world` and `cli_database` are fixtures
    EXTRA,
    LAKEBASE,
    OTHER,
    admin,
    cli_database,
    world,
)
from umf_access.lifecycle.catalog import CatalogError
from umf_access.lifecycle.identity_functions import (
    FACTS_SQL,
    SET_SQL,
    write_identity_key,
)
from umf_access.unified.signed_identity import (
    IdentityStatement,
    TransactionFacts,
    sign_identity,
)
from umf_codegen import compile_table_deployment

PROFILE = "umf.signed-identity/0.1"
KEY = bytes(range(64, 96))
OTHER_KEY = bytes(range(160, 192))
ALICE = IdentityStatement("person", "u:1001")
BOB = IdentityStatement("person", "u:1002")
JOB = IdentityStatement("batch", "batch:application")


class Shared(Installation):
    def __init__(self, db, world, **extra):
        super().__init__(db, world)
        self.cfg = {**self.cfg, "groupRoles": {}, "identityProfile": PROFILE, "identityHostLogin": "sid_host",
                    "toleratedFunctions": LAKEBASE, **extra}

    def bundle(self, names=None, *, revised=False):
        result = compile_table_deployment(self._revised() if revised else self.text, configuration=self.cfg)
        assert result["status"] == "compiled", result
        return result["bundle"]

    def keys(self):
        return sql.SQL("{}.umf_identity_keys").format(sql.Identifier(self.cfg["schema"]))

    def as_owner(self, statement, params=()):
        with self.db.transaction():
            self.db.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(self.cfg["ownerRole"])))
            self.db.execute(statement, params)


@pytest.fixture(scope="module")
def host_login(admin, world):  # noqa: F811
    """The host's login: SET-only membership in the person and batch roles, as CONTRACT-087 requires."""
    cfg = world["configuration"]
    admin.execute("CREATE ROLE sid_host LOGIN")
    admin.execute(sql.SQL("GRANT {}, {} TO sid_host WITH SET TRUE, INHERIT FALSE").format(
        sql.Identifier(cfg["personRole"]), sql.Identifier(cfg["batchRole"])))
    return "sid_host"


def _install(db, world, **extra):
    shared = Shared(db, world, **extra)
    shared.advance(shared.plan(shared.bundle()))
    with db.transaction():
        db.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(shared.cfg["ownerRole"])))
        write_identity_key(db, shared.cfg["schema"], "k1", KEY)
    return shared


@pytest.fixture()
def installed(world, cli_database, host_login):  # noqa: F811
    with psycopg.connect(cli_database, autocommit=True) as db:
        yield _install(db, world)


@pytest.fixture()
def host(installed, cli_database):  # noqa: F811
    info = installed.db.info
    with psycopg.connect(host=info.host, port=info.port, dbname=info.dbname, user="sid_host", autocommit=True) as db:
        yield db


@contextlib.contextmanager
def acting(db, cfg, role, statement=None, *, key=KEY, value=None):
    """One transaction as `role`, with `statement` signed for it (or `value` stated as given)."""
    with db.transaction():
        db.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(cfg[role])))
        if statement is not None:
            facts = TransactionFacts(*db.execute(FACTS_SQL).fetchone())
            value = sign_identity("k1", key, statement, schema=cfg["schema"], facts=facts)
        if value is not None:
            db.execute(SET_SQL, (value,))
        yield db


def _notes(cfg):
    return sql.SQL("{}.notes").format(sql.Identifier(cfg["schema"]))


def _ids(db, cfg, where=sql.SQL("TRUE"), params=()):
    return sorted(r[0] for r in db.execute(sql.SQL("SELECT id FROM {} WHERE ").format(_notes(cfg)) + where, params))


def _insert(db, cfg, note_id, owner):
    db.execute(sql.SQL("INSERT INTO {} (id, owner) VALUES (%s, %s)").format(_notes(cfg)), (note_id, owner))


def _seed(host, cfg):
    for person, ids in ((ALICE, ("a1", "a2")), (BOB, ("b1",))):
        with acting(host, cfg, "personRole", person) as db:
            for note_id in ids:
                _insert(db, cfg, note_id, person.subject)


def test_people_never_prepared_reach_only_their_own_rows(installed, host):
    cfg = installed.cfg
    _seed(host, cfg)
    with acting(host, cfg, "personRole", ALICE) as db:
        assert _ids(db, cfg) == ["a1", "a2"]
        updated = db.execute(sql.SQL("UPDATE {} SET owner = owner").format(_notes(cfg))).rowcount
        assert updated == 2
    with acting(host, cfg, "personRole", BOB) as db:
        assert _ids(db, cfg) == ["b1"]
    with pytest.raises(psycopg.errors.InsufficientPrivilege), acting(host, cfg, "personRole", ALICE) as db:
        _insert(db, cfg, "x1", BOB.subject)


BAD_VALUES = {
    "not stated": lambda db, cfg: None,
    "garbage": lambda db, cfg: "k1." + "0" * 64 + ".{}",
    "another key": lambda db, cfg: sign_identity("k1", OTHER_KEY, ALICE, schema=cfg["schema"],
                                                 facts=TransactionFacts(*db.execute(FACTS_SQL).fetchone())),
    "a batch identity": lambda db, cfg: sign_identity("k1", KEY, JOB, schema=cfg["schema"],
                                                      facts=TransactionFacts(*db.execute(FACTS_SQL).fetchone())),
}


@pytest.mark.parametrize("bad", list(BAD_VALUES))
def test_without_a_valid_identity_direct_sql_sees_the_same_empty_answer(installed, host, bad):
    cfg = installed.cfg
    _seed(host, cfg)
    with host.transaction():
        host.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(cfg["personRole"])))
        value = BAD_VALUES[bad](host, cfg)
        if value is not None:
            host.execute(SET_SQL, (value,))
        for where, params in ((sql.SQL("TRUE"), ()), (sql.SQL("id = %s"), ("a1",)), (sql.SQL("id = %s"), ("zz",)),
                              (sql.SQL("id > %s"), ("a",)), (sql.SQL("id > %s"), ("zz",))):
            assert _ids(host, cfg, where, params) == []
        assert host.execute(sql.SQL("UPDATE {} SET owner = owner").format(_notes(cfg))).rowcount == 0
        assert host.execute(sql.SQL("DELETE FROM {}").format(_notes(cfg))).rowcount == 0
    with pytest.raises(psycopg.errors.InsufficientPrivilege), host.transaction():
        host.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(cfg["personRole"])))
        value = BAD_VALUES[bad](host, cfg)
        if value is not None:
            host.execute(SET_SQL, (value,))
        _insert(host, cfg, "x1", ALICE.subject)


def test_batch_rules_need_a_batch_identity(installed, host):
    cfg = installed.cfg
    _seed(host, cfg)
    with acting(host, cfg, "personRole", ALICE) as db:
        db.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(cfg["batchRole"])))
        assert _ids(db, cfg) == [], "a person's transaction switched to the batch role reads nothing"
    with acting(host, cfg, "batchRole") as db:
        assert _ids(db, cfg) == []
    with acting(host, cfg, "batchRole", JOB) as db:
        assert _ids(db, cfg) == ["a1", "a2", "b1"]
    with acting(host, cfg, "personRole", JOB) as db:
        assert _ids(db, cfg) == []


@pytest.mark.parametrize("role", [None, "personRole", "batchRole"])
def test_the_host_login_and_its_roles_cannot_read_the_key(installed, host, role):
    with pytest.raises(psycopg.errors.InsufficientPrivilege), host.transaction():
        if role is not None:
            host.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(installed.cfg[role])))
        host.execute(sql.SQL("SELECT * FROM {}").format(installed.keys()))


@pytest.mark.parametrize("settings,refused", [
    ({"log_statement": "mod"}, True),
    ({"log_statement": "all"}, True),
    ({"log_min_duration_statement": "0"}, True),
    ({"log_transaction_sample_rate": "0.5"}, True),
    ({"log_parameter_max_length_on_error": "-1"}, True),
    ({"log_statement": "all", "log_parameter_max_length": "0"}, False),
    ({}, False),
])
def test_a_key_is_not_written_while_the_session_could_log_it(installed, settings, refused):
    db, cfg = installed.db, installed.cfg

    def write():
        with db.transaction():
            for name, value in settings.items():
                db.execute("SELECT pg_catalog.set_config(%s, %s, true)", (name, value))
            db.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(cfg["ownerRole"])))
            write_identity_key(db, cfg["schema"], "k2", KEY)

    if refused:
        with pytest.raises(CatalogError, match="identity-key-logged"):
            write()
    else:
        write()
    with db.transaction():
        db.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(cfg["ownerRole"])))
        written = db.execute(sql.SQL("SELECT count(*) FROM {} WHERE key_id = 'k2'").format(installed.keys())).fetchone()
    assert written == ((0,) if refused else (1,))


def _login(admin, cfg, roles, name=None):  # noqa: F811
    """A fresh login with SET-only membership in `roles` (configuration keys)."""
    name = name or "sid_login_" + uuid.uuid4().hex[:8]
    admin.execute(sql.SQL("CREATE ROLE {} LOGIN").format(sql.Identifier(name)))
    for role in roles:
        admin.execute(sql.SQL("GRANT {} TO {} WITH SET TRUE, INHERIT FALSE").format(
            sql.Identifier(cfg[role]), sql.Identifier(name)))
    return name


def _grant(admin, role, login, options="SET TRUE, INHERIT FALSE"):  # noqa: F811
    admin.execute(sql.SQL("GRANT {} TO {} WITH " + options).format(sql.Identifier(role), sql.Identifier(login)))


_CHANGES = {
    "inherits the person role": lambda admin, cfg, login: (
        admin.execute(sql.SQL("REVOKE {} FROM {}").format(sql.Identifier(cfg["personRole"]), sql.Identifier(login))),
        _grant(admin, cfg["personRole"], login, "SET TRUE, INHERIT TRUE")),
    "administers the person role": lambda admin, cfg, login: _grant(admin, cfg["personRole"], login, "ADMIN TRUE"),
    "lacks the batch role": lambda admin, cfg, login: admin.execute(
        sql.SQL("REVOKE {} FROM {}").format(sql.Identifier(cfg["batchRole"]), sql.Identifier(login))),
    "cannot log in": lambda admin, cfg, login: admin.execute(sql.SQL("ALTER ROLE {} NOLOGIN").format(sql.Identifier(login))),
    "can create roles": lambda admin, cfg, login: admin.execute(
        sql.SQL("ALTER ROLE {} CREATEROLE").format(sql.Identifier(login))),
    "can switch to the owner": lambda admin, cfg, login: _grant(admin, cfg["ownerRole"], login),
    "reaches the person role through another role": lambda admin, cfg, login: (
        admin.execute(sql.SQL("CREATE ROLE {}").format(sql.Identifier(login + "_via"))),
        _grant(admin, cfg["personRole"], login + "_via"),
        _grant(admin, login + "_via", login)),
    "reaches a key reader": lambda admin, cfg, login: _grant(admin, EXTRA, login),
    "can switch to a role that bypasses row security": lambda admin, cfg, login: (
        admin.execute(sql.SQL("CREATE ROLE {} NOLOGIN BYPASSRLS").format(sql.Identifier(login + "_bypass"))),
        _grant(admin, login + "_bypass", login)),
}


@pytest.mark.parametrize("change", sorted(_CHANGES))
def test_a_host_login_with_more_or_other_rights_is_refused(admin, world, cli_database, change):  # noqa: F811
    cfg = world["configuration"]
    login = _login(admin, cfg, ("personRole", "batchRole"))
    with psycopg.connect(cli_database, autocommit=True) as db:
        shared = _install(db, world, identityHostLogin=login, identityKeyReaders=[EXTRA])
        assert shared.inspect()["generation"] == 1
        _CHANGES[change](admin, cfg, login)
        assert shared.inspect() == "identity-login-invalid"


@pytest.mark.parametrize("path", ["a NOINHERIT role holding pg_read_all_data",
                                  "a grant of pg_write_all_data without INHERIT"])
def test_a_role_that_can_switch_to_a_reader_of_the_key_is_exposed(admin, world, cli_database, host_login, path):  # noqa: F811
    name = "sid_switch_" + uuid.uuid4().hex[:8]
    with psycopg.connect(cli_database, autocommit=True) as db:
        shared = _install(db, world)
        try:
            if path.startswith("a NOINHERIT"):
                admin.execute(sql.SQL("CREATE ROLE {} NOINHERIT").format(sql.Identifier(name)))
                _grant(admin, "pg_read_all_data", name, "SET TRUE")
            else:
                admin.execute(sql.SQL("CREATE ROLE {}").format(sql.Identifier(name)))
                _grant(admin, "pg_write_all_data", name)
            assert db.execute("SELECT has_table_privilege(%s, %s::regclass, 'SELECT,UPDATE')",
                              (name, f'"{shared.cfg["schema"]}".umf_identity_keys')).fetchone() == (False,)
            assert shared.inspect() == "identity-key-exposed"
        finally:
            admin.execute(sql.SQL("DROP ROLE {}").format(sql.Identifier(name)))


def test_members_of_a_named_reader_are_accepted_with_it(admin, world, cli_database, host_login):  # noqa: F811
    name = "sid_member_" + uuid.uuid4().hex[:8]
    with psycopg.connect(cli_database, autocommit=True) as db:
        shared = _install(db, world, identityKeyReaders=[EXTRA])
        shared.as_owner(sql.SQL("GRANT SELECT ON {} TO {}").format(shared.keys(), sql.Identifier(EXTRA)))
        admin.execute(sql.SQL("CREATE ROLE {}").format(sql.Identifier(name)))
        _grant(admin, EXTRA, name, "INHERIT TRUE")
        assert shared.inspect()["generation"] == 1


def test_a_host_login_that_can_read_the_key_is_refused(admin, world, cli_database, host_login):  # noqa: F811
    login = _login(admin, world["configuration"], ("personRole", "batchRole"))
    with psycopg.connect(cli_database, autocommit=True) as db:
        shared = _install(db, world, identityHostLogin=login)
        shared.as_owner(sql.SQL("GRANT SELECT ON {} TO {}").format(shared.keys(), sql.Identifier(login)))
        assert shared.inspect() == "identity-login-invalid"


def test_a_missing_host_login_is_refused(world, cli_database):  # noqa: F811
    with psycopg.connect(cli_database, autocommit=True) as db:
        shared = Shared(db, world, identityHostLogin="sid_nobody")
        assert shared.apply(shared.plan(shared.bundle())) == "identity-login-invalid"


def test_a_separate_batch_login_holds_only_the_batch_role(admin, world, cli_database):  # noqa: F811
    cfg = world["configuration"]
    host = _login(admin, cfg, ("personRole",))
    jobs = _login(admin, cfg, ("batchRole",))
    with psycopg.connect(cli_database, autocommit=True) as db:
        shared = _install(db, world, identityHostLogin=host, identityBatchLogin=jobs)
        assert shared.inspect()["generation"] == 1
        _grant(admin, cfg["batchRole"], host)
        assert shared.inspect() == "identity-login-invalid"
        admin.execute(sql.SQL("REVOKE {} FROM {}").format(sql.Identifier(cfg["batchRole"]), sql.Identifier(host)))
        assert shared.inspect()["generation"] == 1
        _grant(admin, cfg["personRole"], jobs)
        assert shared.inspect() == "identity-login-invalid"


def test_generation_ingress_is_refused_on_the_signed_identity_profile(installed):
    result = installed.compile(installed.bundle(revised=True), {"version": "umf.table-migration-options/0.6", "backfills": [], "concurrentIndexes": [],
                                                                  "reviewedChanges": [], "validations": []})
    assert result["status"] != "compiled"
    assert "Generation ingress (G11) is not qualified with the signed-identity profile" in json.dumps(result)


def test_a_changed_function_is_refused_by_inspection(installed):
    assert installed.inspect()["generation"] == 1
    schema = sql.Identifier(installed.cfg["schema"])
    installed.as_owner(sql.SQL("""CREATE OR REPLACE FUNCTION {}.umf_identity_person_verified() RETURNS pg_catalog.bool
LANGUAGE sql STABLE PARALLEL RESTRICTED SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$SELECT true$$""").format(schema))
    assert installed.inspect() == "identity-catalog-mismatch"


def test_an_extra_reader_of_the_key_is_refused_unless_the_operator_names_it(world, cli_database, host_login):  # noqa: F811
    with psycopg.connect(cli_database, autocommit=True) as db:
        named = _install(db, world, identityKeyReaders=[EXTRA])
        named.as_owner(sql.SQL("GRANT SELECT ON {} TO {}").format(named.keys(), sql.Identifier(EXTRA)))
        assert named.inspect()["generation"] == 1
        named.as_owner(sql.SQL("GRANT SELECT ON {} TO {}").format(named.keys(), sql.Identifier(OTHER)))
        assert named.inspect() == "identity-key-exposed"


def test_grants_a_platform_makes_on_the_new_key_table_are_taken_back(world, cli_database, host_login):  # noqa: F811
    with psycopg.connect(cli_database, autocommit=True) as db:
        db.execute(sql.SQL("""CREATE FUNCTION public.sid_platform_grant() RETURNS event_trigger LANGUAGE plpgsql
SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE item record;
BEGIN
  FOR item IN SELECT * FROM pg_event_trigger_ddl_commands() WHERE object_type = 'table' LOOP
    EXECUTE format('GRANT SELECT ON %s TO {}', item.object_identity);
  END LOOP;
END$$""").format(sql.Identifier(OTHER)))
        db.execute("CREATE EVENT TRIGGER sid_platform_grant ON ddl_command_end EXECUTE FUNCTION public.sid_platform_grant()")
        try:
            shared = _install(db, world, toleratedFunctions=sorted([*LAKEBASE, "public.sid_platform_grant()"]),
                              toleratedGrantees=[OTHER])
            readers = db.execute("SELECT has_table_privilege(%s, %s::regclass, 'SELECT')",
                                 (OTHER, f'"{shared.cfg["schema"]}".umf_identity_keys')).fetchone()
            assert readers == (False,)
            assert db.execute("SELECT has_table_privilege(%s, %s::regclass, 'SELECT')",
                              (OTHER, f'"{shared.cfg["schema"]}".notes')).fetchone() == (True,)
        finally:
            db.execute("DROP EVENT TRIGGER sid_platform_grant")


def test_rules_verify_once_per_query_and_keep_parallel_plans(installed, host):
    cfg = installed.cfg
    with acting(host, cfg, "personRole", ALICE) as db:
        db.execute(sql.SQL("INSERT INTO {} (id, owner) SELECT 'n' || g, %s FROM generate_series(1, 20000) g")
                   .format(_notes(cfg)), (ALICE.subject,))
    installed.as_owner(sql.SQL("ANALYZE {}").format(_notes(cfg)))
    with acting(host, cfg, "personRole", ALICE) as db:
        for setting in ("parallel_setup_cost", "parallel_tuple_cost", "min_parallel_table_scan_size"):
            db.execute(sql.SQL("SET LOCAL {} = 0").format(sql.Identifier(setting)))
        plan = "\n".join(r[0] for r in db.execute(sql.SQL("EXPLAIN SELECT count(*) FROM {}").format(_notes(cfg))))
        assert "InitPlan" in plan and "SubPlan" not in plan, plan
        assert "Gather" in plan, plan
        assert db.execute(sql.SQL("SELECT count(*) FROM {}").format(_notes(cfg))).fetchone() == (20000,)


def test_a_per_person_configuration_has_no_identity_objects(world):  # noqa: F811
    bundle = compile_table_deployment(world["source"]["utf8"], configuration={**world["configuration"],
                                                                             "toleratedFunctions": LAKEBASE})["bundle"]
    assert not [step for step in bundle["steps"] if step["kind"] == "identity"]
    assert not any("umf_identity" in step["sql"] for step in bundle["steps"])
