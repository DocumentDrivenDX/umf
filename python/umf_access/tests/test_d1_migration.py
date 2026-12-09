# SPDX-License-Identifier: MIT OR Apache-2.0
"""SQLite transaction oracle for the D1 additive table migration profile."""

import asyncio
import hashlib
import json
import sqlite3
from pathlib import Path

import pytest
from umf_access.build.d1 import prepare_d1_read
from umf_access.build.d1_migrations import prepare_d1_migration
from umf_access.d1 import (
    D1InstallationError,
    apply_prepared_d1_migration,
    inspect_prepared_d1,
    install_prepared_d1,
)

_SOURCE = (
    Path(__file__).resolve().parents[2]
    / "umf_access_generated_executor"
    / "tests"
    / "fixtures"
    / "generated_read_algebra_v8_genuine"
    / "root-positive"
    / "source.umf.json"
)


def _append_table(previous):
    successor = json.loads(previous)
    module = successor["modules"][0]
    fields = {"taskId": "queueId", "taskOwner": "queueOwner", "taskValue": "queueValue"}

    def copy(value):
        if isinstance(value, dict):
            return {k: copy(v) for k, v in value.items()}
        if isinstance(value, list):
            return [copy(v) for v in value]
        return {**fields, "Task": "Queue", "tasks": "queue"}.get(value, value)

    module["elements"].extend(
        copy(element)
        for element in tuple(module["elements"])
        if element["id"] in {*fields, "Task"}
    )
    tables = module["extensions"]["umf.tables"]["tables"]
    table = copy(tables[-1])
    table["foreignKeys"] = []
    tables.append(table)
    views = module["extensions"]["umf.access"]["views"]
    views.append(copy(views[-1]))
    return successor


def test_d1_additive_migration_guards_head_and_preserves_rows():
    previous = _SOURCE.read_bytes()
    successor = json.dumps(_append_table(previous)).encode()
    initial = prepare_d1_read(previous, policy="worker-owner/1")
    final = prepare_d1_read(successor, policy="worker-owner/1")
    migration = prepare_d1_migration(previous, successor, policy="worker-owner/1")
    connection = sqlite3.connect(":memory:")
    connection.row_factory = sqlite3.Row
    connection.execute("PRAGMA foreign_keys = ON")

    def digest(payload):
        return hashlib.sha256(payload).hexdigest()

    async def batch(statements):
        with connection:
            connection.execute("BEGIN IMMEDIATE")
            return [
                [dict(row) for row in connection.execute(sql)] for sql in statements
            ]

    def inspect(payload):
        return asyncio.run(
            inspect_prepared_d1(payload, expected_sha256=digest(payload), batch=batch)
        )

    try:
        old = asyncio.run(
            install_prepared_d1(initial, expected_sha256=digest(initial), batch=batch)
        )
        with connection:
            connection.execute(
                "INSERT INTO notes VALUES ('a', 'alice', 1, 123, 'retained')"
            )

        def apply(run=batch, head=old, payload=migration):
            return asyncio.run(
                apply_prepared_d1_migration(
                    payload,
                    expected_sha256=digest(migration),
                    expected_head=head,
                    batch=run,
                )
            )

        async def broken_successor_guard(statements):
            # A real SQL postcondition must abort the entire batch.
            return await batch(
                (
                    *statements[:2],
                    "CREATE INDEX extra ON queue(task_owner)",
                    *statements[2:],
                )
            )

        with pytest.raises(D1InstallationError):
            apply(head="0" * 64)
        with pytest.raises(D1InstallationError):
            apply(payload=migration + b" ")
        with pytest.raises(sqlite3.IntegrityError):
            apply(run=broken_successor_guard)
        assert inspect(initial) == old
        assert (
            connection.execute(
                "SELECT name FROM sqlite_schema WHERE name = 'queue'"
            ).fetchall()
            == []
        )
        with connection:
            connection.execute("CREATE INDEX extra ON notes(owner)")
        with pytest.raises(sqlite3.IntegrityError):
            apply()
        with connection:
            connection.execute("DROP INDEX extra")

        async def response_lost(statements):
            await batch(statements)
            raise TimeoutError("response lost after commit")

        with pytest.raises(TimeoutError):
            apply(run=response_lost)
        assert inspect(final) == json.loads(migration)["head"]
        assert (
            connection.execute("SELECT payload FROM notes").fetchone()[0] == "retained"
        )
        with pytest.raises(sqlite3.IntegrityError):
            apply()
        assert inspect(final) == json.loads(final)["head"]
    finally:
        connection.close()


def test_d1_migration_refuses_changes_to_existing_source():
    previous = _SOURCE.read_bytes()
    successor = _append_table(previous)
    table = successor["modules"][0]["extensions"]["umf.tables"]["tables"][0]
    table["columns"][0]["nativeType"] = {"kind": "boolean"}
    with pytest.raises(ValueError, match="unsupported native scalar mapping"):
        prepare_d1_migration(
            previous, json.dumps(successor).encode(), policy="worker-owner/1"
        )


def test_d1_physical_renames_preserve_rows_and_rewrite_foreign_keys():
    previous = _SOURCE.read_bytes()
    successor = json.loads(previous)
    note = successor["modules"][0]["extensions"]["umf.tables"]["tables"][0]
    note["name"] = "notes_v2"
    for column in note["columns"]:
        if column["name"] in {"id", "payload"}:
            column["name"] += "_v2"
    encoded = json.dumps(successor).encode()
    old_artifact = prepare_d1_read(previous, policy="worker-owner/1")
    new_artifact = prepare_d1_read(encoded, policy="worker-owner/1")
    migration = prepare_d1_migration(previous, encoded, policy="worker-owner/1")
    connection = sqlite3.connect(":memory:")
    connection.row_factory = sqlite3.Row
    connection.execute("PRAGMA foreign_keys = ON")

    async def batch(statements):
        with connection:
            connection.execute("BEGIN IMMEDIATE")
            return [
                [dict(row) for row in connection.execute(sql)] for sql in statements
            ]

    async def run():
        old_head = await install_prepared_d1(
            old_artifact,
            expected_sha256=hashlib.sha256(old_artifact).hexdigest(),
            batch=batch,
        )
        with connection:
            connection.execute("INSERT INTO notes VALUES ('a', 'alice', 1, -123, 'é')")
            connection.execute("INSERT INTO tasks VALUES ('a', 'alice', 'child')")
            connection.execute("CREATE VIEW outsider AS SELECT payload FROM notes")

        async def apply(execute):
            return await apply_prepared_d1_migration(
                migration,
                expected_sha256=hashlib.sha256(migration).hexdigest(),
                expected_head=old_head,
                batch=execute,
            )

        with pytest.raises(sqlite3.IntegrityError):
            await apply(batch)
        with connection:
            connection.execute("DROP VIEW outsider")

        async def postcondition_failure(statements):
            return await batch(
                (
                    *statements[:-2],
                    "CREATE INDEX unexpected ON notes_v2(payload_v2)",
                    *statements[-2:],
                )
            )

        with pytest.raises(sqlite3.IntegrityError):
            await apply(postcondition_failure)
        assert (
            await inspect_prepared_d1(
                old_artifact,
                expected_sha256=hashlib.sha256(old_artifact).hexdigest(),
                batch=batch,
            )
            == old_head
        )
        assert tuple(connection.execute("SELECT * FROM notes").fetchone()) == (
            "a",
            "alice",
            1,
            -123,
            "é",
        )
        assert (
            connection.execute("PRAGMA foreign_key_list(tasks)").fetchone()["table"]
            == "notes"
        )

        async def lost_reply(statements):
            await batch(statements)
            raise TimeoutError

        with pytest.raises(TimeoutError):
            await apply(lost_reply)
        assert (
            await inspect_prepared_d1(
                new_artifact,
                expected_sha256=hashlib.sha256(new_artifact).hexdigest(),
                batch=batch,
            )
            == json.loads(new_artifact)["head"]
        )
        assert tuple(connection.execute("SELECT * FROM notes_v2").fetchone()) == (
            "a",
            "alice",
            1,
            -123,
            "é",
        )
        assert tuple(connection.execute("SELECT * FROM tasks").fetchone()) == (
            "a",
            "alice",
            "child",
        )
        foreign_key = connection.execute("PRAGMA foreign_key_list(tasks)").fetchone()
        assert (foreign_key["table"], foreign_key["to"]) == ("notes_v2", "id_v2")
        with pytest.raises(sqlite3.IntegrityError):
            await apply(batch)

    try:
        asyncio.run(run())
    finally:
        connection.close()


def test_d1_column_changes_reproduce_managed_artifact_and_roll_back():
    evidence = (
        Path(__file__).resolve().parents[3]
        / "docs/helix/04-build/evidence/d1-managed-column-changes-20261111"
    )
    previous = (evidence / "source.umf.json").read_bytes()
    successor = (evidence / "successor.umf.json").read_bytes()
    approvals = json.loads((evidence / "column-changes.json").read_bytes())
    migration = prepare_d1_migration(
        previous, successor, policy="worker-owner/1", column_changes=approvals
    )
    assert migration == (evidence / "migration.json").read_bytes()

    initial = (evidence / "initial.json").read_bytes()
    connection = sqlite3.connect(":memory:")
    connection.row_factory = sqlite3.Row
    connection.execute("PRAGMA foreign_keys = ON")

    async def batch(statements):
        with connection:
            connection.execute("BEGIN IMMEDIATE")
            return [[dict(row) for row in connection.execute(sql)] for sql in statements]

    async def run():
        old = await install_prepared_d1(
            initial, expected_sha256=hashlib.sha256(initial).hexdigest(), batch=batch
        )
        with connection:
            connection.execute(
                "INSERT INTO notes VALUES ('a', 'alice', 1, -12345, 'invalid')"
            )
        arguments = {
            "expected_sha256": hashlib.sha256(migration).hexdigest(),
            "expected_head": old,
            "batch": batch,
        }
        with pytest.raises(sqlite3.IntegrityError):
            await apply_prepared_d1_migration(migration, **arguments)
        assert tuple(connection.execute("SELECT rowid, * FROM notes").fetchone()) == (
            1, "a", "alice", 1, -12345, "invalid"
        )
        with connection:
            connection.execute("UPDATE notes SET payload = '-0.01'")
        await apply_prepared_d1_migration(migration, **arguments)
        row = connection.execute("SELECT rowid, amount, payload, label FROM notes").fetchone()
        assert tuple(row) == (1, "-123.45", -1, "retained's é")

    try:
        asyncio.run(run())
    finally:
        connection.close()
