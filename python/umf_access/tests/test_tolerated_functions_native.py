# SPDX-License-Identifier: MIT OR Apache-2.0
"""Operator-named tolerated platform functions on native PostgreSQL 18 (CONTRACT-081, #201).

Reproduces Databricks Lakebase's shape with fabricated names: PUBLIC-executable
event-trigger helper functions in `public`, owned by a platform role. Needs the
pgserver local PostgreSQL profile or PostgreSQL 18 binaries (`initdb`, `postgres`)
on PATH; the cluster listens on a Unix socket only.
"""
from __future__ import annotations

import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

import pytest

import psycopg
from psycopg import sql
from umf_access.lifecycle import CatalogError, verify_native_privileges
from umf_codegen import compile_table_deployment

ROOT = Path(__file__).resolve().parents[3]
FIXTURE = ROOT / "crates/umf-codegen/tests/fixtures/inventory-initial-request.json"
HELPERS = (
    "grant_all_on_new_sequences",
    "grant_select_on_new_objects",
    "grant_usage_on_new_schema",
)
LAKEBASE = [f"public.{name}()" for name in HELPERS]
PLATFORM = "lb_platform_admin"
PORT = "54718"  # a Unix-socket file name only; the cluster never listens on TCP


def _binaries() -> Path:
    for candidate in (shutil.which("initdb"), "/opt/homebrew/opt/postgresql@18/bin/initdb"):
        if candidate and Path(candidate).exists():
            return Path(candidate).parent
    pytest.skip("PostgreSQL 18 binaries are not installed")


@pytest.fixture(scope="module")
def admin():
    bindir = _binaries()
    work = Path(tempfile.mkdtemp(prefix="umf-tolerated-"))
    data, sockets = work / "data", work / "sock"
    sockets.mkdir()
    env = {**os.environ, "LC_ALL": "en_US.UTF-8"}
    subprocess.run([bindir / "initdb", "-D", data, "-A", "trust", "-U", "umf_test", "-E", "UTF8"],
                   check=True, capture_output=True, env=env)
    subprocess.run([bindir / "pg_ctl", "-D", data, "-w", "-l", work / "log", "-o",
                    f"-c listen_addresses='' -c port={PORT} -c unix_socket_directories='{sockets}'", "start"],
                   check=True, capture_output=True, env=env)
    try:
        with psycopg.connect(host=str(sockets), port=PORT, dbname="postgres", user="umf_test", autocommit=True) as connection:
            if connection.execute("SELECT current_setting('server_version_num')::int/10000").fetchone() != (18,):
                pytest.skip("PostgreSQL 18 is required")
            yield connection
    finally:
        subprocess.run([bindir / "pg_ctl", "-D", data, "-m", "immediate", "stop"], capture_output=True, env=env)
        shutil.rmtree(work, ignore_errors=True)


def _request():
    return json.loads(FIXTURE.read_text())["next"]


@pytest.fixture(scope="module")
def world(admin):
    request = _request()
    cfg = request["configuration"]
    roles = [cfg["ownerRole"], cfg["personRole"], cfg["batchRole"], *cfg["groupRoles"].values(), PLATFORM]
    for role in roles:
        admin.execute(sql.SQL("CREATE ROLE {} NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE NOREPLICATION")
                      .format(sql.Identifier(role)))
    admin.execute(sql.SQL("CREATE SCHEMA {} AUTHORIZATION {}").format(
        sql.Identifier(cfg["schema"]), sql.Identifier(cfg["ownerRole"])))
    for name in HELPERS:
        admin.execute(sql.SQL(
            "CREATE FUNCTION public.{}() RETURNS event_trigger LANGUAGE plpgsql SECURITY DEFINER "
            "AS $$BEGIN NULL; END$$").format(sql.Identifier(name)))
        admin.execute(sql.SQL("ALTER FUNCTION public.{}() OWNER TO {}").format(
            sql.Identifier(name), sql.Identifier(PLATFORM)))
        admin.execute(sql.SQL("CREATE EVENT TRIGGER {} ON ddl_command_end WHEN TAG IN ('CREATE SCHEMA') "
                              "EXECUTE FUNCTION public.{}()").format(sql.Identifier("trg_" + name), sql.Identifier(name)))
    admin.execute("CREATE TABLE public.unrelated_data (value text)")
    return request


def _bundle(world, tolerated):
    cfg = dict(world["configuration"])
    if tolerated is not None:
        cfg["toleratedFunctions"] = tolerated
    result = compile_table_deployment(world["source"]["utf8"], configuration=cfg)
    assert result["status"] == "compiled", result
    return result["bundle"]


def _attempt(admin, world, tolerated, *, before=(), search_path="pg_catalog"):
    """Install the bundle's steps as the owner, run the check, always roll back."""
    bundle = _bundle(world, tolerated)
    cfg = bundle["configuration"]
    with admin.transaction(force_rollback=True):
        for statement in before:
            admin.execute(sql.SQL(statement).format(
                **{k: sql.Identifier(v) for k, v in cfg.items() if isinstance(v, str)}))
        admin.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(cfg["ownerRole"])))
        admin.execute(sql.SQL("SET LOCAL search_path={}").format(sql.SQL(search_path)))
        for step in bundle["steps"]:
            admin.execute(step["sql"])
        try:
            return bundle, verify_native_privileges(admin, bundle, person_roles=())
        except CatalogError as error:
            return bundle, str(error)


def test_default_install_is_refused_naming_the_external_authority(admin, world):
    _, outcome = _attempt(admin, world, None)
    assert outcome == "external-authority-present"


def test_full_allow_list_passes_and_changes_the_digest(admin, world):
    plain, _ = _attempt(admin, world, None)
    bundle, outcome = _attempt(admin, world, LAKEBASE)
    assert outcome == {"bundleDigest": bundle["bundleDigest"], "nativePrivilegesVerified": True,
                       "verifiedPersonRoles": [], "lifecycleAdmission": False}
    assert bundle["bundleDigest"] != plain["bundleDigest"]
    assert bundle["configurationDigest"] != plain["configurationDigest"]
    partial, _ = _attempt(admin, world, LAKEBASE[:2])
    assert len({plain["configurationDigest"], bundle["configurationDigest"], partial["configurationDigest"]}) == 3


def test_partial_list_is_refused_on_the_next_function(admin, world):
    assert _attempt(admin, world, LAKEBASE[:2])[1] == "external-authority-present"
    assert _attempt(admin, world, LAKEBASE[1:])[1] == "external-authority-present"


@pytest.mark.parametrize("extra", ["public.zzz_missing()", "public.grant_all_on_new_sequences(integer)"])
def test_a_name_that_does_not_exist_is_refused_not_ignored(admin, world, extra):
    assert _attempt(admin, world, sorted([*LAKEBASE, extra]))[1] == "tolerated-function-invalid"


def test_a_non_canonical_spelling_is_refused(admin, world):
    spaced = ["public.grant_all_on_new_sequences( )", *LAKEBASE[1:]]
    assert _attempt(admin, world, sorted(spaced))[1] == "tolerated-function-invalid"


def test_an_unlisted_overload_is_not_tolerated(admin, world):
    overload = ["CREATE FUNCTION public.grant_all_on_new_sequences(integer) RETURNS integer LANGUAGE sql AS $$SELECT 1$$"]
    assert _attempt(admin, world, LAKEBASE, before=overload)[1] == "external-authority-present"


def test_an_unlisted_security_definer_function_is_refused(admin, world):
    definer = ["CREATE FUNCTION public.other_definer() RETURNS integer LANGUAGE sql SECURITY DEFINER AS $$SELECT 1$$"]
    assert _attempt(admin, world, LAKEBASE, before=definer)[1] == "external-authority-present"


@pytest.mark.parametrize("role_key", ["ownerRole", "personRole", "batchRole"])
def test_table_authority_is_still_refused_with_the_full_list(admin, world, role_key):
    grant = [f"GRANT SELECT ON public.unrelated_data TO {{{role_key}}}"]
    assert _attempt(admin, world, LAKEBASE, before=grant)[1] == "external-authority-present"


def test_a_function_is_not_tolerated_unless_public_executes_it(admin, world):
    revoked = ["REVOKE EXECUTE ON FUNCTION public.grant_all_on_new_sequences() FROM PUBLIC"]
    assert _attempt(admin, world, LAKEBASE, before=revoked)[1] == "tolerated-function-invalid"


def test_a_direct_grant_to_an_install_role_is_refused(admin, world):
    direct = ["GRANT EXECUTE ON FUNCTION public.grant_all_on_new_sequences() TO {personRole}"]
    assert _attempt(admin, world, LAKEBASE, before=direct)[1] == "tolerated-function-invalid"


def test_a_function_owned_by_an_install_role_cannot_be_tolerated(admin, world):
    own = ["CREATE FUNCTION public.install_owned() RETURNS integer LANGUAGE sql AS $$SELECT 1$$",
           "ALTER FUNCTION public.install_owned() OWNER TO {ownerRole}"]
    listed = sorted([*LAKEBASE, "public.install_owned()"])
    assert _attempt(admin, world, listed, before=own)[1] == "tolerated-function-invalid"


@pytest.mark.parametrize("search_path", ['"$user", public', "public, pg_catalog"])
def test_a_search_path_other_than_pg_catalog_is_refused_before_any_name_is_compared(admin, world, search_path):
    """The name match uses regprocedure::text, which drops `public.` when public is on the path.
    That is only sound because the install boundary insists on search_path=pg_catalog first."""
    assert _attempt(admin, world, LAKEBASE, search_path=search_path)[1] == "install-authority-required"
