# SPDX-License-Identifier: MIT OR Apache-2.0
"""Operator-named tolerated platform grantees on native PostgreSQL 18 (CONTRACT-081, #234).

A managed platform's event trigger grants on every new object to platform roles. Fabricated
names; the same Unix-socket-only cluster as `test_tolerated_functions_native.py`.
"""
from __future__ import annotations

import hashlib
import json

import pytest
from test_tolerated_change_native import Installation
from test_tolerated_functions_native import (  # noqa: F401 -- `admin`, `world` and `cli_database` are fixtures
    EXTRA,
    HELPERS,
    OTHER,
    _cli,
    admin,
    cli_database,
    world,
)

import psycopg
from psycopg import sql
from umf_access.build.migrations import prepare_table_migrations
from umf_access.lifecycle import (
    apply_prepared_table_migration,
    inspect_prepared_table_history,
    inspect_table_history,
    prepare_table_correspondence,
    read_table_head,
)
from umf_access.lifecycle.head_view import HEAD
from umf_access.lifecycle.ledger_schema import HISTORY
from umf_access.lifecycle.outcome_schema import OUTCOMES
from umf_access.lifecycle.privileges import _verify_tolerated_grantees
from umf_access.lifecycle.probe import _run
from umf_codegen import compile_table_deployment

FUNCTION = "public.platform_grant_on_create()"
READER_A, READER_B, SUPER = "plat_reader_a", "plat_reader_b_16408", "plat_super"
ROLES = [READER_A, READER_B, SUPER]
PERSON = "plat_test_person"
TRIGGER = f"""CREATE FUNCTION {FUNCTION} RETURNS event_trigger LANGUAGE plpgsql SECURITY DEFINER
SET search_path = pg_catalog AS $$
DECLARE item record;
BEGIN
  FOR item IN SELECT * FROM pg_event_trigger_ddl_commands() LOOP
    IF item.object_type IN ('table', 'view') THEN
      EXECUTE format('GRANT SELECT ON %s TO {READER_A}, {READER_B}', item.object_identity);
      EXECUTE format('GRANT ALL ON %s TO {SUPER} WITH GRANT OPTION', item.object_identity);
    ELSIF item.object_type = 'schema' THEN
      EXECUTE format('GRANT USAGE ON SCHEMA %s TO {READER_A}, {READER_B}', item.object_identity);
      EXECUTE format('GRANT ALL ON SCHEMA %s TO {SUPER} WITH GRANT OPTION', item.object_identity);
    END IF;
  END LOOP;
END$$"""


@pytest.fixture(scope="module")
def platform_roles(admin, world):  # noqa: F811
    for role in [*ROLES, PERSON]:
        admin.execute(sql.SQL("CREATE ROLE {} NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE NOREPLICATION")
                      .format(sql.Identifier(role)))


class Platform(Installation):
    def bundle(self, grantees, *, functions=(FUNCTION,), revised=False, **lists):
        cfg = {**self.cfg, **lists, **({"toleratedFunctions": list(functions)} if functions else {}),
               **({"toleratedGrantees": list(grantees)} if grantees else {})}
        result = compile_table_deployment(self._revised() if revised else self.text, configuration=cfg)
        assert result["status"] == "compiled", result
        return result["bundle"]

    def named(self, statement):
        names = {key: value for key, value in self.cfg.items() if isinstance(value, str)}
        names["groupRole"] = next(iter(self.cfg["groupRoles"].values()))
        self.db.execute(sql.SQL(statement).format(**{key: sql.Identifier(value) for key, value in names.items()}))

    def apply_prepared(self, plans, head=None, **kwargs):
        payload = prepare_table_migrations(plans)
        return self.run(lambda: apply_prepared_table_migration(
            self.db, payload, trusted_artifact_digest=hashlib.sha256(payload).hexdigest(),
            approved_digest=plans[-1]["digest"], expected_head=head, person_roles=(), **kwargs))


@pytest.fixture()
def platform(world, cli_database, platform_roles):  # noqa: F811
    """A database whose platform grants on every new schema, table and view, the install schema included."""
    with psycopg.connect(cli_database, autocommit=True) as db:
        target = Platform(db, world)
        for name in HELPERS:
            db.execute(f"DROP FUNCTION IF EXISTS public.{name}() CASCADE")
        target.named("DROP SCHEMA {schema}")
        db.execute(TRIGGER)  # owned by the test superuser: it grants on objects it does not own
        db.execute(f"CREATE EVENT TRIGGER platform_grant ON ddl_command_end EXECUTE FUNCTION {FUNCTION}")
        target.named("CREATE SCHEMA {schema} AUTHORIZATION {ownerRole}")
        yield target


@pytest.fixture()
def installed(platform):
    platform.advance(platform.plan(platform.bundle(ROLES)))
    return platform


def _grants(target, relation):
    return target.db.execute(
        "SELECT DISTINCT x.grantee::regrole::text FROM pg_class c, aclexplode(c.relacl) x "
        "WHERE c.oid=%s::regclass AND x.grantee<>0", (f'"{target.cfg["schema"]}".{relation}',)).fetchall()


def test_the_reported_install_is_refused_without_the_list_on_both_paths(platform):
    platform.db.execute("ALTER EVENT TRIGGER platform_grant DISABLE")
    platform.named("DROP SCHEMA {schema}")
    platform.named("CREATE SCHEMA {schema} AUTHORIZATION {ownerRole}")
    platform.db.execute("ALTER EVENT TRIGGER platform_grant ENABLE")
    plan = platform.plan(platform.bundle(None))
    assert platform.apply(plan) == "outcome-privilege-mismatch"
    assert platform.apply_prepared([plan]) == "outcome-privilege-mismatch"


def test_the_listed_roles_pass_install_replay_upgrade_and_inspection(installed):
    assert {(role,) for role in ROLES} <= set(_grants(installed, "notes"))  # the platform's grants are left alone
    assert {(role,) for role in ROLES} <= set(_grants(installed, HISTORY))
    replay = installed.apply_prepared(installed.plans, expected_replay_head=installed.head)
    assert not isinstance(replay, str) and replay["status"] == "already-applied", replay
    assert installed.inspect()["generation"] == 1
    installed.advance(installed.plan(installed.bundle(ROLES, revised=True)))
    assert installed.inspect()["generation"] == 2
    bundle = installed.plans[-1]["next"]
    assert installed.run(lambda: read_table_head(installed.db, bundle, installed.reference))["generation"] == 2


def test_the_prepared_path_installs_and_inspects(platform):
    plans = [platform.plan(platform.bundle(ROLES))]
    result = platform.apply_prepared(plans)
    assert not isinstance(result, str), result
    payload = prepare_table_migrations(plans)
    history = platform.run(lambda: inspect_prepared_table_history(
        platform.db, payload, trusted_artifact_digest=hashlib.sha256(payload).hexdigest(),
        expected_head=result["headDigest"], person_roles=()))
    assert history["generation"] == 1


def test_platform_roles_and_an_extension_are_listed_together(platform):
    """The configuration in the lifecycle guide: three roles and one extension (here with the trigger function)."""
    platform.db.execute("CREATE EXTENSION pg_trgm")
    assert platform.apply(platform.plan(platform.bundle(ROLES))) == "external-authority-present"
    platform.advance(platform.plan(platform.bundle(ROLES, toleratedExtensions=["pg_trgm"])))
    platform.advance(platform.plan(platform.bundle(ROLES, toleratedExtensions=["pg_trgm"], revised=True)))
    assert platform.inspect()["generation"] == 2


def test_the_installing_login_may_own_the_listed_extension(platform, cli_database, tmp_path):  # noqa: F811
    """The measured platform state: the login creates a trusted extension, so it owns the extension
    while a platform administrator owns the functions. The login is a member of the owner role."""
    login, trigger_owner, people = "plat_provisioner", "plat_trigger_owner", {"person": PERSON, "batch": "plat_test_batch"}
    db = platform.db
    for role, options in ((login, "LOGIN CREATEROLE CREATEDB"), (trigger_owner, "NOLOGIN SUPERUSER"), (people["batch"], "LOGIN")):
        db.execute(f"CREATE ROLE {role} {options}")
    platform.named(f"GRANT {{ownerRole}}, {{personRole}}, {{batchRole}} TO {login} WITH INHERIT TRUE, SET TRUE")
    platform.named(f"GRANT {SUPER} TO {login}")  # the login may also belong to a listed role
    platform.named(f"GRANT {{personRole}} TO {PERSON}")
    platform.named(f"GRANT {{batchRole}} TO {people['batch']}")
    db.execute(f"ALTER FUNCTION {FUNCTION} OWNER TO {trigger_owner}")
    db.execute(f"GRANT CREATE ON DATABASE {db.info.dbname} TO {login}")
    db.execute(f"GRANT CREATE ON SCHEMA public TO {login}")

    dsn = psycopg.conninfo.make_conninfo(cli_database, user=login)
    with psycopg.connect(dsn, autocommit=True) as session:
        session.execute("CREATE EXTENSION pg_trgm WITH SCHEMA public VERSION '1.3'")
        owners = session.execute(
            "SELECT DISTINCT e.extowner::regrole::text, p.proowner::regrole::text FROM pg_extension e JOIN pg_depend d "
            "ON d.refobjid=e.oid AND d.deptype='e' AND d.classid='pg_proc'::regclass JOIN pg_proc p ON p.oid=d.objid "
            "WHERE e.extname='pg_trgm'").fetchall()
        assert len(owners) == 1 and owners[0][0] == login and owners[0][1] != login

        install = platform.plan(platform.bundle(ROLES, toleratedExtensions=["pg_trgm"]))
        path = tmp_path / "plan.json"
        path.write_text(json.dumps(install))
        code, out, err = _cli(["apply", "--plan", str(path), "--approved-digest", install["digest"], "--expected-head",
                               "initial", "--person-role", PERSON, "--dsn", dsn])
        assert code == 0 and json.loads(out)["status"] == "committed", (out, err)

        platform.db = session  # from here on every call runs in the login's own session
        platform.plans, platform.head = [install], json.loads(out)["headDigest"]
        session.execute("ALTER EXTENSION pg_trgm UPDATE")
        platform.advance(platform.plan(platform.bundle(ROLES, toleratedExtensions=["pg_trgm"], revised=True)))
        bundle = platform.plans[-1]["next"]

        def inspect(*person_roles):
            return platform.run(lambda: inspect_table_history(session, bundle, person_roles=person_roles))

        assert inspect(PERSON)["generation"] == 2
        assert platform.run(lambda: read_table_head(session, bundle, platform.reference))["generation"] == 2
        # The login is not a person: it reaches the owner role, which was refused before the lists existed.
        assert inspect(login) == "role-scope-mismatch"

    for audience, principal in people.items():
        probe = prepare_table_correspondence(bundle, platform.reference, principal_role=principal, audience=audience)
        with db.transaction():
            db.execute(f"SET LOCAL ROLE {principal}")
            db.execute("SET LOCAL search_path=pg_catalog")
            assert _run(db, probe.steps())["nativeTableCorrespondenceVerified"] is True


def test_the_public_cli_installs_with_the_list(platform, cli_database, tmp_path):  # noqa: F811
    for label, grantees, expected in (("without", None, "privilege-mismatch"), ("with", ROLES, None)):
        plan = platform.plan(platform.bundle(grantees))
        path = tmp_path / f"{label}.json"
        path.write_text(json.dumps(plan))
        code, out, err = _cli(["apply", "--plan", str(path), "--approved-digest", plan["digest"],
                               "--expected-head", "initial", "--dsn", cli_database])
        if expected:
            assert code == 1 and json.loads(err)["code"] == expected, (out, err)
        else:
            assert code == 0 and json.loads(out)["status"] == "committed", (out, err)


@pytest.mark.parametrize("missing", ROLES)
def test_a_platform_role_that_is_not_listed_is_refused(platform, missing):
    plan = platform.plan(platform.bundle([role for role in ROLES if role != missing]))
    assert platform.apply(plan) in {"privilege-mismatch", "outcome-privilege-mismatch"}


def test_a_role_that_does_not_exist_is_refused_not_ignored(platform):
    plan = platform.plan(platform.bundle(sorted([*ROLES, "plat_absent"])))
    assert platform.apply(plan) == "tolerated-grantee-invalid"
    # The per-database suffix is part of the name: the stem alone names nothing.
    plan = platform.plan(platform.bundle(sorted([READER_A, "plat_reader_b", SUPER])))
    assert platform.apply(plan) in {"privilege-mismatch", "tolerated-grantee-invalid"}


@pytest.mark.parametrize("key", ["ownerRole", "personRole", "batchRole", "groupRole"])
def test_an_application_role_cannot_be_listed_or_belong_to_a_listed_role(platform, key):
    group = next(iter(platform.cfg["groupRoles"].values()))
    role = group if key == "groupRole" else platform.cfg[key]
    result = compile_table_deployment(platform.text, configuration={**platform.cfg, "toleratedGrantees": [role]})
    assert result["status"] == "blocked"
    assert result["diagnostics"][0]["path"] == "/configuration/toleratedGrantees"

    plan = platform.plan(platform.bundle(sorted([*ROLES, EXTRA])))
    with platform.db.transaction(force_rollback=True):
        platform.named(f"GRANT {EXTRA} TO {{{key}}}")
        assert isinstance(platform.apply(plan), str)  # the role scope or the list proof refuses, whichever is first


@pytest.mark.parametrize("key", ["ownerRole", "personRole", "batchRole", "groupRole"])
def test_a_head_read_proves_the_listed_roles_too(installed, key):
    """A listed role's grants reach an application role through a membership given after the install."""
    bundle = installed.plans[-1]["next"]

    def read():
        return installed.run(lambda: read_table_head(installed.db, bundle, installed.reference))

    assert read()["generation"] == 1
    with installed.db.transaction(force_rollback=True):
        installed.named(f"GRANT {SUPER} TO {{{key}}}")
        assert read() == "tolerated-grantee-invalid"
    with installed.db.transaction(force_rollback=True):  # through another role
        installed.named(f"GRANT {SUPER} TO {EXTRA}")
        installed.named(f"GRANT {EXTRA} TO {{{key}}}")
        assert read() == "tolerated-grantee-invalid"
    assert read()["generation"] == 1


def test_a_person_role_cannot_be_a_listed_role(installed):
    cfg = installed.plans[-1]["next"]["configuration"]
    _verify_tolerated_grantees(installed.db, cfg, (PERSON,), "code")
    for statement, person in ((f"GRANT {SUPER} TO {PERSON}", PERSON), ("SELECT 1", SUPER)):
        with installed.db.transaction(force_rollback=True):
            installed.db.execute(statement)
            with pytest.raises(Exception, match="^code$"):
                _verify_tolerated_grantees(installed.db, cfg, (person,), "code")


DRIFT = {
    "table": (f"GRANT SELECT ON {{schema}}.notes TO {OTHER}", "privilege-mismatch"),
    "column": (f"GRANT SELECT (id) ON {{schema}}.notes TO {OTHER}", "privilege-mismatch"),
    "application role": ("GRANT TRUNCATE ON {schema}.notes TO {personRole}", "privilege-mismatch"),
    "schema": (f"GRANT USAGE ON SCHEMA {{schema}} TO {OTHER}", "privilege-mismatch"),
    "history": (f"GRANT SELECT ON {{schema}}.{HISTORY} TO {OTHER}", "ledger-privilege-mismatch"),
    "history column": (f"GRANT SELECT (position) ON {{schema}}.{HISTORY} TO {OTHER}", "ledger-privilege-mismatch"),
    "outcomes": (f"GRANT SELECT ON {{schema}}.{OUTCOMES} TO {OTHER}", "outcome-privilege-mismatch"),
    "head": (f"GRANT SELECT ON {{schema}}.{HEAD} TO {OTHER}", "head-view-privilege-mismatch"),
    "PUBLIC": ("GRANT SELECT ON {schema}.notes TO PUBLIC", "privilege-mismatch"),
    # A listed role may hold the grant option; what it grants to another role is that role's grant.
    "granted onwards": (f"SET ROLE {SUPER}; GRANT SELECT ON {{schema}}.notes TO {OTHER}; RESET ROLE", "privilege-mismatch"),
}


def test_any_other_grant_is_still_refused_as_drift(installed):
    upgrade = installed.plan(installed.bundle(ROLES, revised=True))
    for label, (statements, code) in DRIFT.items():
        with installed.db.transaction(force_rollback=True):
            for statement in statements.split("; "):
                installed.named(statement)
            assert installed.inspect() == code, label
            assert installed.apply(upgrade) == code, label
    assert installed.inspect()["generation"] == 1


def test_a_later_platform_grant_or_revoke_for_a_listed_role_is_not_drift(installed):
    """Not protected, and documented as such: the platform decides what a listed role holds."""
    installed.named(f"GRANT INSERT, UPDATE, DELETE ON {{schema}}.notes TO {READER_A}")
    installed.named(f"GRANT UPDATE (id) ON {{schema}}.notes TO {READER_B}")
    installed.named(f"REVOKE ALL ON {{schema}}.{HEAD} FROM {SUPER}")
    assert installed.inspect()["generation"] == 1
    bundle = installed.plans[-1]["next"]
    assert installed.run(lambda: read_table_head(installed.db, bundle, installed.reference))["generation"] == 1


def test_a_listed_role_that_is_renamed_is_refused(installed):
    with installed.db.transaction(force_rollback=True):
        installed.db.execute(f"ALTER ROLE {READER_A} RENAME TO plat_reader_renamed")
        assert installed.inspect() in {"ledger-privilege-mismatch", "privilege-mismatch", "tolerated-grantee-invalid"}


def test_the_correspondence_probe_applies_the_same_list(installed):
    bundle, role = installed.plans[-1]["next"], installed.cfg["batchRole"]

    def probe():
        with installed.db.transaction(force_rollback=True):
            installed.db.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(role)))
            installed.db.execute("SET LOCAL search_path=pg_catalog")
            prepared = prepare_table_correspondence(bundle, installed.reference, principal_role=role, audience="batch")
            return _run(installed.db, prepared.steps())

    assert probe()["nativeTableCorrespondenceVerified"] is True
    installed.named(f"GRANT SELECT ON {{schema}}.notes TO {OTHER}")
    with pytest.raises(Exception, match="mismatch"):
        probe()


def _change(**lists):
    return {"version": "umf.table-migration-options/0.8",
            **{key: {"add": list(add), "remove": list(remove)} for key, (add, remove) in lists.items()}}


def test_the_list_of_an_installation_changes_only_explicitly(installed):
    """The platform starts granting to one more role after the install, then stops."""
    new = sorted([*ROLES, OTHER])
    result = installed.compile(installed.bundle(new))
    assert result["status"] == "blocked" and result["diagnostics"][0]["path"] == "/next/configuration"

    installed.named(f"GRANT SELECT ON ALL TABLES IN SCHEMA {{schema}} TO {OTHER}")
    assert isinstance(installed.inspect(), str)
    addition = installed.plan(installed.bundle(new), _change(toleratedGrantees=([OTHER], [])))
    installed.advance(addition)
    assert installed.inspect()["generation"] == 2

    removal = installed.plan(installed.bundle(ROLES), _change(toleratedGrantees=([], [OTHER])))
    assert isinstance(installed.apply(removal), str)  # refused while the role still holds the grants
    installed.named(f"REVOKE ALL ON ALL TABLES IN SCHEMA {{schema}} FROM {OTHER}")
    installed.advance(removal)
    assert installed.inspect()["generation"] == 3


def test_one_change_can_carry_both_lists_and_the_prepared_runtime_applies_it(installed):
    helper = "public.plat_second_helper()"
    installed.db.execute(f"CREATE FUNCTION {helper} RETURNS event_trigger LANGUAGE plpgsql AS $$BEGIN NULL; END$$")
    installed.named(f"GRANT SELECT ON {{schema}}.notes TO {OTHER}")
    functions, grantees = sorted([FUNCTION, helper]), sorted([*ROLES, OTHER])
    only_one = installed.plan(installed.bundle(grantees), _change(toleratedGrantees=([OTHER], [])))
    assert installed.apply(only_one) == "external-authority-present"
    both = installed.plan(installed.bundle(grantees, functions=functions),
                          _change(toleratedFunctions=([helper], []), toleratedGrantees=([OTHER], [])))
    result = installed.apply_prepared([*installed.plans, both], head=installed.head)
    assert not isinstance(result, str), result
    assert result["generation"] == 2
