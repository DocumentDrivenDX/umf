# SPDX-License-Identifier: MIT OR Apache-2.0
"""Changing the tolerated-function list of an existing installation on native PostgreSQL 18 (CONTRACT-081, #231).

Fabricated names; the same Unix-socket-only cluster as `test_tolerated_functions_native.py`.
"""
from __future__ import annotations

import hashlib
import json

import pytest
from test_tolerated_functions_native import (  # noqa: F401 -- `admin`, `world` and `cli_database` are fixtures
    EXTRA,
    LAKEBASE,
    PLATFORM,
    _cli,
    admin,
    cli_database,
    world,
)

import psycopg
from psycopg import sql
from umf_access.build.migrations import prepare_table_migrations
from umf_access.lifecycle import (
    CatalogError,
    MigrationRequest,
    PsycopgMigrationHost,
    apply_migration_on_host,
    apply_prepared_table_migration,
    apply_table_migration,
    inspect_prepared_table_history,
    inspect_table_history,
    read_table_head,
)
from umf_codegen import compile_table_deployment, compile_table_migration

HELPER = "public.lb_new_platform_helper()"
LONGER = sorted([*LAKEBASE, HELPER])
CREATE_HELPER = ("CREATE FUNCTION public.lb_new_platform_helper() RETURNS event_trigger LANGUAGE plpgsql "
                 "SECURITY DEFINER AS $$BEGIN NULL; END$$")
OWN_HELPER = f"ALTER FUNCTION public.lb_new_platform_helper() OWNER TO {PLATFORM}"
DROP_HELPER = "DROP FUNCTION public.lb_new_platform_helper()"


def _change(add=(), remove=()):
    return {"version": "umf.table-migration-options/0.8",
            "toleratedFunctions": {"add": list(add), "remove": list(remove)}}


class Installation:
    """One installation with its lineage, as a deployment host would keep it."""

    def __init__(self, db, world):
        self.db, self.cfg, self.text = db, world["configuration"], world["source"]["utf8"]
        self.plans, self.head, self.reference = [], None, None

    def bundle(self, names, *, revised=False):
        cfg = {**self.cfg, **({"toleratedFunctions": names} if names is not None else {})}
        result = compile_table_deployment(self._revised() if revised else self.text, configuration=cfg)
        assert result["status"] == "compiled", result
        return result["bundle"]

    def _revised(self):
        """The next source revision: one more optional column."""
        document = json.loads(self.text)
        module = document["modules"][0]
        ref = {"module": module["id"], "element": "note"}
        module["elements"].append({"id": "note", "kind": "field", "scalarType": "string", "cardinality": "one",
                                   "nullability": "absent-allowed", "extensions": {}})
        next(item for item in module["elements"] if item["kind"] == "record")["members"].append(ref)
        module["extensions"]["umf.tables"]["tables"][0]["columns"].append(
            {"field": ref, "name": "note", "nativeType": {"kind": "text"}})
        return json.dumps(document)

    def compile(self, bundle, options=None):
        previous = self.plans[-1] if self.plans else None
        return compile_table_migration(
            migration_id=f"{len(self.plans) + 1:03}", previous_bundle=previous and previous["next"], next_bundle=bundle,
            predecessor=previous and {"id": previous["id"], "digest": previous["digest"]}, options=options)

    def plan(self, bundle, options=None):
        result = self.compile(bundle, options)
        assert result["status"] == "compiled", result
        return result["plan"]

    def run(self, call):
        """One caller-owned transaction as the install owner; a refusal is returned as its code."""
        try:
            with self.db.transaction():
                self.db.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(self.cfg["ownerRole"])))
                self.db.execute("SET LOCAL search_path=pg_catalog")
                return call()
        except CatalogError as error:
            return str(error)

    def apply(self, plan, *, head=None, approved=None):
        return self.run(lambda: apply_table_migration(
            self.db, plan, approved_digest=approved or plan["digest"], expected_head=head or self.head, person_roles=()))

    def advance(self, plan):
        result = self.apply(plan)
        assert not isinstance(result, str), result
        assert result["status"] == "applied-in-transaction"
        self.plans.append(plan)
        self.head, self.reference = result["headDigest"], result["installationReference"]
        return result

    def inspect(self, bundle=None):
        return self.run(lambda: inspect_table_history(self.db, bundle or self.plans[-1]["next"], person_roles=()))


def _entry(installation, position):
    return installation.db.execute(sql.SQL("SELECT entry_digest FROM {}.umf_lifecycle_history WHERE position=%s").format(
        sql.Identifier(installation.cfg["schema"])), (position,)).fetchone()[0]


@pytest.fixture()
def installed(world, cli_database):  # noqa: F811
    with psycopg.connect(cli_database, autocommit=True) as db:
        installation = Installation(db, world)
        installation.advance(installation.plan(installation.bundle(LAKEBASE)))
        yield installation


@pytest.fixture()
def blocked(installed):
    """The platform adds one more function of the tolerated kind after the install."""
    installed.db.execute(CREATE_HELPER)
    installed.db.execute(OWN_HELPER)
    return installed


def test_a_new_platform_function_blocks_every_ordinary_path(blocked):
    """The reported state. An ordinary upgrade still cannot change the list, whatever it carries."""
    upgrade = blocked.plan(blocked.bundle(LAKEBASE, revised=True))
    assert blocked.apply(upgrade) == "external-authority-present"
    assert blocked.inspect() == "external-authority-present"
    for revised in (True, False):
        for options in (None, {"version": "umf.table-migration-options/0.1", "backfills": [], "concurrentIndexes": []}):
            result = blocked.compile(blocked.bundle(LONGER, revised=revised), options)
            assert result["status"] == "blocked"
            assert result["diagnostics"][0]["path"] == "/next/configuration"
    assert blocked.inspect(blocked.bundle(LONGER)) == "installed-generation-mismatch"


def test_an_approved_addition_unblocks_the_installation_and_is_recorded(blocked):
    before = blocked.plans[-1]["next"]
    old_reference = blocked.reference
    change = blocked.plan(blocked.bundle(LONGER), _change(add=[HELPER]))
    result = blocked.advance(change)
    after = change["next"]
    assert result["generation"] == 2 and result["installedBundleDigest"] == after["bundleDigest"]
    assert before["configurationDigest"] != after["configurationDigest"]
    assert before["bundleDigest"] != after["bundleDigest"] and before["sourceDigest"] == after["sourceDigest"]

    history = blocked.inspect()
    assert [entry["planDigest"] for entry in history["entries"]] == [plan["digest"] for plan in blocked.plans]
    recorded = blocked.db.execute(sql.SQL("SELECT payload->'plan'->'options' FROM {}.umf_lifecycle_history "
                                                  "WHERE position=2").format(sql.Identifier(blocked.cfg["schema"]))).fetchone()[0]
    assert recorded == _change(add=[HELPER])

    # The old list and the old installation reference no longer match; the new ones do.
    assert blocked.inspect(before) == "installed-generation-mismatch"
    assert blocked.run(lambda: read_table_head(blocked.db, before, old_reference)) == "installed-generation-mismatch"
    assert blocked.run(lambda: read_table_head(blocked.db, after, blocked.reference))["generation"] == 2

    # The upgrade that was refused now applies, and the change replays without effects.
    blocked.advance(blocked.plan(blocked.bundle(LONGER, revised=True)))
    assert blocked.apply(change, head=_entry(blocked, 1))["status"] == "already-applied"


def test_the_change_needs_its_exact_approval_and_head(blocked):
    change = blocked.plan(blocked.bundle(LONGER), _change(add=[HELPER]))
    assert blocked.apply(change, approved=blocked.plans[0]["digest"]) == "approval-required"
    assert blocked.apply(change, head="0" * 64) == "ledger-head-mismatch"
    assert blocked.inspect() == "external-authority-present"  # nothing was recorded


@pytest.mark.parametrize("statements", [
    [],  # does not exist
    ["CREATE FUNCTION public.lb_new_platform_helper() RETURNS integer LANGUAGE sql SECURITY DEFINER AS $$SELECT 1$$", OWN_HELPER],
    [CREATE_HELPER, "ALTER FUNCTION public.lb_new_platform_helper() OWNER TO {ownerRole}"],
    [CREATE_HELPER, OWN_HELPER, "GRANT EXECUTE ON FUNCTION public.lb_new_platform_helper() TO {personRole}"],
    [CREATE_HELPER, OWN_HELPER, f"GRANT EXECUTE ON FUNCTION public.lb_new_platform_helper() TO {EXTRA}",
     f"GRANT {EXTRA} TO {{batchRole}}"],
    [CREATE_HELPER, OWN_HELPER, "REVOKE EXECUTE ON FUNCTION public.lb_new_platform_helper() FROM PUBLIC"],
    [CREATE_HELPER, OWN_HELPER, "ALTER FUNCTION public.lb_new_platform_helper() SET row_security = off"],
], ids=["missing", "callable", "install-owned", "direct-grant", "grant-through-membership", "not-public", "setting"])
def test_an_added_name_must_pass_the_same_proof_as_at_install(installed, statements):
    names = {key: sql.Identifier(value) for key, value in installed.cfg.items() if isinstance(value, str)}
    change = installed.plan(installed.bundle(LONGER), _change(add=[HELPER]))
    with installed.db.transaction(force_rollback=True):
        for statement in statements:
            installed.db.execute(sql.SQL(statement).format(**names))
        assert installed.apply(change) == "tolerated-function-invalid"


def test_only_the_named_function_is_accepted(blocked):
    blocked.db.execute("CREATE FUNCTION public.lb_unlisted() RETURNS event_trigger LANGUAGE plpgsql AS $$BEGIN NULL; END$$")
    change = blocked.plan(blocked.bundle(LONGER), _change(add=[HELPER]))
    assert blocked.apply(change) == "external-authority-present"


def test_the_change_does_not_excuse_other_drift(blocked):
    """The installed generation is still verified completely before the list changes."""
    change = blocked.plan(blocked.bundle(LONGER), _change(add=[HELPER]))
    blocked.db.execute(sql.SQL("ALTER TABLE {}.notes ADD COLUMN drifted text").format(
        sql.Identifier(blocked.cfg["schema"])))
    assert blocked.apply(change) == "catalog-mismatch"


def test_a_removed_name_is_enforced_from_the_change_onwards(blocked):
    blocked.advance(blocked.plan(blocked.bundle(LONGER), _change(add=[HELPER])))
    removal = blocked.plan(blocked.bundle(LAKEBASE), _change(remove=[HELPER]))
    assert blocked.apply(removal) == "external-authority-present"  # still executable by every role
    blocked.db.execute(DROP_HELPER)
    blocked.advance(removal)
    assert blocked.inspect()["generation"] == 3

    # The function returns: the next check refuses it, and replaying the old addition does not bring it back.
    blocked.db.execute(CREATE_HELPER)
    blocked.db.execute(OWN_HELPER)
    assert blocked.inspect() == "external-authority-present"
    addition = blocked.plans[1]
    assert addition["fromBundleDigest"] == removal["toBundleDigest"]
    assert blocked.apply(addition, head=_entry(blocked, 1)) == "external-authority-present"


def test_a_listed_function_dropped_by_the_platform_can_be_removed(installed):
    installed.db.execute("DROP FUNCTION public.grant_usage_on_new_schema()")
    assert installed.inspect() == "tolerated-function-invalid"
    installed.advance(installed.plan(installed.bundle(LAKEBASE[:2]), _change(remove=LAKEBASE[2:])))
    assert installed.inspect()["generation"] == 2


def test_the_whole_list_can_be_removed_and_added_again(installed):
    for name in LAKEBASE:
        installed.db.execute(f"DROP FUNCTION {name}")
    installed.advance(installed.plan(installed.bundle(None), _change(remove=LAKEBASE)))
    assert "toleratedFunctions" not in installed.plans[-1]["next"]["configuration"]
    installed.db.execute(CREATE_HELPER)
    installed.db.execute(OWN_HELPER)
    installed.advance(installed.plan(installed.bundle([HELPER]), _change(add=[HELPER])))
    assert installed.inspect()["generation"] == 3


def test_the_prepared_runtime_applies_the_same_change(blocked):
    plans = [*blocked.plans, blocked.plan(blocked.bundle(LONGER), _change(add=[HELPER]))]
    payload = prepare_table_migrations(plans)
    pin = hashlib.sha256(payload).hexdigest()
    result = blocked.run(lambda: apply_prepared_table_migration(
        blocked.db, payload, trusted_artifact_digest=pin, approved_digest=plans[-1]["digest"],
        expected_head=blocked.head, person_roles=()))
    assert not isinstance(result, str), result
    history = blocked.run(lambda: inspect_prepared_table_history(
        blocked.db, payload, trusted_artifact_digest=pin, expected_head=result["headDigest"], person_roles=()))
    assert history["generation"] == 2


def test_the_change_is_refused_after_a_durable_approval(installed):
    """An installation whose head records a durable host approval needs a successor that does too (CONTRACT-081)."""
    db = installed.db
    plan = installed.plan(installed.bundle(LAKEBASE, revised=True), {
        "version": "umf.table-migration-options/0.3", "backfills": [], "concurrentIndexes": [],
        "reviewedChanges": [], "validations": []})
    assert plan["version"] == "umf.table-migration/0.3"
    file_digest, terms = "1" * 64, {"qualification_profile": "fabricated-v1", "evidence_digest": "2" * 64}
    db.execute(sql.SQL("SET ROLE {}").format(sql.Identifier(installed.cfg["ownerRole"])))
    db.execute("SET search_path=pg_catalog")
    host = PsycopgMigrationHost(db, person_roles=(), target_profile="local-postgresql18", installation_id="fabricated")
    receipt = host.record_approval(MigrationRequest(plan, installed.head, file_digest), decision="approved", **terms)
    result = apply_migration_on_host(host, plan, expected_head=installed.head, file_digest=file_digest,
                                     approval_id=receipt.receipt_id, **terms)
    db.execute("RESET ROLE")
    db.execute("RESET search_path")
    assert result["status"] == "committed"
    installed.plans.append(plan)
    installed.head = result["headDigest"]
    assert installed.inspect()["generation"] == 2

    db.execute(CREATE_HELPER)
    db.execute(OWN_HELPER)
    change = installed.plan(installed.bundle(LONGER, revised=True), _change(add=[HELPER]))
    assert installed.apply(change) == "catalog-mismatch"
    db.execute(DROP_HELPER)
    assert installed.inspect()["generation"] == 2  # nothing was recorded


def test_the_public_cli_changes_the_list(world, blocked, cli_database, tmp_path):  # noqa: F811
    first = blocked.plans[0]
    request, output = tmp_path / "request.json", tmp_path / "plan.json"
    request.write_text(json.dumps({"id": "002", "predecessor": {"id": first["id"], "digest": first["digest"]},
                                   "previous": first["next"], "next": blocked.bundle(LONGER),
                                   "options": _change(add=[HELPER])}))
    code, out, err = _cli(["new", "--request", str(request), "--output", str(output)])
    assert code == 0, (out, err)
    digest = json.loads(out)["digest"]
    apply = ["apply", "--plan", str(output), "--expected-head", blocked.head, "--dsn", cli_database]
    code, out, err = _cli(apply)
    assert code == 1 and json.loads(err)["code"] == "approval-required", (out, err)
    code, out, err = _cli([*apply, "--approved-digest", digest])
    assert code == 0 and json.loads(out)["status"] == "committed", (out, err)
