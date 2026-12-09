# SPDX-License-Identifier: MIT OR Apache-2.0
"""Native SQLite oracle for the prepared D1 target and compiler-free installer."""

import asyncio
import hashlib
import json
import sqlite3
from pathlib import Path

import pytest
from umf_access.build.d1 import prepare_d1_read
from umf_access.build.d1_writes import prepare_d1_writes
from umf_access.d1 import D1InstallationError, inspect_prepared_d1, install_prepared_d1

_SOURCE = (
    Path(__file__).resolve().parents[2]
    / "umf_access_generated_executor"
    / "tests"
    / "fixtures"
    / "generated_read_algebra_v8_genuine"
    / "root-positive"
    / "source.umf.json"
)


def test_d1_target_preserves_join_ownership_constraints_and_atomic_installation():
    source = _SOURCE.read_bytes()
    prepared = prepare_d1_read(source, policy="worker-owner/1")
    artifact = json.loads(prepared)
    digest = hashlib.sha256(prepared).hexdigest()
    assert artifact["sourceSha256"] == hashlib.sha256(source).hexdigest()
    connection = sqlite3.connect(":memory:")
    connection.row_factory = sqlite3.Row
    connection.execute("PRAGMA foreign_keys = ON")

    async def batch(statements):
        with connection:
            connection.execute("BEGIN IMMEDIATE")
            return [
                [dict(row) for row in connection.execute(statement).fetchall()]
                for statement in statements
            ]

    def install(body=prepared, run=batch):
        return asyncio.run(install_prepared_d1(body, expected_sha256=digest, batch=run))

    def inspect():
        return asyncio.run(
            inspect_prepared_d1(prepared, expected_sha256=digest, batch=batch)
        )

    async def faulty_batch(statements):
        return await batch(
            (*statements[:-1], "INSERT INTO umf_d1_history VALUES (NULL)")
        )

    with pytest.raises(D1InstallationError):
        install(prepared + b" ")
    with pytest.raises(sqlite3.IntegrityError):
        install(run=faulty_batch)
    assert not connection.execute("SELECT name FROM sqlite_schema").fetchall()
    assert install() == inspect() == artifact["head"]
    with pytest.raises(sqlite3.OperationalError):
        install()
    assert inspect() == artifact["head"]

    with connection:
        connection.executemany(
            "INSERT INTO notes (id, owner, enabled, amount, payload) VALUES (?, ?, ?, ?, ?)",
            [
                ("a", "one", 1, 99999999, "visible"),
                ("b", "two", 0, -99999999, "hidden"),
            ],
        )
        connection.executemany(
            "INSERT INTO tasks VALUES (?, ?, ?)",
            [("a", "one", "visible"), ("b", "one", "hidden target")],
        )
    with pytest.raises(sqlite3.IntegrityError), connection:
        connection.execute("INSERT INTO tasks VALUES ('missing', 'one', 'no parent')")
    with pytest.raises(sqlite3.IntegrityError), connection:
        connection.execute(
            "INSERT INTO notes VALUES ('c', 'one', 1, 100000000, 'overflow')"
        )
    sql = artifact["joins"]["TaskNote"]["page"]
    rows = connection.execute(sql, ("one", "one", None, None, 10)).fetchall()
    assert [(row["taskId"], row["target_amount"]) for row in rows] == [("a", 99999999)]
    assert not connection.execute(sql, ("one", "one", "a", "a", 10)).fetchall()
    assert not connection.execute(sql, ("two", "two", None, None, 10)).fetchall()
    connection.execute("CREATE INDEX extra ON notes(owner)")
    with pytest.raises(D1InstallationError):
        inspect()
    connection.close()


def test_d1_requires_explicit_policy_and_refuses_unmapped_meaning():
    source = _SOURCE.read_bytes()
    with pytest.raises(ValueError, match="explicit"):
        prepare_d1_read(source, policy="native-rls")
    data = json.loads(source)
    data["modules"][0]["elements"].append({"id": "unmapped", "kind": "extension"})
    with pytest.raises(ValueError, match="unmapped"):
        prepare_d1_read(json.dumps(data).encode(), policy="worker-owner/1")
    data["modules"][0]["elements"].pop()
    data["modules"][0]["extensions"]["umf.tables"]["tables"][0]["indexes"].append(
        {"id": "new"}
    )
    with pytest.raises(ValueError, match="table declaration"):
        prepare_d1_read(json.dumps(data).encode(), policy="worker-owner/1")


def test_declared_d1_update_exposes_only_the_authorized_field_and_operation():
    source = json.loads(_SOURCE.read_bytes())
    physical = source["modules"][0]["extensions"]["umf.tables"]
    key = {"module": "demo", "element": "id"}
    field = {"module": "demo", "element": "payload"}
    command = {
        "id": "update_note_payload",
        "version": "umf.table-operation/0.1",
        "consistency": "transaction",
        "replay": "caller-key-required",
        "parameters": [{"id": "id", "field": key}, {"id": "payload", "field": field}],
        "body": {
            "kind": "update",
            "table": "notes",
            "where": {
                "op": "eq",
                "field": key,
                "value": {"kind": "parameter", "parameter": "id"},
            },
            "values": [
                {"field": field, "value": {"kind": "parameter", "parameter": "payload"}}
            ],
            "returning": [key],
            "maxRows": 1,
        },
    }
    physical["commands"].append(command)
    exact = json.dumps(source).encode()
    read = prepare_d1_read(exact, policy="worker-owner/1")
    write = prepare_d1_writes(
        exact, read, policy="worker-owner/1", writable_fields={"Note": ["payload"]}
    )
    route = json.loads(write)["tables"]["Note"]
    assert set(route) == {"key", "fields", "command", "update"}
    assert route["command"] == command["id"] and route["fields"] == {
        "payload": "string"
    }
    with pytest.raises(ValueError, match="explicitly authorized shape"):
        prepare_d1_writes(
            exact,
            read,
            policy="worker-owner/1",
            writable_fields={"Note": ["payload", "enabled"]},
        )
    command["body"]["maxRows"] = 2
    with pytest.raises(ValueError, match="unsupported declared D1 update"):
        prepare_d1_read(json.dumps(source).encode(), policy="worker-owner/1")
