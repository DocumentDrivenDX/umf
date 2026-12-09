# SPDX-License-Identifier: MIT OR Apache-2.0
"""Build-time D1 person-write companion for an admitted UMF read target."""

from __future__ import annotations

import argparse
import hashlib
import json
from collections.abc import Mapping, Sequence
from pathlib import Path

from .d1 import _bytes, _literal, _quote, _require, _Table, _table, prepare_d1_read
from .d1_commands import declared_updates
from .d1_migrations import _assert_head

_LEDGER = "umf_d1_write_receipts"
_RECEIPT = f'"{_LEDGER}"'
_DDL = (
    f"CREATE TABLE {_RECEIPT} ("
    '"actor" TEXT NOT NULL, "operation" TEXT NOT NULL, "key" TEXT NOT NULL, '
    '"route" TEXT NOT NULL, "digest" TEXT NOT NULL, "affected" INTEGER NOT NULL CHECK ("affected" IN (0, 1)), '
    'PRIMARY KEY ("actor", "operation", "key")) STRICT'
)
_MATCH = '"actor" = ? AND "operation" = ? AND "key" = ?'


def _record_sql(
    table: _Table, guard: str, tables: Mapping[str, _Table]
) -> dict[str, object]:
    key, owner = table.key, table.owner
    _require(key != owner, "D1 writes require a separate owner and key")
    writable = sorted(field for field in table.columns if field not in {key, owner})
    _require(bool(writable), "D1 writes require a non-key writable field")
    mutable = ", ".join(f"{_quote(table.columns[field])} = ?" for field in writable)
    columns = ", ".join(
        _quote(table.columns[field]) for field in [key, owner, *writable]
    )
    name = _quote(table.name)
    key_column, owner_column = _quote(table.columns[key]), _quote(table.columns[owner])
    match_row = f"{key_column} = ? AND {owner_column} = ?"
    predicate = (
        f"EXISTS ({guard}) AND NOT EXISTS (SELECT 1 FROM {_RECEIPT} WHERE {_MATCH})"
    )
    reference = ""
    for fk in table.foreign_keys:
        _require(
            fk["fields"][0]["element"] == key,
            "D1 writes require immutable foreign keys",
        )
        target = tables[fk["target"]["record"]["element"]]
        reference += (
            f" AND EXISTS (SELECT 1 FROM {_quote(target.name)} AS t "
            f"WHERE {target.column('t', target.key)} = input.{key_column} "
            f"AND {target.column('t', target.owner)} = input.{owner_column})"
        )
    return {
        "key": key,
        "fields": {field: table.codecs[field] for field in writable},
        "insert": (
            f"WITH input ({columns}) AS (VALUES ({', '.join('?' for _ in [key, owner, *writable])})) "
            f"INSERT INTO {name} ({columns}) SELECT * FROM input "
            f"WHERE {predicate}{reference} ON CONFLICT ({key_column}) DO NOTHING"
        ),
        "update": f"UPDATE {name} SET {mutable} WHERE {match_row} AND {predicate}",
        "delete": f"DELETE FROM {name} WHERE {match_row} AND {predicate}",
    }


def _declared_update_sql(
    table: _Table, guard: str, command: str, field: str
) -> dict[str, object]:
    name = _quote(table.name)
    key, owner = (
        _quote(table.columns[identity]) for identity in (table.key, table.owner)
    )
    return {
        "key": table.key,
        "fields": {field: table.codecs[field]},
        "command": command,
        "update": (
            f"UPDATE {name} SET {_quote(table.columns[field])} = ? "
            f"WHERE {key} = ? AND {owner} = ? AND EXISTS ({guard}) "
            f"AND NOT EXISTS (SELECT 1 FROM {_RECEIPT} WHERE {_MATCH})"
        ),
    }


def prepare_d1_writes(
    source_bytes: bytes,
    prepared_read: bytes,
    *,
    policy: str,
    writable_fields: Mapping[str, Sequence[str]],
) -> bytes:
    """Issue fixed statements for explicitly authorized person writes."""
    expected = prepare_d1_read(source_bytes, policy=policy)
    _require(
        expected == prepared_read, "D1 read artifact must match the original UMF source"
    )
    read = json.loads(expected)
    document = json.loads(source_bytes)["modules"][0]
    elements = {item["id"]: item for item in document["elements"]}
    tables = dict(
        _table(table, elements, document["id"])
        for table in document["extensions"]["umf.tables"]["tables"]
    )
    physical = document["extensions"]["umf.tables"]
    updates = declared_updates(
        physical["commands"],
        dict(
            zip(
                (table["id"] for table in physical["tables"]),
                tables.items(),
                strict=True,
            )
        ),
        document["id"],
    )
    _require(
        bool(writable_fields) and set(writable_fields) <= set(tables),
        "explicit D1 write routes required",
    )
    for record, fields in writable_fields.items():
        table = tables[record]
        expected_fields = (
            {updates[record][1]}
            if record in updates
            else set(table.columns) - {table.key, table.owner}
        )
        _require(
            bool(expected_fields)
            and len(fields) == len(expected_fields)
            and set(fields) == expected_fields,
            "D1 write fields must match the explicitly authorized shape",
        )
    _require(
        all(table.name.lower() not in {_LEDGER, "input"} for table in tables.values()),
        "reserved D1 write SQL name",
    )
    _require(
        all(len(table.columns) <= 95 for table in tables.values()),
        "D1 write parameter limit",
    )
    guard = (
        f'SELECT "head" FROM ({read["guard"]}) WHERE EXISTS ('
        f"SELECT 1 FROM sqlite_schema WHERE name = '{_LEDGER}' AND type = 'table' AND sql = {_literal(_DDL)}) "
        f"AND NOT EXISTS (SELECT 1 FROM sqlite_schema WHERE tbl_name = '{_LEDGER}' "
        "AND type IN ('index', 'trigger') AND sql IS NOT NULL)"
    )
    statements = {
        record: (
            _declared_update_sql(tables[record], guard, *updates[record])
            if record in updates
            else _record_sql(tables[record], guard, tables)
        )
        for record in writable_fields
    }
    artifact = {
        "version": "umf.d1-write/1",
        "readSha256": hashlib.sha256(prepared_read).hexdigest(),
        "head": read["head"],
        "install": [
            _assert_head(read["guard"], read["head"]),
            _DDL.replace("CREATE TABLE ", "CREATE TABLE IF NOT EXISTS ", 1),
            _assert_head(guard, read["head"]),
        ],
        "guard": guard,
        "record": (
            f'INSERT INTO {_RECEIPT} ("actor", "operation", "key", "route", "digest", "affected") '
            f"SELECT ?, ?, ?, ?, ?, changes() WHERE EXISTS ({guard}) "
            'ON CONFLICT ("actor", "operation", "key") DO NOTHING'
        ),
        "observe": f'SELECT "route", "digest", "affected" FROM {_RECEIPT} WHERE {_MATCH}',
        "tables": statements,
    }
    sqls = [guard, artifact["record"], artifact["observe"], *artifact["install"]]
    sqls.extend(
        row[kind]
        for row in statements.values()
        for kind in ("insert", "update", "delete")
        if kind in row
    )
    _require(
        all(len(sql.encode()) <= 100_000 for sql in sqls),
        "D1 write SQL exceeds statement limit",
    )
    payload = _bytes(artifact)
    _require(len(payload) <= 512 * 1024, "D1 write artifact exceeds deployment bound")
    return payload


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("prepared_read", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--writable-fields", type=Path, required=True)
    parser.add_argument("--policy", required=True, choices=["worker-owner/1"])
    args = parser.parse_args()
    args.output.write_bytes(
        prepare_d1_writes(
            args.source.read_bytes(),
            args.prepared_read.read_bytes(),
            policy=args.policy,
            writable_fields=json.loads(args.writable_fields.read_bytes()),
        )
    )


if __name__ == "__main__":
    main()
