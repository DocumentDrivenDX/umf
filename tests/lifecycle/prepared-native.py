# SPDX-License-Identifier: MIT OR Apache-2.0
"""Apply, replay and inspect prepared migrations on PostgreSQL 18, including changes of the tolerated lists.

The compiler runs only while issuing the artifact. Application, replay and
lost-response inspection go through the prepared entry points.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
from uuid import uuid4

import psycopg
from psycopg import sql
from umf_access.build.migrations import prepare_table_migrations
from umf_access.lifecycle import CatalogError, apply_prepared_table_migration, inspect_prepared_table_history
from umf_codegen import compile_table_deployment, compile_table_migration

parser = argparse.ArgumentParser()
parser.add_argument("--dsn", default="dbname=postgres")
parser.add_argument("--fixtures", type=Path, default=Path("fixtures/table-lifecycle/legal"))
parser.add_argument("--report", type=Path, required=True)
args = parser.parse_args()
checks: list[str] = []


def check(name: str, condition: bool) -> None:
    assert condition, name
    checks.append(name)


def without_seeds(value):
    if isinstance(value, dict):
        return {key: [] if key == "seedSets" else without_seeds(item) for key, item in value.items()}
    if isinstance(value, list):
        return [without_seeds(item) for item in value]
    return value


prefix = "prep_" + uuid4().hex[:12] + "_"
cfg = {
    "module": "legal_lifecycle",
    "schema": prefix + "schema",
    "ownerRole": prefix + "owner",
    "personRole": prefix + "person",
    "batchRole": prefix + "batch",
    "groupRoles": {"billing_admin": prefix + "billing"},
}
alice, bob = prefix + "alice", prefix + "bob"
platform, stranger = prefix + "platform", prefix + "stranger"
roles = [cfg["ownerRole"], cfg["personRole"], cfg["batchRole"], cfg["groupRoles"]["billing_admin"], alice, bob, platform, stranger]
helper, helper_name = sql.Identifier("public", prefix + "helper"), f"public.{prefix}helper()"
document = without_seeds(json.loads((args.fixtures / "initial.json").read_text()))
text = json.dumps(document, separators=(",", ":")).replace("legal_alice", alice).replace("legal_bob", bob)
deployed = compile_table_deployment(text, configuration=cfg)
assert deployed["status"] == "compiled", deployed
compiled = compile_table_migration(
    migration_id="001", previous_bundle=None, next_bundle=deployed["bundle"], predecessor=None,
)
assert compiled["status"] == "compiled", compiled
payload = prepare_table_migrations([compiled["plan"]])
artifact_digest = hashlib.sha256(payload).hexdigest()
plan_digest = compiled["plan"]["digest"]
file_digest = hashlib.sha256(b"prepared native fixture").hexdigest()

with psycopg.connect(args.dsn, autocommit=True) as admin:
    created: list[str] = []
    schema_created = helper_created = extension_created = False
    try:
        for role in roles:
            admin.execute(sql.SQL(
                "CREATE ROLE {} NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE NOREPLICATION"
            ).format(sql.Identifier(role)))
            created.append(role)
        for person in (alice, bob):
            admin.execute(sql.SQL("GRANT {} TO {} WITH INHERIT TRUE, SET FALSE").format(
                sql.Identifier(cfg["personRole"]), sql.Identifier(person),
            ))
        admin.execute(sql.SQL("GRANT {} TO {} WITH INHERIT TRUE, SET FALSE").format(
            sql.Identifier(cfg["groupRoles"]["billing_admin"]), sql.Identifier(alice),
        ))
        admin.execute(sql.SQL("CREATE SCHEMA {} AUTHORIZATION {}").format(
            sql.Identifier(cfg["schema"]), sql.Identifier(cfg["ownerRole"]),
        ))
        schema_created = True

        def apply(**kwargs):
            with admin.transaction():
                admin.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(cfg["ownerRole"])))
                admin.execute("SET LOCAL search_path=pg_catalog")
                return apply_prepared_table_migration(
                    admin, payload, trusted_artifact_digest=artifact_digest, approved_digest=plan_digest,
                    expected_head=None, person_roles=(alice, bob), **kwargs,
                )

        first = apply(file_digest=file_digest)
        check("prepared-apply-commits-in-caller-transaction", first["status"] == "applied-in-transaction" and first["generation"] == 1)
        head = first["headDigest"]
        try:
            apply()
        except CatalogError as error:
            check("replay-without-committed-head-refuses", str(error) == "ledger-head-mismatch")
        else:
            raise AssertionError("replay without the committed head was admitted")
        try:
            apply(expected_replay_head=head)
        except CatalogError as error:
            check("replay-without-recorded-file-digest-refuses", str(error) == "migration-file-digest-conflict")
        else:
            raise AssertionError("replay without the recorded file digest was admitted")
        try:
            apply(file_digest="0" * 64, expected_replay_head=head)
        except CatalogError as error:
            check("replay-with-a-different-file-digest-refuses", str(error) == "migration-file-digest-conflict")
        else:
            raise AssertionError("replay with a different file digest was admitted")
        replay = apply(file_digest=file_digest, expected_replay_head=head)
        check("prepared-replay-does-not-reapply", replay["status"] == "already-applied" and replay["headDigest"] == head)
        with admin.transaction():
            admin.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(cfg["ownerRole"])))
            admin.execute("SET LOCAL search_path=pg_catalog")
            history = inspect_prepared_table_history(
                admin, payload, trusted_artifact_digest=artifact_digest, expected_head=first["headDigest"],
                person_roles=(alice, bob),
            )
        check(
            "fresh-transaction-sees-the-committed-head",
            history["generation"] == 1 and history["headDigest"] == first["headDigest"],
        )

        # The platform adds a PUBLIC-executable event-trigger function after the install (#231).
        admin.execute(sql.SQL("CREATE FUNCTION {}() RETURNS event_trigger LANGUAGE plpgsql AS $$BEGIN NULL; END$$").format(helper))
        helper_created = True
        admin.execute(sql.SQL("ALTER FUNCTION {}() OWNER TO {}").format(helper, sql.Identifier(platform)))

        def prepared(call, plans, **kwargs):
            """One prepared entry point in its own transaction; a refusal is returned as its code."""
            artifact = prepare_table_migrations(plans)
            try:
                with admin.transaction():
                    admin.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(cfg["ownerRole"])))
                    admin.execute("SET LOCAL search_path=pg_catalog")
                    return call(admin, artifact, trusted_artifact_digest=hashlib.sha256(artifact).hexdigest(),
                                person_roles=(alice, bob), **kwargs)
            except CatalogError as error:
                return str(error)

        def change(plans, names, *, add=(), remove=(), key="toleratedFunctions"):
            listed = {**{name: item for name, item in plans[-1]["next"]["configuration"].items() if name != key},
                      **({key: names} if names else {})}
            result = compile_table_migration(
                migration_id=f"{len(plans) + 1:03}", previous_bundle=plans[-1]["next"],
                next_bundle=compile_table_deployment(text, configuration=listed)["bundle"],
                predecessor={"id": plans[-1]["id"], "digest": plans[-1]["digest"]},
                options={"version": "umf.table-migration-options/0.8",
                         key: {"add": list(add), "remove": list(remove)}},
            )
            assert result["status"] == "compiled", result
            return [*plans, result["plan"]]

        installed = [compiled["plan"]]
        check("a-new-platform-function-is-refused",
              prepared(inspect_prepared_table_history, installed, expected_head=head) == "external-authority-present")
        added = change(installed, [helper_name], add=[helper_name])
        second = prepared(apply_prepared_table_migration, added, approved_digest=added[-1]["digest"], expected_head=head)
        check("an-approved-change-adds-its-name", type(second) is dict and second["generation"] == 2)
        inspected = prepared(inspect_prepared_table_history, added, expected_head=second["headDigest"])
        check("the-change-is-in-the-history", type(inspected) is dict and len(inspected["entries"]) == 2)
        removed = change(added, [], remove=[helper_name])
        removal = {"approved_digest": removed[-1]["digest"], "expected_head": second["headDigest"]}
        check("a-removal-is-refused-while-the-function-is-callable-by-public",
              prepared(apply_prepared_table_migration, removed, **removal) == "external-authority-present")
        admin.execute(sql.SQL("DROP FUNCTION {}()").format(helper))
        helper_created = False
        third = prepared(apply_prepared_table_migration, removed, **removal)
        check("the-name-is-removed", type(third) is dict and third["generation"] == 3)

        # The platform grants on the installation's objects to its own role (#234).
        schema = sql.Identifier(cfg["schema"])

        def grant(role):
            admin.execute(sql.SQL("GRANT ALL ON ALL TABLES IN SCHEMA {} TO {} WITH GRANT OPTION").format(
                schema, sql.Identifier(role)))

        def inspect_refused(plans, expected_head):
            return type(prepared(inspect_prepared_table_history, plans, expected_head=expected_head)) is str

        grant(platform)
        check("an-unlisted-platform-grant-is-refused", inspect_refused(removed, third["headDigest"]))
        listed = change(removed, [platform], add=[platform], key="toleratedGrantees")
        fourth = prepared(apply_prepared_table_migration, listed, approved_digest=listed[-1]["digest"],
                          expected_head=third["headDigest"])
        check("an-approved-change-adds-the-grantee", type(fourth) is dict and fourth["generation"] == 4)
        check("the-listed-grantee-is-accepted", not inspect_refused(listed, fourth["headDigest"]))
        grant(stranger)
        check("a-grant-to-any-other-role-is-still-refused", inspect_refused(listed, fourth["headDigest"]))
        admin.execute(sql.SQL("REVOKE ALL ON ALL TABLES IN SCHEMA {} FROM {}").format(schema, sql.Identifier(stranger)))

        # The platform owns an extension whose functions PUBLIC can execute (#234).
        if admin.execute("SELECT count(*) FROM pg_extension WHERE extname='pg_trgm'").fetchone() == (0,):
            admin.execute("CREATE EXTENSION pg_trgm WITH SCHEMA public VERSION '1.3'")
            extension_created = True
            check("an-unlisted-extension-is-refused",
                  prepared(inspect_prepared_table_history, listed, expected_head=fourth["headDigest"]) == "external-authority-present")
            extended = change(listed, ["pg_trgm"], add=["pg_trgm"], key="toleratedExtensions")
            fifth = prepared(apply_prepared_table_migration, extended, approved_digest=extended[-1]["digest"],
                             expected_head=fourth["headDigest"])
            check("an-approved-change-adds-the-extension", type(fifth) is dict and fifth["generation"] == 5)
            admin.execute("ALTER EXTENSION pg_trgm UPDATE")
            check("functions-added-by-an-extension-update-are-accepted", not inspect_refused(extended, fifth["headDigest"]))
    finally:
        admin.execute("RESET ROLE")
        if extension_created:
            admin.execute("DROP EXTENSION pg_trgm")
        if helper_created:
            admin.execute(sql.SQL("DROP FUNCTION {}()").format(helper))
        if schema_created:
            admin.execute(sql.SQL("DROP SCHEMA {} CASCADE").format(sql.Identifier(cfg["schema"])))
        for role in reversed(created):
            admin.execute(sql.SQL("DROP ROLE {}").format(sql.Identifier(role)))

args.report.write_text(json.dumps({
    "serverMajor": 18,
    "scope": "fabricated prepared migrations; no managed or release claim",
    "assertions": checks,
    "count": len(checks),
    "planDigest": plan_digest,
}, indent=2) + "\n")
print(json.dumps({"passed": len(checks), "report": str(args.report)}))
