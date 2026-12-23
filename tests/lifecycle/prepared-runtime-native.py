# SPDX-License-Identifier: MIT OR Apache-2.0
"""The released prepared migration runtime, installed alone, installs tables on PostgreSQL 18.

`prepare` runs where UMF authoring is installed and writes one prepared initial migration per
profile: per-person and `umf.signed-identity/0.1`. `apply` runs in an environment holding only
the `umf-migration-runtime` wheel and psycopg, applies each migration as its owner role,
replays it, and inspects the committed head; on the shared profile it also writes, changes
and refuses to write while logged, the signing key. Every check the runtime makes on the installed
catalog runs, so a module missing from the wheel fails here.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
from uuid import uuid4

FIXTURE = Path(__file__).resolve().parents[2] / "crates/umf-codegen/tests/fixtures/inventory-initial-request.json"
SHARED = "umf.signed-identity/0.1"


def prepare(out: Path) -> None:
    from umf_access.build.migrations import prepare_table_migrations
    from umf_codegen import compile_table_deployment, compile_table_migration

    source = json.loads(FIXTURE.read_text())["next"]["source"]["utf8"]
    out.mkdir(parents=True, exist_ok=False)
    for profile in ("per-person", "shared"):
        prefix = "rt_" + uuid4().hex[:10] + "_"
        cfg = {"module": "demo", "schema": prefix + "schema", "ownerRole": prefix + "owner",
               "personRole": prefix + "person", "batchRole": prefix + "batch", "groupRoles": {}}
        people = [prefix + "alice"]
        if profile == "shared":
            cfg |= {"identityProfile": SHARED, "identityHostLogin": prefix + "host"}
            people = []
        deployed = compile_table_deployment(source, configuration=cfg)
        assert deployed["status"] == "compiled", deployed
        compiled = compile_table_migration(migration_id="001", previous_bundle=None,
                                           next_bundle=deployed["bundle"], predecessor=None)
        assert compiled["status"] == "compiled", compiled
        payload = prepare_table_migrations([compiled["plan"]])
        (out / f"{profile}.json").write_text(json.dumps({
            "configuration": cfg, "people": people, "planDigest": compiled["plan"]["digest"],
            "artifactDigest": hashlib.sha256(payload).hexdigest(), "migration": payload.decode(),
        }))


def apply(directory: Path, dsn: str) -> None:
    from importlib.util import find_spec

    import psycopg
    from psycopg import sql
    from umf_migration_runtime import (
        CatalogError,
        apply_prepared_table_migration,
        inspect_prepared_table_history,
        remove_identity_key,
        write_identity_key,
    )

    assert all(find_spec(name) is None for name in ("umf", "umf_access", "umf_codegen")), "authoring is installed"
    for path in sorted(directory.glob("*.json")):
        case = json.loads(path.read_text())
        cfg, people = case["configuration"], tuple(case["people"])
        payload = case["migration"].encode()
        roles = [cfg["ownerRole"], cfg["personRole"], cfg["batchRole"], *people]
        logins = [cfg["identityHostLogin"]] if "identityHostLogin" in cfg else []
        with psycopg.connect(dsn, autocommit=True) as admin:
            try:
                for role in roles:
                    admin.execute(sql.SQL("CREATE ROLE {} NOLOGIN").format(sql.Identifier(role)))
                for person in people:
                    admin.execute(sql.SQL("GRANT {} TO {} WITH INHERIT TRUE, SET FALSE").format(
                        sql.Identifier(cfg["personRole"]), sql.Identifier(person)))
                for login in logins:
                    admin.execute(sql.SQL("CREATE ROLE {} LOGIN").format(sql.Identifier(login)))
                    admin.execute(sql.SQL("GRANT {}, {} TO {} WITH SET TRUE, INHERIT FALSE").format(
                        sql.Identifier(cfg["personRole"]), sql.Identifier(cfg["batchRole"]), sql.Identifier(login)))
                admin.execute(sql.SQL("CREATE SCHEMA {} AUTHORIZATION {}").format(
                    sql.Identifier(cfg["schema"]), sql.Identifier(cfg["ownerRole"])))

                def run(call, **kwargs):
                    with admin.transaction():
                        admin.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(cfg["ownerRole"])))
                        admin.execute("SET LOCAL search_path=pg_catalog")
                        return call(admin, payload, trusted_artifact_digest=case["artifactDigest"],
                                    person_roles=people, **kwargs)

                first = run(apply_prepared_table_migration, approved_digest=case["planDigest"], expected_head=None)
                assert first["status"] == "applied-in-transaction", (path.stem, first)
                replay = run(apply_prepared_table_migration, approved_digest=case["planDigest"], expected_head=None,
                             expected_replay_head=first["headDigest"])
                assert replay["status"] == "already-applied", (path.stem, replay)
                history = run(inspect_prepared_table_history, expected_head=first["headDigest"])
                assert history["headDigest"] == first["headDigest"], (path.stem, history)
                if logins:
                    keys = sql.SQL("SELECT key_id FROM {}.umf_identity_keys ORDER BY 1").format(
                        sql.Identifier(cfg["schema"]))
                    with admin.transaction():
                        admin.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(cfg["ownerRole"])))
                        write_identity_key(admin, cfg["schema"], "k1", bytes(range(32)))
                        write_identity_key(admin, cfg["schema"], "k2", bytes(range(32, 64)))
                        remove_identity_key(admin, cfg["schema"], "k1")
                        assert admin.execute(keys).fetchall() == [("k2",)], path.stem
                    admin.execute("SET log_parameter_max_length = -1")
                    admin.execute("SET log_min_duration_statement = 0")
                    try:
                        with admin.transaction():
                            admin.execute(sql.SQL("SET LOCAL ROLE {}").format(sql.Identifier(cfg["ownerRole"])))
                            write_identity_key(admin, cfg["schema"], "k3", bytes(range(64, 96)))
                    except CatalogError as error:
                        assert str(error) == "identity-key-logged", error
                    else:
                        raise AssertionError("a key was written while statement logging could record it")
                    admin.execute("RESET log_min_duration_statement")
                    admin.execute("RESET log_parameter_max_length")
                print(f"{path.stem}: installed, replayed and inspected with the runtime wheel alone")
            finally:
                admin.execute(sql.SQL("DROP SCHEMA IF EXISTS {} CASCADE").format(sql.Identifier(cfg["schema"])))
                for role in [*logins, *reversed(roles)]:
                    admin.execute(sql.SQL("DROP ROLE IF EXISTS {}").format(sql.Identifier(role)))


parser = argparse.ArgumentParser()
commands = parser.add_subparsers(dest="command", required=True)
commands.add_parser("prepare").add_argument("out", type=Path)
applying = commands.add_parser("apply")
applying.add_argument("directory", type=Path)
applying.add_argument("--dsn", required=True)
args = parser.parse_args()
if args.command == "prepare":
    prepare(args.out)
else:
    apply(args.directory, args.dsn)
