# SPDX-License-Identifier: MIT OR Apache-2.0
"""Apply, replay and inspect one prepared migration on PostgreSQL 18.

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
roles = [cfg["ownerRole"], cfg["personRole"], cfg["batchRole"], cfg["groupRoles"]["billing_admin"], alice, bob]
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
    schema_created = False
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
    finally:
        admin.execute("RESET ROLE")
        if schema_created:
            admin.execute(sql.SQL("DROP SCHEMA {} CASCADE").format(sql.Identifier(cfg["schema"])))
        for role in reversed(created):
            admin.execute(sql.SQL("DROP ROLE {}").format(sql.Identifier(role)))

args.report.write_text(json.dumps({
    "serverMajor": 18,
    "scope": "one fabricated prepared migration; no managed or release claim",
    "assertions": checks,
    "count": len(checks),
    "planDigest": plan_digest,
}, indent=2) + "\n")
print(json.dumps({"passed": len(checks), "report": str(args.report)}))
