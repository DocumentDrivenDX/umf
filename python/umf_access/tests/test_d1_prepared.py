# SPDX-License-Identifier: MIT OR Apache-2.0
import json
import sys
from pathlib import Path

import pytest
from d1_database import BatchError
from d1_sources import (
    POLICY,
    SOURCE,
    declare_payload_update,
    digest,
    edited,
    inspect,
    install,
)
from umf_access.build import d1, d1_migrations, d1_writes
from umf_access.build.d1 import prepare_d1_read
from umf_access.build.d1_migrations import prepare_d1_migration
from umf_access.build.d1_writes import prepare_d1_writes
from umf_access.d1 import D1InstallationError

_SCHEMAS = (
    Path(__file__).resolve().parents[3] / "docs/helix/02-design/contracts/schemas"
)
_WRITABLE = {"Note": ["amount", "enabled", "payload"], "Task": ["taskValue"]}


def test_artifact_bytes_are_stable():
    read = prepare_d1_read(SOURCE, policy=POLICY)
    write = prepare_d1_writes(SOURCE, read, policy=POLICY, writable_fields=_WRITABLE)
    assert (
        digest(read)
        == "6520ae82df1c61eee76f26080d963caef88ed3a216672ba2957ea9eb04bf6cc5"
    )
    assert (
        digest(write)
        == "27747e33b1e379cf108e7e464475f53f175886482d1c78b0823ff8f0f110bafe"
    )
    declared = edited(declare_payload_update)
    read = prepare_d1_read(declared, policy=POLICY)
    write = prepare_d1_writes(
        declared, read, policy=POLICY, writable_fields={"Note": ["payload"]}
    )
    assert (
        digest(read)
        == "5dccbd61293ce421ec9836fc8cadd09e95a519b2a1702853fa164e35b4ae3167"
    )
    assert (
        digest(write)
        == "8272adcc55df6e0ea70dd8a63fc5dc030a859f6c83ea1b378e4025e3ba3e0f3d"
    )


def test_artifacts_match_their_published_schemas():
    jsonschema = pytest.importorskip("jsonschema")
    declared = edited(declare_payload_update)
    read = prepare_d1_read(SOURCE, policy=POLICY)
    renamed = edited(lambda _, tables: tables[0].update(name="notes_v2"))
    artifacts = {
        "d1-read-1": [read],
        "d1-write-1": [
            prepare_d1_writes(SOURCE, read, policy=POLICY, writable_fields=_WRITABLE),
            prepare_d1_writes(
                declared,
                prepare_d1_read(declared, policy=POLICY),
                policy=POLICY,
                writable_fields={"Note": ["payload"]},
            ),
        ],
        "d1-migration-1": [prepare_d1_migration(SOURCE, renamed, policy=POLICY)],
    }
    for name, payloads in artifacts.items():
        schema = json.loads((_SCHEMAS / f"{name}.schema.json").read_bytes())
        jsonschema.Draft202012Validator.check_schema(schema)
        for payload in payloads:
            jsonschema.Draft202012Validator(schema).validate(json.loads(payload))


def test_install_is_atomic_and_proves_the_installed_schema(d1_database):
    prepared = prepare_d1_read(SOURCE, policy=POLICY)
    head = json.loads(prepared)["head"]

    async def fails_after_the_schema(statements):
        return await d1_database.batch(
            (*statements[:-1], "INSERT INTO umf_d1_history VALUES (NULL)")
        )

    class Faulty:
        batch = staticmethod(fails_after_the_schema)

    with pytest.raises(BatchError):
        install(Faulty, prepared)
    assert d1_database.run(
        "SELECT name FROM sqlite_schema WHERE substr(name, 1, 4) <> '_cf_'"
    ) == [[]]
    assert install(d1_database, prepared) == inspect(d1_database, prepared) == head
    with pytest.raises(BatchError):
        install(d1_database, prepared)
    assert inspect(d1_database, prepared) == head
    d1_database.run("CREATE INDEX extra ON notes(owner)")
    with pytest.raises(D1InstallationError):
        inspect(d1_database, prepared)


def test_reads_and_joins_show_only_the_owners_rows(d1_database):
    prepared = prepare_d1_read(SOURCE, policy=POLICY)
    artifact = json.loads(prepared)
    install(d1_database, prepared)
    d1_database.run(
        "INSERT INTO notes (id, owner, enabled, amount, payload) VALUES "
        "('a', 'one', 1, 99999999, 'visible'), ('b', 'two', 0, -99999999, 'hidden')",
        "INSERT INTO tasks VALUES ('a', 'one', 'visible'), ('b', 'one', 'hidden target')",
    )
    note = artifact["tables"]["Note"]
    [found, other, page] = d1_database.run(
        (note["get"], ("one", "a")),
        (note["get"], ("one", "b")),
        (note["page"], ("one", None, None, 10)),
    )
    assert found == page and found[0]["amount"] == 99999999 and other == []
    join = artifact["joins"]["TaskNote"]["page"]
    [rows, after, hidden] = d1_database.run(
        (join, ("one", "one", None, None, 10)),
        (join, ("one", "one", "a", "a", 10)),
        (join, ("two", "two", None, None, 10)),
    )
    assert [(row["taskId"], row["target_amount"]) for row in rows] == [("a", 99999999)]
    assert after == hidden == []


@pytest.mark.parametrize(
    "statement",
    [
        "INSERT INTO tasks VALUES ('missing', 'one', 'no parent')",
        "INSERT INTO notes VALUES ('c', 'one', 1, 100000000, 'amount overflow')",
        "INSERT INTO notes VALUES ('c', 'one', 2, 1, 'not a Boolean')",
        "INSERT INTO notes VALUES ('c', 'one', 1, 1, 'nul' || char(0))",
    ],
)
def test_installed_schema_enforces_the_declared_values(d1_database, statement):
    install(d1_database, prepare_d1_read(SOURCE, policy=POLICY))
    with pytest.raises(BatchError):
        d1_database.run(statement)


@pytest.mark.parametrize(
    ("edit", "message"),
    [
        (lambda m, t: m["elements"].append(dict(m["elements"][0], id="x")), "unmapped"),
        (lambda m, t: t[0]["indexes"].append({"id": "new"}), "table declaration"),
        (lambda m, t: t[0]["columns"][0].pop("name"), "source shape"),
        (lambda m, t: t[0]["columns"][0].update(default="x"), "column behavior"),
        (lambda m, t: t[0].update(name="sqlite_notes"), "reserved D1 table name"),
        (lambda m, t: t[0].update(name="umf_d1_notes"), "reserved D1 table name"),
        (lambda m, t: t[0].update(name="TASKS"), "reserved D1 table name"),
        (lambda m, t: t[0].update(name="_cf_notes"), "unsupported D1 identifier"),
        (lambda m, t: m["elements"][0].update(scalarType=7), "invalid UMF source"),
    ],
)
def test_source_meaning_that_d1_cannot_keep_is_refused(edit, message):
    with pytest.raises(ValueError, match=message):
        prepare_d1_read(edited(edit), policy=POLICY)


def test_policy_and_source_must_be_explicit_and_unambiguous():
    with pytest.raises(ValueError, match="explicit"):
        prepare_d1_read(SOURCE, policy="native-rls")
    with pytest.raises(ValueError, match="duplicate key"):
        prepare_d1_read(SOURCE.replace(b"{", b'{"id":"first",', 1), policy=POLICY)


def test_commands_write_the_same_artifacts(tmp_path, monkeypatch):
    def run(module, *arguments):
        monkeypatch.setattr(sys, "argv", ["umf-prepare", *map(str, arguments)])
        module.main()

    names = ("source", "next", "fields", "read", "write", "migration")
    source, successor, fields, read, write, migration = (tmp_path / n for n in names)
    renamed = edited(lambda _, tables: tables[0].update(name="notes_v2"))
    source.write_bytes(SOURCE)
    successor.write_bytes(renamed)
    fields.write_text(json.dumps(_WRITABLE))
    policy = ("--policy", POLICY)
    run(d1, source, read, *policy)
    run(d1_writes, source, read, write, "--writable-fields", fields, *policy)
    run(d1_migrations, source, successor, migration, *policy)
    expected = prepare_d1_read(SOURCE, policy=POLICY)
    assert read.read_bytes() == expected
    assert write.read_bytes() == prepare_d1_writes(
        SOURCE, expected, policy=POLICY, writable_fields=_WRITABLE
    )
    assert migration.read_bytes() == prepare_d1_migration(
        SOURCE, renamed, policy=POLICY
    )


def _where(field):
    return {
        "kind": "where",
        "expr": {
            "op": "eq",
            "left": {"op": "field", "field": {"module": "demo", "element": field}},
            "right": {"op": "literal", "value": {"string": "published"}},
        },
    }


def _where_in_select(module, tables):
    tables[0]["policy"]["person"]["select"] = _where("owner")


def _where_beside_owner(module, tables):
    owner = tables[0]["policy"]["person"]["select"]
    tables[0]["policy"]["person"]["select"] = {
        "kind": "any",
        "rules": [owner, _where("owner")],
    }


def _where_in_insert(module, tables):
    tables[0]["policy"]["person"]["insert"] = _where("owner")


def _member_in(module, tables):
    tables[0]["policy"]["person"]["select"] = {
        "kind": "memberIn",
        "membership": "members",
        "matches": [
            {
                "source": {"module": "demo", "element": "owner"},
                "target": {"module": "demo", "element": "owner"},
            }
        ],
    }


@pytest.mark.parametrize(
    "edit", [_where_in_select, _where_beside_owner, _where_in_insert, _member_in]
)
def test_a_where_or_membership_row_rule_is_refused_with_its_table(edit):
    with pytest.raises(ValueError, match="D1 ownership .* at table notes"):
        prepare_d1_read(edited(edit), policy=POLICY)
