# SPDX-License-Identifier: MIT OR Apache-2.0
"""Move bundles with rounding numeric and timestamptz columns to the current shape on PostgreSQL 18.

The stored bundles were compiled before these columns became unconstrained.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path

import psycopg
from psycopg import sql
from umf_access.canonical import canonical_json
from umf_access.lifecycle import (
    CatalogError,
    apply_mixed_migration,
    apply_table_migration,
    inspect_table_history,
    ledger,
    mixed,
    verify_native_catalog,
)
from umf_codegen import (
    compile_table_deployment,
    compile_table_migration,
    discover_table_migration_changes,
    verify_table_migration,
)

parser = argparse.ArgumentParser()
parser.add_argument("--dsn", default="dbname=postgres")
args = parser.parse_args()
here = Path(__file__).parent
person = "plugin_shape_person"


def load(name):
    previous = json.loads((here / name).read_text())
    current = compile_table_deployment(previous["source"]["utf8"], configuration=previous["configuration"])
    assert current["status"] == "compiled", current
    return previous, current["bundle"]


def migrate(migration_id, previous, current, predecessor):
    options = None
    if previous is not None:
        markers = []
        for change in discover_table_migration_changes(previous, current):
            marker = {key: value for key, value in change.items() if key not in ("oldValue", "newValue")}
            if marker["kind"] == "change-column-type":
                marker["conversion"] = "pg-cast-v1"
            markers.append(marker)
        options = {"version": "umf.table-migration-options/0.2", "backfills": [], "concurrentIndexes": [],
                   "validations": [], "reviewedChanges": markers}
    return compile_table_migration(migration_id=migration_id, previous_bundle=previous, next_bundle=current,
                                   predecessor=predecessor, options=options)


plain, plain_current = load("rounding-shape-deployment.json")
related, related_current = load("rounding-shape-policy-deployment.json")
configuration = plain["configuration"]
schema = sql.Identifier(configuration["schema"])
roles = [configuration[key] for key in ("ownerRole", "personRole", "batchRole")]
roles += [*configuration["groupRoles"].values(), person]

replan = migrate("001", None, plain, None)
assert replan["status"] == "blocked" and "re-plan" in replan["diagnostics"][0]["message"], replan
upgrade = migrate("002", plain, plain_current, {"id": "001", "digest": "a" * 64})
assert upgrade["status"] == "compiled", upgrade

refused = migrate("002", related, related_current, {"id": "001", "digest": "a" * 64})
assert refused["status"] == "blocked", refused
message = refused["diagnostics"][0]["message"]
assert "notes.parent_id" in message and "row policy SQL names" in message, refused
assert migrate("003", plain_current, plain, {"id": "002", "digest": "a" * 64})["status"] == "blocked"

with psycopg.connect(args.dsn, autocommit=True) as admin:
    for role in roles:
        admin.execute(sql.SQL("CREATE ROLE {} NOLOGIN").format(sql.Identifier(role)))
    try:
        admin.execute(sql.SQL("GRANT {} TO {} WITH INHERIT TRUE, SET FALSE").format(
            sql.Identifier(configuration["personRole"]), sql.Identifier(person)))

        def create_schema():
            admin.execute(sql.SQL("CREATE SCHEMA {} AUTHORIZATION {}").format(
                schema, sql.Identifier(configuration["ownerRole"])))

        def as_owner(statements, verified=None):
            with admin.transaction():
                admin.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(configuration["ownerRole"])))
                admin.execute("SET LOCAL search_path=pg_catalog")
                for statement in statements:
                    admin.execute(statement)
                if verified is not None:
                    verify_native_catalog(admin, verified)

        def insert(row_id):
            return admin.execute(sql.SQL(
                "INSERT INTO {}.notes (id,owner) VALUES (%s,'x') RETURNING amount::text, history::text"
            ).format(schema), (row_id,)).fetchone()

        create_schema()
        as_owner(step["sql"] for step in plain["steps"])
        assert insert("old") == ("1.00", "{}")
        as_owner((step["sql"] for step in upgrade["plan"]["steps"]), verified=plain_current)
        assert insert("new") == ("1", "{}")
        admin.execute(sql.SQL("DROP SCHEMA {} CASCADE").format(schema))

        # The refusal matches what PostgreSQL would have done.
        create_schema()
        for step in related["steps"]:
            admin.execute(step["sql"])
        try:
            admin.execute(sql.SQL("ALTER TABLE {}.notes ALTER COLUMN parent_id TYPE numeric").format(schema))
        except psycopg.errors.FeatureNotSupported:
            pass
        else:
            raise AssertionError("PostgreSQL altered a column that a row policy reads")
    finally:
        admin.execute(sql.SQL("DROP SCHEMA IF EXISTS {} CASCADE").format(schema))
        for role in reversed(roles):
            admin.execute(sql.SQL("DROP OWNED BY {}").format(sql.Identifier(role)))
            admin.execute(sql.SQL("DROP ROLE {}").format(sql.Identifier(role)))

# A ledger installed by the earlier compiler stays extendable.
earlier = json.loads((here / "rounding-shape-plan.json").read_text())
assert not earlier["next"]["configuration"]["groupRoles"]["équipe"].isspace()
current = compile_table_deployment(earlier["next"]["source"]["utf8"],
                                   configuration=earlier["next"]["configuration"])["bundle"]
extension = migrate("002", earlier["next"], current, {"id": "001", "digest": earlier["digest"]})["plan"]
configuration = earlier["next"]["configuration"]
schema = sql.Identifier(configuration["schema"])
roles = [configuration[key] for key in ("ownerRole", "personRole", "batchRole")]
roles += [*configuration["groupRoles"].values(), person]
# A plan without its steps is malformed, even under a matching digest.
malformed = {key: value for key, value in earlier.items() if key not in ("steps", "digest")}
malformed["digest"] = hashlib.sha256(canonical_json(malformed).encode()).hexdigest()
try:
    verify_table_migration(malformed)
except ValueError as error:
    assert error.code == "TABLE_MIGRATION_UNSUPPORTED", error
else:
    raise AssertionError("a plan without steps was accepted")
owner = sql.Identifier(configuration["ownerRole"])
history = sql.SQL("{}.umf_lifecycle_history").format(schema)
with psycopg.connect(args.dsn, autocommit=True) as admin:
    for role in roles:
        admin.execute(sql.SQL("CREATE ROLE {} NOLOGIN").format(sql.Identifier(role)))
    try:
        admin.execute(sql.SQL("GRANT {} TO {} WITH INHERIT TRUE, SET FALSE").format(
            sql.Identifier(configuration["personRole"]), sql.Identifier(person)))
        admin.execute(sql.SQL("CREATE SCHEMA {} AUTHORIZATION {}").format(schema, owner))

        # Install 001 as the earlier release did: today's runner admits no such new plan.
        current_checks = ledger._verified_plan, ledger._authorize_new_effects
        ledger._verified_plan, ledger._authorize_new_effects = lambda plan: plan, lambda plan: None
        try:
            with admin.transaction():
                admin.execute(sql.SQL("SET LOCAL ROLE {}").format(owner))
                admin.execute("SET LOCAL search_path=pg_catalog")
                head = apply_table_migration(admin, earlier, approved_digest=earlier["digest"],
                                             expected_head=None, person_roles=(person,))["headDigest"]
        finally:
            ledger._verified_plan, ledger._authorize_new_effects = current_checks

        admin.execute(sql.SQL("SET ROLE {}").format(owner))
        admin.execute("SET search_path=pg_catalog")
        # A stored plan that no longer matches its own digest is still refused.
        with admin.transaction(force_rollback=True):
            admin.execute(sql.SQL("ALTER TABLE {} DISABLE TRIGGER USER").format(history))
            admin.execute(sql.SQL("UPDATE {} SET payload=jsonb_set(payload,'{{plan,id}}','\"000\"')").format(history))
            try:
                inspect_table_history(admin, earlier["next"], person_roles=(person,))
            except CatalogError as error:
                assert str(error) == "ledger-digest-conflict", error
            else:
                raise AssertionError("an edited stored plan was accepted")
        apply_mixed_migration(admin, extension, approved_digest=extension["digest"], expected_head=head,
                              person_roles=(person,), file_digest="b" * 64)
        with admin.transaction():
            entries = inspect_table_history(admin, current, person_roles=(person,))["entries"]
        assert [entry["migrationId"] for entry in entries] == ["001", "002"], entries
    finally:
        admin.execute("RESET ROLE")
        admin.execute(sql.SQL("DROP SCHEMA IF EXISTS {} CASCADE").format(schema))
        for role in reversed(roles):
            admin.execute(sql.SQL("DROP OWNED BY {}").format(sql.Identifier(role)))
            admin.execute(sql.SQL("DROP ROLE {}").format(sql.Identifier(role)))

# umf-codegen 0.10.22 wrote this history: 002 widens events.owner from
# timestamptz(3) to timestamptz while the notes policy names its own owner.
installed = json.loads((here / "rounding-shape-history.json").read_text())
configuration = installed[-1]["next"]["configuration"]
schema = sql.Identifier(configuration["schema"])
roles = [configuration[key] for key in ("ownerRole", "personRole", "batchRole")] + [person]
owner = sql.Identifier(configuration["ownerRole"])
source = json.loads(installed[-1]["next"]["source"]["utf8"])
module = source["modules"][0]
module["elements"].append({"id": "eventNote", "kind": "field", "scalarType": "string", "cardinality": "one",
                           "nullability": "absent-allowed", "extensions": {}})
next(element for element in module["elements"] if element["id"] == "Event")["members"].append(
    {"module": "demo", "element": "eventNote"})
module["extensions"]["umf.tables"]["tables"][1]["columns"].append(
    {"field": {"module": "demo", "element": "eventNote"}, "name": "note", "nativeType": {"kind": "text"}})
current = compile_table_deployment(json.dumps(source), configuration=configuration)["bundle"]
successor = migrate("003", installed[-1]["next"], current,
                    {"id": "002", "digest": installed[-1]["digest"]})["plan"]
with psycopg.connect(args.dsn, autocommit=True) as admin:
    for role in roles:
        admin.execute(sql.SQL("CREATE ROLE {} NOLOGIN").format(sql.Identifier(role)))
    try:
        admin.execute(sql.SQL("GRANT {} TO {} WITH INHERIT TRUE, SET FALSE").format(
            sql.Identifier(configuration["personRole"]), sql.Identifier(person)))
        admin.execute(sql.SQL("CREATE SCHEMA {} AUTHORIZATION {}").format(schema, owner))
        head = None
        checks = [(module, name, getattr(module, name)) for module in (ledger, mixed)
                  for name in ("_verified_plan", "_authorize_new_effects")]
        for module, name, _ in checks:
            setattr(module, name, (lambda plan: plan) if name == "_verified_plan" else (lambda plan: None))
        try:
            for plan in installed:
                with admin.transaction():
                    admin.execute(sql.SQL("SET LOCAL ROLE {}").format(owner))
                    admin.execute("SET LOCAL search_path=pg_catalog")
                    if head is None:
                        head = apply_table_migration(admin, plan, approved_digest=plan["digest"],
                                                     expected_head=None, person_roles=(person,))["headDigest"]
                        continue
                admin.execute(sql.SQL("SET ROLE {}").format(owner))
                admin.execute("SET search_path=pg_catalog")
                head = apply_mixed_migration(admin, plan, approved_digest=plan["digest"], expected_head=head,
                                             person_roles=(person,), file_digest="b" * 64)["headDigest"]
                admin.execute("RESET ROLE")
        finally:
            for module, name, check in checks:
                setattr(module, name, check)

        admin.execute(sql.SQL("SET ROLE {}").format(owner))
        admin.execute("SET search_path=pg_catalog")
        apply_mixed_migration(admin, successor, approved_digest=successor["digest"], expected_head=head,
                              person_roles=(person,), file_digest="c" * 64)
        with admin.transaction():
            entries = inspect_table_history(admin, current, person_roles=(person,))["entries"]
        assert [entry["migrationId"] for entry in entries] == ["001", "002", "003"], entries
    finally:
        admin.execute("RESET ROLE")
        admin.execute(sql.SQL("DROP SCHEMA IF EXISTS {} CASCADE").format(schema))
        for role in reversed(roles):
            admin.execute(sql.SQL("DROP OWNED BY {}").format(sql.Identifier(role)))
            admin.execute(sql.SQL("DROP ROLE {}").format(sql.Identifier(role)))
print("column shape migration passed")
