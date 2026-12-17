# SPDX-License-Identifier: MIT OR Apache-2.0
"""D1 forward migrations keep rows, refuse unknown objects and roll back whole."""

import json

import pytest
from d1_database import BatchError
from d1_sources import POLICY, SOURCE, digest, edited, inspect, install, migrate
from umf_access.build.d1 import prepare_d1_read
from umf_access.build.d1_migrations import prepare_d1_migration
from umf_access.build.d1_writes import prepare_d1_writes
from umf_access.d1 import D1InstallationError

_WRITABLE = {"Note": ["amount", "enabled", "payload"]}
_COLUMN_CHANGES = {
    "add": {"Note.label": "retained's é"},
    "drop": ["Note.enabled"],
    "convert": ["Note.payload", "Note.amount"],
}
_DECIMAL = {"precision": 8, "scale": 2}


def _add_queue(module, tables):
    names = {
        "taskId": "queueId",
        "taskOwner": "queueOwner",
        "taskValue": "queueValue",
        "Task": "Queue",
        "tasks": "queue",
    }

    def copy(value):
        if isinstance(value, dict):
            return {key: copy(item) for key, item in value.items()}
        if isinstance(value, list):
            return [copy(item) for item in value]
        return names.get(value, value)

    module["elements"].extend(
        [copy(item) for item in module["elements"] if item["id"] in names]
    )
    tables.append({**copy(tables[-1]), "foreignKeys": []})
    views = module["extensions"]["umf.access"]["views"]
    views.append(copy(views[-1]))


def _rename(_module, tables):
    tables[0]["name"] = "notes_v2"
    for column in tables[0]["columns"]:
        if column["name"] in {"id", "payload"}:
            column["name"] += "_v2"


def _change_columns(module, tables):
    """Drop enabled, add label, and swap the types of amount and payload."""
    fields = {item["id"]: item for item in module["elements"]}
    amount, payload = fields["amount"], fields["payload"]
    del amount["facets"]
    amount["scalarType"] = "string"
    payload.update(scalarType="decimal", facets=_DECIMAL)
    module["elements"].remove(fields["enabled"])
    module["elements"].append({**amount, "id": "label"})

    def replace(items, changed):
        kept = [item for item in items if item != changed("enabled")]
        items[:] = [*kept, changed("label")]

    replace(fields["Note"]["members"], lambda f: {"module": "demo", "element": f})
    view = next(
        view
        for view in module["extensions"]["umf.access"]["views"]
        if view["record"]["element"] == "Note"
    )
    shape = dict(view["fields"][0])
    replace(
        view["fields"], lambda f: {**shape, "field": {"module": "demo", "element": f}}
    )
    types = {"amount": {"kind": "text"}, "payload": {"kind": "numeric", **_DECIMAL}}
    columns = [c for c in tables[0]["columns"] if c["name"] != "enabled"]
    for column in columns:
        column["nativeType"] = types.get(column["name"], column["nativeType"])
    label = {"module": "demo", "element": "label"}
    columns.append({"field": label, "name": "label", "nativeType": {"kind": "text"}})
    tables[0]["columns"] = columns


# Each case: source edit, column approvals, and the note after the migration.
_CASES = {
    "add-table": (
        _add_queue,
        None,
        "SELECT rowid AS row, id, owner, enabled, amount, payload FROM notes",
        {"enabled": 1, "amount": -12345, "payload": "-0.01"},
    ),
    "rename": (
        _rename,
        None,
        "SELECT rowid AS row, id_v2 AS id, owner, enabled, amount, "
        "payload_v2 AS payload FROM notes_v2",
        {"enabled": 1, "amount": -12345, "payload": "-0.01"},
    ),
    "change-columns": (
        _change_columns,
        _COLUMN_CHANGES,
        "SELECT rowid AS row, * FROM notes",
        {"amount": "-123.45", "payload": -1, "label": "retained's é"},
    ),
}


class _Installed:
    """A database at the previous source with one note, one task and one receipt."""

    def __init__(self, database, case):
        edit, changes, self.select, self.note = _CASES[case]
        self.database = database
        self.successor_source = edited(edit)
        self.previous = prepare_d1_read(SOURCE, policy=POLICY)
        self.successor = prepare_d1_read(self.successor_source, policy=POLICY)
        self.migration = prepare_d1_migration(
            SOURCE, self.successor_source, policy=POLICY, column_changes=changes
        )
        writes = json.loads(
            prepare_d1_writes(
                SOURCE, self.previous, policy=POLICY, writable_fields=_WRITABLE
            )
        )
        self.observe = (writes["observe"], ("one", "note", "k"))
        self.head = install(database, self.previous)
        database.run(*writes["install"])
        database.run(
            "INSERT INTO notes (rowid, id, owner, enabled, amount, payload) "
            "VALUES (7, 'a', 'one', 1, -12345, '-0.01')",
            "INSERT INTO tasks VALUES ('a', 'one', 'child')",
            (writes["record"], ("one", "note", "k", "route", "digest")),
        )
        self.before = self.contents()

    def contents(self):
        return self.database.run(
            "SELECT type, name, sql FROM sqlite_schema ORDER BY name",
            "SELECT * FROM tasks",
            self.observe,
            "SELECT * FROM umf_d1_history",
        )

    def assert_unchanged(self):
        assert self.contents() == self.before
        assert self.database.run("SELECT rowid AS row, * FROM notes") == [
            [
                {
                    "row": 7,
                    "id": "a",
                    "owner": "one",
                    "enabled": 1,
                    "amount": -12345,
                    "payload": "-0.01",
                }
            ]
        ]


@pytest.fixture(params=_CASES)
def installed(request, d1_database):
    return _Installed(d1_database, request.param)


def test_migration_applies_with_d1_internal_tables_present(installed):
    database = installed.database
    internal = "SELECT name FROM sqlite_schema WHERE substr(name, 1, 4) = '_cf_'"
    assert {"name": "_cf_METADATA"} in database.run(internal)[0]

    async def reply_lost(statements):
        await database.batch(statements)
        raise TimeoutError("response lost after commit")

    with pytest.raises(TimeoutError):
        migrate(database, installed.migration, installed.head, reply_lost)
    successor = json.loads(installed.successor)["head"]
    assert inspect(database, installed.successor) == successor
    expected = {"row": 7, "id": "a", "owner": "one", **installed.note}
    tasks, receipts = installed.before[1:3]
    assert database.run(
        installed.select,
        "SELECT * FROM tasks",
        installed.observe,
        "PRAGMA foreign_key_check",
    ) == [[expected], tasks, receipts, []]
    with pytest.raises(BatchError):
        migrate(database, installed.migration, installed.head)
    assert inspect(database, installed.successor) == successor

    # The receipt table stays usable by the successor's own write artifact.
    fields = sorted(set(installed.note))
    writes = json.loads(
        prepare_d1_writes(
            installed.successor_source,
            installed.successor,
            policy=POLICY,
            writable_fields={"Note": fields},
        )
    )
    database.run(*writes["install"])
    assert database.run(writes["guard"]) == [[{"head": successor}]]


def test_failed_migration_leaves_the_database_unchanged(installed):
    async def drifted_before_the_final_guard(statements):
        return await installed.database.batch(
            (
                *statements[:-2],
                "CREATE INDEX extra ON tasks(task_owner)",
                *statements[-2:],
            )
        )

    with pytest.raises(BatchError):
        migrate(
            installed.database,
            installed.migration,
            installed.head,
            drifted_before_the_final_guard,
        )
    installed.assert_unchanged()


@pytest.mark.parametrize("installed", ["rename", "change-columns"], indirect=True)
@pytest.mark.parametrize(
    ("create", "drop"),
    [
        ("CREATE VIEW outsider AS SELECT payload FROM notes", "DROP VIEW outsider"),
        ("CREATE TABLE outsider (id TEXT)", "DROP TABLE outsider"),
        # Only the exact reserved prefix marks a D1 table.
        ("CREATE TABLE _cfx (id TEXT)", "DROP TABLE _cfx"),
        ("CREATE TABLE xcf_x (id TEXT)", "DROP TABLE xcf_x"),
        ("CREATE INDEX outsider ON notes(owner)", "DROP INDEX outsider"),
        (
            "CREATE TRIGGER outsider AFTER INSERT ON tasks BEGIN SELECT 1; END",
            "DROP TRIGGER outsider",
        ),
    ],
)
def test_untracked_objects_stop_a_rewrite(installed, create, drop):
    installed.database.run(create)
    with pytest.raises(BatchError):
        migrate(installed.database, installed.migration, installed.head)
    installed.database.run(drop)
    installed.assert_unchanged()
    migrate(installed.database, installed.migration, installed.head)


@pytest.mark.parametrize("installed", ["rename"], indirect=True)
@pytest.mark.parametrize(
    "create",
    [
        "CREATE TRIGGER outsider AFTER INSERT ON _cf_KV BEGIN DELETE FROM notes; END",
        "CREATE VIEW _cf_outsider AS SELECT payload FROM notes",
        "CREATE TABLE _CF_outsider (id TEXT)",
    ],
)
def test_reserved_prefix_admits_only_d1_tables_and_indexes(installed, create):
    if installed.database.local_d1:
        pytest.skip("D1 refuses to create this object")
    installed.database.run("CREATE INDEX internal ON _cf_KV(value)", create)
    with pytest.raises(BatchError):
        migrate(installed.database, installed.migration, installed.head)
    installed.database.run(f"DROP {' '.join(create.split()[1:3])}")
    migrate(installed.database, installed.migration, installed.head)


def test_planner_statistics_do_not_stop_a_migration(installed):
    database = installed.database
    database.run("ANALYZE")
    [tables] = database.run(
        "SELECT name FROM sqlite_schema WHERE substr(name, 1, 11) = 'sqlite_stat'"
    )
    assert {"name": "sqlite_stat1"} in tables
    migrate(database, installed.migration, installed.head)
    expected = {"row": 7, "id": "a", "owner": "one", **installed.note}
    assert database.run(installed.select) == [[expected]]


@pytest.mark.parametrize("installed", ["change-columns"], indirect=True)
@pytest.mark.parametrize(
    "damage",
    [
        "UPDATE notes SET label = 'other'",
        "DELETE FROM tasks",
        "INSERT INTO notes SELECT 'b', owner, amount, payload, label FROM notes",
    ],
)
def test_rebuild_compares_every_copied_row(installed, damage):
    async def damaged_copy(statements):
        first_drop = next(
            index for index, sql in enumerate(statements) if sql.startswith("DROP")
        )
        # The comparison is the statement before the staged tables are dropped.
        return await installed.database.batch(
            (*statements[: first_drop - 1], damage, *statements[first_drop - 1 :])
        )

    with pytest.raises(BatchError):
        migrate(installed.database, installed.migration, installed.head, damaged_copy)
    installed.assert_unchanged()


@pytest.mark.parametrize("installed", ["add-table"], indirect=True)
def test_migration_requires_its_digest_and_predecessor(installed):
    database = installed.database
    with pytest.raises(D1InstallationError, match="predecessor"):
        migrate(database, installed.migration, "0" * 64)
    with pytest.raises(D1InstallationError, match="unsupported"):
        migrate(database, installed.previous, installed.head)
    installed.assert_unchanged()


@pytest.mark.parametrize("installed", ["change-columns"], indirect=True)
@pytest.mark.parametrize("payload", ["invalid", "1", "1.234", "-0.00", "01.00"])
def test_inexact_conversion_rolls_back(installed, payload):
    database = installed.database
    database.run(("UPDATE notes SET payload = ?", (payload,)))
    with pytest.raises(BatchError):
        migrate(database, installed.migration, installed.head)
    assert inspect(database, installed.previous) == installed.head
    assert database.run("SELECT payload FROM notes") == [[{"payload": payload}]]


def test_unapproved_or_unsupported_changes_are_refused():
    def prepare(edit, changes=None):
        prepare_d1_migration(
            SOURCE, edited(edit), policy=POLICY, column_changes=changes
        )

    def drop_table(module, tables):
        _rename(module, tables)
        tables[0]["name"] = "tasks_v2"
        tables[1]["name"] = "notes"

    with pytest.raises(ValueError, match="collides with an existing table"):
        prepare(drop_table)
    with pytest.raises(ValueError, match="preserve existing source declarations"):
        prepare(_change_columns)
    with pytest.raises(ValueError, match="requires a table addition or"):
        prepare(lambda _module, _tables: None)
    for kind, empty in (("add", {}), ("drop", []), ("convert", [])):
        with pytest.raises(ValueError, match="explicit backfill|unapproved"):
            prepare(_change_columns, {**_COLUMN_CHANGES, kind: empty})
    extra = {**_COLUMN_CHANGES, "drop": ["Note.enabled", "Note.owner"]}
    with pytest.raises(ValueError, match="approvals differ"):
        prepare(_change_columns, extra)


def test_digest_is_checked_before_any_statement_runs(d1_database):
    import asyncio

    from umf_access.d1 import apply_prepared_d1_migration

    migration = prepare_d1_migration(SOURCE, edited(_rename), policy=POLICY)

    async def never(_statements):
        raise AssertionError("statements ran")

    with pytest.raises(D1InstallationError, match="trusted digest"):
        asyncio.run(
            apply_prepared_d1_migration(
                migration + b" ",
                expected_sha256=digest(migration),
                expected_head="0" * 64,
                batch=never,
            )
        )
