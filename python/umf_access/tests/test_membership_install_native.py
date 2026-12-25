# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

from pathlib import Path

import pytest
from psycopg import sql
from test_tolerated_functions_native import admin  # noqa: F401 -- `admin` is a fixture
from umf_access.lifecycle import (
    CatalogError,
    verify_native_catalog,
    verify_native_privileges,
)
from umf_codegen import compile_table_deployment

ROOT = Path(__file__).resolve().parents[3]
SOURCE = ROOT / "fixtures/table-lifecycle/memberships/studio.json"
CONFIGURATION = {
    "module": "teams", "schema": "teams_app", "ownerRole": "teams_owner", "personRole": "teams_person",
    "batchRole": "teams_batch", "ruleRole": "teams_rules", "groupRoles": {},
}


@pytest.fixture(scope="module")
def world(admin):  # noqa: F811
    for role in ("teams_owner", "teams_person", "teams_batch", "teams_rules", "teams_other"):
        admin.execute(sql.SQL("CREATE ROLE {} NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE NOREPLICATION")
                      .format(sql.Identifier(role)))
    admin.execute("GRANT teams_rules TO teams_owner WITH INHERIT FALSE, SET TRUE")
    admin.execute("CREATE SCHEMA teams_app AUTHORIZATION teams_owner")
    result = compile_table_deployment(SOURCE.read_text(), configuration=CONFIGURATION)
    assert result["status"] == "compiled", result
    return result["bundle"]


def _attempt(admin, bundle, *, before=(), after=(), check=verify_native_catalog):
    with admin.transaction(force_rollback=True):
        for statement in before:
            admin.execute(statement)
        admin.execute("SET LOCAL ROLE teams_owner")
        admin.execute("SET LOCAL search_path=pg_catalog")
        for step in bundle["steps"]:
            admin.execute(step["sql"])
        admin.execute("RESET ROLE")
        for statement in after:
            admin.execute(statement)
        admin.execute("SET LOCAL ROLE teams_owner")
        admin.execute("SET LOCAL search_path=pg_catalog")
        try:
            return check(admin, bundle) if check is verify_native_catalog else check(admin, bundle, person_roles=())
        except CatalogError as error:
            return str(error)


def _ok(outcome, bundle):
    assert isinstance(outcome, dict) and outcome["bundleDigest"] == bundle["bundleDigest"], outcome


def test_a_clean_install_is_verified(admin, world):  # noqa: F811
    _ok(_attempt(admin, world), world)
    _ok(_attempt(admin, world, check=verify_native_privileges), world)


@pytest.mark.parametrize("attribute", ["LOGIN", "SUPERUSER", "BYPASSRLS", "CREATEROLE", "REPLICATION", "CREATEDB"])
def test_a_rule_role_with_authority_is_refused(admin, world, attribute):  # noqa: F811
    assert _attempt(admin, world, before=[f"ALTER ROLE teams_rules {attribute}"]) == "rule-role-invalid"


def test_a_rule_role_that_is_a_member_of_a_role_is_refused(admin, world):  # noqa: F811
    assert _attempt(admin, world, before=["GRANT teams_other TO teams_rules"]) == "rule-role-invalid"


def test_another_member_of_the_rule_role_is_refused(admin, world):  # noqa: F811
    assert _attempt(admin, world, after=["GRANT teams_rules TO teams_other"]) == "rule-role-invalid"
    assert _attempt(admin, world, after=["GRANT teams_rules TO teams_other WITH SET TRUE, INHERIT FALSE"]) == "rule-role-invalid"


def test_the_creator_admin_row_is_refused_until_it_is_revoked(admin, world):  # noqa: F811
    row = "GRANT teams_rules TO teams_other WITH ADMIN TRUE, SET FALSE, INHERIT FALSE"
    assert _attempt(admin, world, after=[row]) == "rule-role-invalid"
    _ok(_attempt(admin, world, after=[row, "REVOKE teams_rules FROM teams_other"]), world)


def test_an_admin_only_intermediate_with_a_member_is_refused(admin, world):  # noqa: F811
    before = ["CREATE ROLE teams_mid NOLOGIN"]
    after = ["GRANT teams_rules TO teams_mid WITH ADMIN TRUE, SET FALSE, INHERIT FALSE", "GRANT teams_mid TO teams_other"]
    assert _attempt(admin, world, before=before, after=after) == "rule-role-invalid"


def test_a_second_admin_only_row_is_refused(admin, world):  # noqa: F811
    after = ["GRANT teams_rules TO teams_other WITH ADMIN TRUE, SET FALSE, INHERIT FALSE",
             "GRANT teams_rules TO teams_person WITH ADMIN TRUE, SET FALSE, INHERIT FALSE"]
    assert _attempt(admin, world, after=after) == "rule-role-invalid"


def test_an_admin_only_row_from_another_grantor_is_refused(admin, world):  # noqa: F811
    before = ["CREATE ROLE teams_granter NOLOGIN CREATEROLE", "GRANT teams_rules TO teams_granter WITH ADMIN TRUE, SET FALSE, INHERIT FALSE"]
    after = ["SET LOCAL ROLE teams_granter", "GRANT teams_rules TO teams_other WITH ADMIN TRUE, SET FALSE, INHERIT FALSE", "RESET ROLE"]
    assert _attempt(admin, world, before=before, after=after) == "rule-role-invalid"


def test_an_owner_that_inherits_the_rule_role_is_refused(admin, world):  # noqa: F811
    assert _attempt(admin, world, before=["GRANT teams_rules TO teams_owner WITH INHERIT TRUE, SET TRUE"]) == "rule-role-invalid"


def test_a_rule_role_that_owns_anything_else_is_refused(admin, world):  # noqa: F811
    outcome = _attempt(admin, world, after=["CREATE TABLE public.rule_owned (x int)", "ALTER TABLE public.rule_owned OWNER TO teams_rules"],
                       check=verify_native_privileges)
    assert outcome == "rule-role-invalid"


MUTATIONS = {
    "an extra column grant": ("GRANT SELECT (member_id) ON teams_app.team_member TO teams_rules", "membership-grant-mismatch"),
    "a table-wide grant": ("GRANT INSERT ON teams_app.share TO teams_rules", "membership-grant-mismatch"),
    "a changed search_path": ("ALTER FUNCTION teams_app.umf_member_team_admins(pg_catalog.text) SET search_path = public", "membership-catalog-mismatch"),
    "a public execute": ("GRANT EXECUTE ON FUNCTION teams_app.umf_member_team_admins(pg_catalog.text) TO PUBLIC", "membership-acl-mismatch"),
    "an extra grantee": ("GRANT EXECUTE ON FUNCTION teams_app.umf_member_team_admins(pg_catalog.text) TO teams_batch", "membership-acl-mismatch"),
    "a removed read policy": ('DROP POLICY umf_rule_read ON teams_app.share', "catalog-mismatch"),
    "an extra policy": ("CREATE POLICY extra ON teams_app.share FOR SELECT TO teams_batch USING (TRUE)", "catalog-mismatch"),
}


@pytest.mark.parametrize("name", MUTATIONS)
def test_a_changed_membership_installation_is_refused(admin, world, name):  # noqa: F811
    statement, code = MUTATIONS[name]
    assert _attempt(admin, world, after=[statement]) == code


def test_a_person_role_that_reaches_the_rule_role_is_refused(admin, world):  # noqa: F811
    outcome = _attempt(admin, world, after=["GRANT teams_rules TO teams_person"], check=verify_native_privileges)
    assert outcome == "role-scope-mismatch"
