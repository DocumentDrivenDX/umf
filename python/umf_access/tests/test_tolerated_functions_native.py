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
from umf_access.lifecycle import CatalogError, privileges, verify_native_privileges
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
OTHER = "lb_other_platform"  # a second role outside the configured roles
EXTRA = "lb_extra_group"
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
    roles = [cfg["ownerRole"], cfg["personRole"], cfg["batchRole"], *cfg["groupRoles"].values(), PLATFORM, OTHER, EXTRA]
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


# --- hardening from the security review (CONTRACT-081 "Tolerated platform functions") ---------------------

def _callable_definer(owner=PLATFORM):
    return ["CREATE FUNCTION public.lb_callable_definer() RETURNS integer LANGUAGE sql SECURITY DEFINER AS $$SELECT 1$$",
            f"ALTER FUNCTION public.lb_callable_definer() OWNER TO {owner}"]


def test_a_listed_callable_security_definer_function_is_refused(admin, world):
    listed = sorted([*LAKEBASE, "public.lb_callable_definer()"])
    assert _attempt(admin, world, listed, before=_callable_definer())[1] == "tolerated-function-invalid"


def test_a_listed_definer_that_is_not_an_event_trigger_function_is_refused_whatever_it_returns(admin, world):
    for returns in ("integer", "trigger", "text"):
        before = [f"CREATE FUNCTION public.lb_shape() RETURNS {returns} LANGUAGE plpgsql SECURITY DEFINER "
                  "AS $$BEGIN RETURN NULL; END$$",
                  f"ALTER FUNCTION public.lb_shape() OWNER TO {PLATFORM}"]
        assert _attempt(admin, world, sorted([*LAKEBASE, "public.lb_shape()"]), before=before)[1] \
            == "tolerated-function-invalid", returns


def test_a_listed_function_that_does_not_return_event_trigger_is_refused_as_invoker_too(admin, world):
    invoker = ["CREATE FUNCTION public.lb_invoker() RETURNS integer LANGUAGE plpgsql AS $$BEGIN RETURN 1; END$$",
               f"ALTER FUNCTION public.lb_invoker() OWNER TO {PLATFORM}"]
    assert _attempt(admin, world, sorted([*LAKEBASE, "public.lb_invoker()"]), before=invoker)[1] \
        == "tolerated-function-invalid"


@pytest.mark.parametrize("setting", [f"role = '{PLATFORM}'", f"session_authorization = '{PLATFORM}'",
                                     "row_security = off", "statement_timeout = 0"])
def test_a_function_with_a_setting_other_than_search_path_is_refused(admin, world, setting):
    changed = [f"ALTER FUNCTION public.grant_all_on_new_sequences() SET {setting}"]
    assert _attempt(admin, world, LAKEBASE, before=changed)[1] == "tolerated-function-invalid"


def test_a_search_path_setting_is_allowed(admin, world):
    changed = ["ALTER FUNCTION public.grant_all_on_new_sequences() SET search_path = pg_catalog, public"]
    outcome = _attempt(admin, world, LAKEBASE, before=changed)[1]
    assert not isinstance(outcome, str), outcome


@pytest.mark.parametrize("language,body", [("internal", "'pg_backend_pid'"), ("plperl", "$$ return; $$")])
def test_an_event_trigger_function_in_another_language_is_refused(admin, world, language, body):
    if language == "plperl" and admin.execute(
            "SELECT count(*) FROM pg_catalog.pg_available_extensions WHERE name='plperl'").fetchone() == (0,):
        pytest.skip("plperl is not installed")
    before = ["CREATE EXTENSION IF NOT EXISTS plperl"] if language == "plperl" else []
    before += [f"CREATE FUNCTION public.lb_other() RETURNS event_trigger LANGUAGE {language} SECURITY DEFINER AS {body}",
               f"ALTER FUNCTION public.lb_other() OWNER TO {PLATFORM}"]
    assert _attempt(admin, world, sorted([*LAKEBASE, "public.lb_other()"]), before=before)[1] \
        == "tolerated-function-invalid"


def test_an_undecidable_predicate_still_counts_as_external_authority(admin, world):
    """Without a plpgsql language row the predicate is NULL, not false; the per-role check alone must refuse."""
    cfg = _bundle(world, LAKEBASE)["configuration"]
    with admin.transaction(force_rollback=True):
        oid = admin.execute("SELECT oid FROM pg_catalog.pg_roles WHERE rolname=%s", (cfg["personRole"],)).fetchone()[0]
        admin.execute("SET LOCAL search_path=pg_catalog")
        check = (privileges._EXTERNAL, privileges._external_parameters(oid, cfg, ()))
        assert admin.execute(*check).fetchone() == (False,)
        admin.execute("ALTER LANGUAGE plpgsql RENAME TO lb_renamed_language")
        assert admin.execute(*check).fetchone() == (True,)


def test_the_allowed_language_refuses_a_direct_call(admin, world):
    """The rule rests on this: PostgreSQL will not run a plpgsql event-trigger function on request."""
    for call in ("SELECT public.grant_all_on_new_sequences()",
                 "DO $$BEGIN PERFORM public.grant_all_on_new_sequences(); END$$"):
        with pytest.raises(psycopg.errors.FeatureNotSupported, match="can only be called as triggers"):
            admin.execute(call)


def test_a_tolerated_name_whose_function_is_swapped_for_a_callable_definer_is_refused(admin, world):
    swapped = ["ALTER FUNCTION public.grant_all_on_new_sequences() RENAME TO lb_original_helper",
               "CREATE FUNCTION public.grant_all_on_new_sequences() RETURNS integer LANGUAGE sql SECURITY DEFINER AS $$SELECT 1$$",
               f"ALTER FUNCTION public.grant_all_on_new_sequences() OWNER TO {PLATFORM}"]
    outcome = _attempt(admin, world, LAKEBASE, before=swapped)[1]
    assert outcome == "tolerated-function-invalid"


@pytest.mark.parametrize("role_key", ["ownerRole", "personRole", "batchRole"])
def test_ownership_transferred_to_a_configured_role_is_refused(admin, world, role_key):
    moved = ["ALTER FUNCTION public.grant_all_on_new_sequences() OWNER TO {%s}" % role_key]
    assert _attempt(admin, world, LAKEBASE, before=moved)[1] == "tolerated-function-invalid"


@pytest.mark.parametrize("role_key", ["ownerRole", "personRole", "batchRole"])
def test_a_configured_role_that_is_a_member_of_the_function_owner_is_refused(admin, world, role_key):
    member = [f"GRANT {PLATFORM} TO {{{role_key}}}"]
    # The install owner's own membership is also caught earlier by the role-scope check.
    assert _attempt(admin, world, LAKEBASE, before=member)[1] in ("tolerated-function-invalid", "role-scope-mismatch")


@pytest.mark.parametrize("role_key", ["ownerRole", "personRole", "batchRole"])
def test_an_execute_grant_reaching_a_configured_role_through_a_membership_is_refused(admin, world, role_key):
    indirect = [f"GRANT EXECUTE ON FUNCTION public.grant_all_on_new_sequences() TO {EXTRA}",
                f"GRANT {EXTRA} TO {{{role_key}}}"]
    assert _attempt(admin, world, LAKEBASE, before=indirect)[1] in ("tolerated-function-invalid", "role-scope-mismatch")


def test_an_execute_grant_to_an_unrelated_role_does_not_matter(admin, world):
    other = [f"GRANT EXECUTE ON FUNCTION public.grant_all_on_new_sequences() TO {EXTRA}"]
    assert not isinstance(_attempt(admin, world, LAKEBASE, before=other)[1], str)


def test_the_operator_trusts_the_body_and_the_external_owner_of_a_named_function(admin, world):
    """Documented in CONTRACT-081: the check pins signature, return type, language, settings and PUBLIC-only access,
    not the body or which unrelated role owns the function. This pins that boundary so a change is deliberate."""
    changed = [f"ALTER FUNCTION public.grant_all_on_new_sequences() OWNER TO {OTHER}",
               "CREATE OR REPLACE FUNCTION public.grant_all_on_new_sequences() RETURNS event_trigger "
               "LANGUAGE plpgsql SECURITY DEFINER AS $$BEGIN PERFORM 1; END$$"]
    assert not isinstance(_attempt(admin, world, LAKEBASE, before=changed)[1], str)


# --- the public umf-table CLI -------------------------------------------------------------------------

def _cli(args):
    import contextlib
    import io
    from umf_access.lifecycle.cli import main
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = main(args)
    return code, out.getvalue(), err.getvalue()


@pytest.fixture()
def cli_database(admin, world):
    """A fresh database holding Lakebase-shaped helpers; the module's throwaway cluster is removed afterwards."""
    cfg = world["configuration"]
    name = "umf_cli_" + os.urandom(4).hex()
    admin.execute(sql.SQL("CREATE DATABASE {}").format(sql.Identifier(name)))
    info = admin.info
    with psycopg.connect(host=info.host, port=info.port, user=info.user, dbname=name, autocommit=True) as db:
        db.execute(sql.SQL("CREATE SCHEMA {} AUTHORIZATION {}").format(
            sql.Identifier(cfg["schema"]), sql.Identifier(cfg["ownerRole"])))
        for helper in HELPERS:
            db.execute(sql.SQL("CREATE FUNCTION public.{}() RETURNS event_trigger LANGUAGE plpgsql SECURITY DEFINER "
                               "AS $$BEGIN NULL; END$$").format(sql.Identifier(helper)))
            db.execute(sql.SQL("ALTER FUNCTION public.{}() OWNER TO {}").format(
                sql.Identifier(helper), sql.Identifier(PLATFORM)))
    return f"host={info.host} port={info.port} user={info.user} dbname={name}"


def _plan(world, tolerated, directory, label):
    bundle = _bundle(world, tolerated)
    request = directory / f"{label}-request.json"
    request.write_text(json.dumps({"id": f"cli-{label}", "predecessor": None, "previous": None, "next": bundle}))
    output = directory / f"{label}-plan.json"
    code, out, err = _cli(["new", "--request", str(request), "--output", str(output)])
    assert code == 0, (out, err)
    return output, json.loads(output.read_text())["digest"]


def test_the_public_cli_refuses_without_the_list_and_installs_with_it(admin, world, cli_database, tmp_path):
    plain, plain_digest = _plan(world, None, tmp_path, "plain")
    code, out, err = _cli(["apply", "--plan", str(plain), "--approved-digest", plain_digest,
                           "--expected-head", "initial", "--dsn", cli_database])
    assert code == 1 and json.loads(err)["code"] == "external-authority-present", (out, err)

    listed, listed_digest = _plan(world, LAKEBASE, tmp_path, "listed")
    code, out, err = _cli(["apply", "--plan", str(listed), "--approved-digest", listed_digest,
                           "--expected-head", "initial", "--dsn", cli_database])
    assert code == 0 and json.loads(out)["status"] == "committed", (out, err)


def test_the_public_cli_refuses_a_listed_callable_definer(admin, world, cli_database, tmp_path):
    with psycopg.connect(cli_database, autocommit=True) as db:
        db.execute("CREATE FUNCTION public.lb_callable_definer() RETURNS integer LANGUAGE sql SECURITY DEFINER AS $$SELECT 1$$")
        db.execute(sql.SQL("ALTER FUNCTION public.lb_callable_definer() OWNER TO {}").format(sql.Identifier(PLATFORM)))
    listed, digest = _plan(world, sorted([*LAKEBASE, "public.lb_callable_definer()"]), tmp_path, "definer")
    code, out, err = _cli(["apply", "--plan", str(listed), "--approved-digest", digest,
                           "--expected-head", "initial", "--dsn", cli_database])
    assert code == 1 and json.loads(err)["code"] == "tolerated-function-invalid", (out, err)
