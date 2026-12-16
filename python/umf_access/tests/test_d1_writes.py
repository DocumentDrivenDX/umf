# SPDX-License-Identifier: MIT OR Apache-2.0
"""The D1 person-write companion: owner scope, receipts and declared updates."""

import json

import pytest
from d1_database import BatchError
from d1_sources import POLICY, SOURCE, declare_payload_update, edited, install
from umf_access.build.d1 import prepare_d1_read
from umf_access.build.d1_writes import prepare_d1_writes

_WRITABLE = {"Note": ["amount", "enabled", "payload"], "Task": ["taskValue"]}


def _installed(database, source=SOURCE, writable=_WRITABLE):
    read = prepare_d1_read(source, policy=POLICY)
    artifact = json.loads(
        prepare_d1_writes(source, read, policy=POLICY, writable_fields=writable)
    )
    install(database, read)
    database.run(*artifact["install"])
    return artifact


def _invoke(database, artifact, record, kind, values, key, actor="one"):
    """Run the batch a host sends: guard, mutation, receipt, observation."""
    identity = (actor, "operation", key)
    rows = database.run(
        artifact["guard"],
        (artifact["tables"][record][kind], (*values, *identity)),
        (artifact["record"], (*identity, "route", "digest")),
        (artifact["observe"], identity),
    )
    assert rows[0] == [{"head": artifact["head"]}]
    return rows[-1][0]["affected"]


def test_owner_scoped_writes_apply_once_per_invocation_key(d1_database):
    artifact = _installed(d1_database)
    database, note = d1_database, "SELECT owner, amount, payload FROM notes"
    values = ("a", "one", 12345, 1, "first")
    assert _invoke(database, artifact, "Note", "insert", values, "k1") == 1
    changed = (-1, 0, "second", "a")
    other = _invoke(
        database, artifact, "Note", "update", (*changed, "two"), "k2", "two"
    )
    assert other == 0
    assert _invoke(database, artifact, "Note", "update", (*changed, "one"), "k3") == 1
    # Replaying a key returns its receipt and changes nothing.
    replay = (7, 0, "replayed", "a", "one")
    assert _invoke(database, artifact, "Note", "update", replay, "k3") == 1
    assert database.run(note) == [[{"owner": "one", "amount": -1, "payload": "second"}]]
    # Another person's note is not a visible foreign-key target.
    task = ("a", "two", "theirs")
    assert _invoke(database, artifact, "Task", "insert", task, "k4", "two") == 0
    task = ("a", "one", "mine")
    assert _invoke(database, artifact, "Task", "insert", task, "k5") == 1
    with pytest.raises(BatchError):
        _invoke(database, artifact, "Note", "delete", ("a", "one"), "k6")
    assert _invoke(database, artifact, "Task", "delete", ("a", "one"), "k7") == 1
    assert _invoke(database, artifact, "Note", "delete", ("a", "one"), "k8") == 1
    assert database.run(note) == [[]]


def test_no_write_or_receipt_survives_schema_drift(d1_database):
    artifact = _installed(d1_database)
    d1_database.run("CREATE INDEX extra ON notes(owner)")
    identity = ("one", "operation", "k")
    rows = d1_database.run(
        artifact["guard"],
        (
            artifact["tables"]["Note"]["insert"],
            ("a", "one", 1, 1, "x", *identity),
        ),
        (artifact["record"], (*identity, "route", "digest")),
        (artifact["observe"], identity),
        "SELECT id FROM notes",
    )
    assert rows == [[], [], [], [], []]
    with pytest.raises(BatchError):
        d1_database.run(*artifact["install"])


def test_declared_update_exposes_only_its_field(d1_database):
    source = edited(declare_payload_update)
    artifact = _installed(d1_database, source, {"Note": ["payload"]})
    route = artifact["tables"]["Note"]
    assert set(route) == {"key", "fields", "command", "update"}
    assert route["command"] == "update_note_payload"
    assert route["fields"] == {"payload": "string"}
    d1_database.run("INSERT INTO notes VALUES ('a', 'one', 1, 5, 'before')")
    values = ("é's value", "a", "one")
    assert _invoke(d1_database, artifact, "Note", "update", values, "k") == 1
    assert d1_database.run("SELECT amount, payload FROM notes") == [
        [{"amount": 5, "payload": "é's value"}]
    ]


def test_declared_update_is_owner_scoped(d1_database):
    source = edited(declare_payload_update)
    artifact = _installed(d1_database, source, {"Note": ["payload"]})
    d1_database.run(
        "INSERT INTO notes VALUES ('a', 'one', 1, 5, 'mine'), ('b', 'two', 1, 5, 'theirs')"
    )
    values = ("taken", "a", "two")
    assert _invoke(d1_database, artifact, "Note", "update", values, "k", "two") == 0
    assert d1_database.run("SELECT payload FROM notes ORDER BY id") == [
        [{"payload": "mine"}, {"payload": "theirs"}]
    ]


def test_declared_update_replay_changes_nothing(d1_database):
    source = edited(declare_payload_update)
    artifact = _installed(d1_database, source, {"Note": ["payload"]})
    d1_database.run("INSERT INTO notes VALUES ('a', 'one', 1, 5, 'before')")
    for payload in ("first", "replayed"):
        values = (payload, "a", "one")
        assert _invoke(d1_database, artifact, "Note", "update", values, "k") == 1
    assert d1_database.run("SELECT payload FROM notes") == [[{"payload": "first"}]]
    # The receipt belongs to one person and key, so a new key applies.
    values = ("second", "a", "one")
    assert _invoke(d1_database, artifact, "Note", "update", values, "k2") == 1
    assert d1_database.run("SELECT payload FROM notes") == [[{"payload": "second"}]]


def test_unauthorized_write_shapes_are_refused():
    read = prepare_d1_read(SOURCE, policy=POLICY)
    for writable in ({}, {"Other": ["x"]}):
        with pytest.raises(ValueError, match="explicit D1 write routes"):
            prepare_d1_writes(SOURCE, read, policy=POLICY, writable_fields=writable)
    for fields in (["payload"], ["amount", "enabled", "owner"]):
        with pytest.raises(ValueError, match="explicitly authorized shape"):
            prepare_d1_writes(
                SOURCE, read, policy=POLICY, writable_fields={"Note": fields}
            )
    with pytest.raises(ValueError, match="match the original UMF source"):
        prepare_d1_writes(SOURCE, read + b" ", policy=POLICY, writable_fields=_WRITABLE)

    declared = edited(declare_payload_update)
    with pytest.raises(ValueError, match="explicitly authorized shape"):
        prepare_d1_writes(
            declared,
            prepare_d1_read(declared, policy=POLICY),
            policy=POLICY,
            writable_fields={"Note": ["payload", "enabled"]},
        )

    def two_rows(module, _tables):
        module["extensions"]["umf.tables"]["commands"][0]["body"]["maxRows"] = 2

    with pytest.raises(ValueError, match="unsupported declared D1 update"):
        prepare_d1_read(edited(two_rows, declared), policy=POLICY)
