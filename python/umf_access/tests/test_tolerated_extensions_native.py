# SPDX-License-Identifier: MIT OR Apache-2.0
"""Operator-named tolerated extensions on native PostgreSQL 18 (CONTRACT-081, #234).

`pg_trgm` stands in for an extension the platform owns: its C functions are executable by PUBLIC.
The same Unix-socket-only cluster as `test_tolerated_functions_native.py`.
"""
from __future__ import annotations

import pytest
from test_tolerated_change_native import Installation
from test_tolerated_functions_native import (  # noqa: F401 -- `admin`, `world` and `cli_database` are fixtures
    EXTRA,
    HELPERS,
    admin,
    cli_database,
    world,
)

import psycopg
from psycopg import sql
from umf_access.lifecycle import CatalogError, inspect_table_history, prepare_table_correspondence
from umf_access.lifecycle.probe import _run
from umf_codegen import compile_table_deployment

EXTENSION = "pg_trgm"
PLAIN = "CREATE FUNCTION public.plain(integer) RETURNS integer LANGUAGE sql AS $$SELECT 1$$"


class Extended(Installation):
    def bundle(self, extensions, *, functions=None, revised=False):
        cfg = {**self.cfg, **({"toleratedExtensions": extensions} if extensions else {}),
               **({"toleratedFunctions": functions} if functions else {})}
        result = compile_table_deployment(self._revised() if revised else self.text, configuration=cfg)
        assert result["status"] == "compiled", result
        return result["bundle"]

    def named(self, statement):
        self.db.execute(sql.SQL(statement).format(
            **{key: sql.Identifier(value) for key, value in self.cfg.items() if isinstance(value, str)}))

    def functions(self):
        return [row[0] for row in self.db.execute(
            "SELECT p.oid::regprocedure::text FROM pg_proc p JOIN pg_depend d ON d.objid=p.oid AND d.deptype='e' "
            "AND d.classid='pg_proc'::regclass JOIN pg_extension e ON e.oid=d.refobjid WHERE e.extname=%s ORDER BY 1",
            (EXTENSION,))]


@pytest.fixture()
def database(world, cli_database):  # noqa: F811
    with psycopg.connect(cli_database, autocommit=True) as db:
        for name in HELPERS:
            db.execute(f"DROP FUNCTION public.{name}()")
        db.execute(f"CREATE EXTENSION {EXTENSION} VERSION '1.3'")
        yield Extended(db, world)


@pytest.fixture()
def installed(database):
    database.advance(database.plan(database.bundle([EXTENSION])))
    return database


def test_an_extension_needs_its_own_list(database):
    """`toleratedFunctions` cannot name these functions: it accepts only event-trigger functions."""
    assert database.apply(database.plan(database.bundle(None))) == "external-authority-present"
    name = database.db.execute("SELECT format('public.%s(%s)', proname, pg_get_function_identity_arguments(oid)) "
                               "FROM pg_proc WHERE proname='show_limit'").fetchone()[0]
    assert database.apply(database.plan(database.bundle(None, functions=[name]))) == "tolerated-function-invalid"


def test_an_upgrade_passes_after_an_extension_update_added_functions(installed):
    before = installed.functions()
    installed.db.execute(f"ALTER EXTENSION {EXTENSION} UPDATE")
    assert len(installed.functions()) > len(before) > 1
    assert installed.inspect()["generation"] == 1
    installed.advance(installed.plan(installed.bundle([EXTENSION], revised=True)))
    assert installed.inspect()["generation"] == 2

    role = installed.cfg["batchRole"]
    probe = prepare_table_correspondence(installed.plans[-1]["next"], installed.reference, principal_role=role, audience="batch")

    def correspond():
        with installed.db.transaction(force_rollback=True):
            installed.named("SET LOCAL ROLE {batchRole}")
            installed.db.execute("SET LOCAL search_path=pg_catalog")
            return _run(installed.db, probe.steps())

    assert correspond()["nativeTableCorrespondenceVerified"] is True
    installed.db.execute(PLAIN)
    with pytest.raises(CatalogError, match="external-authority-present"):
        correspond()


MEMBER = f"ALTER EXTENSION {EXTENSION} ADD FUNCTION public.plain(integer)"
OTHER_AUTHORITY, INVALID = "external-authority-present", "tolerated-extension-invalid"
REFUSED = {
    "a function beside the extension": ([PLAIN], OTHER_AUTHORITY),
    "a function that only depends on it": (
        [PLAIN, f"ALTER FUNCTION public.plain(integer) DEPENDS ON EXTENSION {EXTENSION}"], OTHER_AUTHORITY),
    "another extension": (["CREATE EXTENSION fuzzystrmatch"], OTHER_AUTHORITY),
    "a security definer member": (
        [PLAIN, MEMBER, "ALTER FUNCTION public.plain(integer) SECURITY DEFINER"], OTHER_AUTHORITY),
    "a member granted to an application role": (
        [PLAIN, MEMBER, "GRANT EXECUTE ON FUNCTION public.plain(integer) TO {personRole}"], OTHER_AUTHORITY),
    "a member granted through a membership": (
        [PLAIN, MEMBER, f"GRANT EXECUTE ON FUNCTION public.plain(integer) TO {EXTRA}", f"GRANT {EXTRA} TO {{batchRole}}"],
        OTHER_AUTHORITY),
    "a member owned by an application role": (
        [PLAIN, MEMBER, "ALTER FUNCTION public.plain(integer) OWNER TO {ownerRole}"], OTHER_AUTHORITY),
    "a member table": (
        ["CREATE TABLE public.member_data (value text)", f"ALTER EXTENSION {EXTENSION} ADD TABLE public.member_data",
         "GRANT SELECT ON public.member_data TO PUBLIC"], OTHER_AUTHORITY),
    "a dropped extension": ([f"DROP EXTENSION {EXTENSION}"], INVALID),
    "an extension owned by an application role": (
        ["UPDATE pg_extension SET extowner=(SELECT oid FROM pg_roles WHERE rolname={ownerLiteral}) "
         f"WHERE extname='{EXTENSION}'"], INVALID),
}


def test_only_the_functions_of_the_named_extension_are_accepted(installed):
    upgrade = installed.plan(installed.bundle([EXTENSION], revised=True))
    for label, (statements, code) in REFUSED.items():
        with installed.db.transaction(force_rollback=True):
            for statement in statements:
                installed.named(statement.replace("{ownerLiteral}", "'" + installed.cfg["ownerRole"] + "'"))
            assert installed.inspect() == code, label
            assert installed.apply(upgrade) == code, label
    with installed.db.transaction(force_rollback=True):  # an ordinary member function is accepted
        installed.db.execute(PLAIN)
        installed.db.execute(MEMBER)
        assert installed.inspect()["generation"] == 1


PERSON = "ext_test_person"
TRIGGER = "public.platform_trigger()"
OWN = {
    "the extension": (f"UPDATE pg_extension SET extowner='{PERSON}'::regrole WHERE extname='{EXTENSION}'", INVALID),
    "the extension, through a membership": (
        f"UPDATE pg_extension SET extowner='{EXTRA}'::regrole WHERE extname='{EXTENSION}'; GRANT {EXTRA} TO {PERSON}", INVALID),
    "a member function": (f"{PLAIN}; {MEMBER}; ALTER FUNCTION public.plain(integer) OWNER TO {PERSON}", OTHER_AUTHORITY),
    "a listed event-trigger function": (f"ALTER FUNCTION {TRIGGER} OWNER TO {PERSON}", "tolerated-function-invalid"),
}


def test_a_checked_person_cannot_own_what_the_lists_accept(database):
    """The owner could replace the body, which the application roles and the install then run."""
    database.db.execute(f"DROP ROLE IF EXISTS {PERSON}")
    database.db.execute(f"CREATE ROLE {PERSON} LOGIN")
    database.named(f"GRANT {{personRole}} TO {PERSON}")
    database.db.execute(f"CREATE FUNCTION {TRIGGER} RETURNS event_trigger LANGUAGE plpgsql AS $$BEGIN NULL; END$$")
    database.advance(database.plan(database.bundle([EXTENSION], functions=[TRIGGER])))
    bundle = database.plans[-1]["next"]
    probe = prepare_table_correspondence(bundle, database.reference, principal_role=PERSON, audience="person")

    def inspect():
        return database.run(lambda: inspect_table_history(database.db, bundle, person_roles=(PERSON,)))

    def correspond():
        try:
            with database.db.transaction():
                database.db.execute(f"SET LOCAL ROLE {PERSON}")
                database.db.execute("SET LOCAL search_path=pg_catalog")
                return _run(database.db, probe.steps())
        except CatalogError as error:
            return str(error)

    assert inspect()["generation"] == 1
    found = {}
    for label, (statements, code) in OWN.items():
        with database.db.transaction(force_rollback=True):
            for statement in statements.split("; "):
                database.db.execute(statement)
            found[label] = (inspect(), correspond())
    # Compared together, so one failure shows every gap.
    assert {label: tuple(item if isinstance(item, str) else "accepted" for item in pair) for label, pair in found.items()} \
        == {label: (code, code) for label, (_, code) in OWN.items()}


def test_the_list_changes_only_with_the_explicit_migration(installed):
    changed = sorted([EXTENSION, "fuzzystrmatch"])
    options = {"version": "umf.table-migration-options/0.8", "toleratedExtensions": {"add": ["fuzzystrmatch"], "remove": []}}
    assert installed.compile(installed.bundle(changed))["diagnostics"][0]["path"] == "/next/configuration"
    addition = installed.plan(installed.bundle(changed), options)
    assert installed.apply(addition) == INVALID  # not installed yet
    installed.db.execute("CREATE EXTENSION fuzzystrmatch")
    installed.advance(addition)
    options = {**options, "toleratedExtensions": {"add": [], "remove": ["fuzzystrmatch"]}}
    removal = installed.plan(installed.bundle([EXTENSION]), options)
    assert installed.apply(removal) == OTHER_AUTHORITY
    installed.db.execute("DROP EXTENSION fuzzystrmatch")
    installed.advance(removal)
    assert installed.inspect()["generation"] == 3
