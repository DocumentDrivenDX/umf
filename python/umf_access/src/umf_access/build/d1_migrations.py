# SPDX-License-Identifier: MIT OR Apache-2.0
"""Issue compiler-free D1 migrations for additive tables and physical renames."""

from __future__ import annotations

import json
from collections.abc import Mapping
from typing import Any

from .d1 import _bytes, _literal, _quote, _require, _unique_object, prepare_d1_read
from .d1_column_migrations import prepare_column_rebuild


def _verify_source_changes(
    previous: bytes, successor: bytes
) -> tuple[list[str], list[str], list[str]]:
    old, new = json.loads(previous), json.loads(successor)
    old_module, new_module = old.pop("modules")[0], new.pop("modules")[0]
    _require(_bytes(old) == _bytes(new), "D1 migration changes the document envelope")
    for member in ("elements", "relationships"):
        _require_prefix(old_module.pop(member), new_module.pop(member))
    old_extensions, new_extensions = (
        old_module.pop("extensions"),
        new_module.pop("extensions"),
    )
    _require(
        _bytes(old_module) == _bytes(new_module), "D1 migration changes the module"
    )
    old_tables = old_extensions["umf.tables"].pop("tables")
    new_tables = new_extensions["umf.tables"].pop("tables")
    _require_prefix(
        old_extensions["umf.access"].pop("views"),
        new_extensions["umf.access"].pop("views"),
    )
    _require(
        _bytes(old_extensions) == _bytes(new_extensions),
        "D1 migration changes source extensions",
    )
    renames = _physical_renames(old_tables, new_tables)
    return (
        renames,
        [table["name"] for table in old_tables],
        [table["name"] for table in new_tables],
    )


def _physical_renames(old: list[Any], new: list[Any]) -> list[str]:
    _require(len(old) <= len(new), "D1 migrations must preserve existing tables")
    occupied = {table["name"].lower() for table in old}
    renames = []
    for previous, successor in zip(old, new[: len(old)], strict=True):
        old_name, new_name = previous["name"], successor["name"]
        old_columns, new_columns = previous["columns"], successor["columns"]
        normalized = {
            **successor,
            "name": old_name,
            "columns": [
                {**column, "name": before["name"]}
                for before, column in zip(old_columns, new_columns)
            ],
        }
        _require(
            len(old_columns) == len(new_columns)
            and _bytes(previous) == _bytes(normalized),
            "D1 migrations must preserve existing table declarations except physical names",
        )
        if old_name != new_name:
            _require(
                new_name.lower() not in occupied,
                "D1 rename destination collides with an existing table",
            )
            renames.append(
                f"ALTER TABLE {_quote(old_name)} RENAME TO {_quote(new_name)}"
            )
        renames.extend(_column_renames(new_name, old_columns, new_columns))
    return renames


def _column_renames(table: str, old: list[Any], new: list[Any]) -> list[str]:
    occupied = {column["name"].lower() for column in old}
    statements = []
    for previous, successor in zip(old, new, strict=True):
        before, after = previous["name"], successor["name"]
        if before != after:
            _require(
                after.lower() not in occupied,
                "D1 rename destination collides with an existing column",
            )
            statements.append(
                f"ALTER TABLE {_quote(table)} RENAME COLUMN {_quote(before)} TO {_quote(after)}"
            )
    return statements


def _closed_catalog_guard(guard: str, tables: list[str]) -> str:
    # SQLite can rewrite dependencies outside the selected UMF catalog.
    # Refuse untracked objects, while allowing the exact independent write
    # receipt table, SQLite autoindexes and D1's own tables. D1 adds internal
    # tables such as _cf_KV and _cf_METADATA without notice and refuses every
    # user object whose name starts with _cf_, so the prefix identifies them.
    # ANALYZE and PRAGMA optimize create sqlite_stat tables. SQLite reserves the
    # name and refuses indexes and triggers on them.
    from .d1_writes import _DDL as write_receipt_ddl

    names = ", ".join(map(_literal, [*tables, "umf_d1_history"]))
    return (
        f'SELECT "head" FROM ({guard}) WHERE NOT EXISTS ('
        f"SELECT 1 FROM sqlite_schema WHERE NOT ("
        f"(type = 'table' AND name IN ({names})) "
        "OR (type = 'index' AND sql IS NULL) "
        "OR (type IN ('table', 'index') AND substr(tbl_name, 1, 4) = '_cf_') "
        "OR (type = 'table' AND substr(name, 1, 11) = 'sqlite_stat') "
        f"OR (type = 'table' AND name = 'umf_d1_write_receipts' AND sql = {_literal(write_receipt_ddl)})))"
    )


def _require_prefix(previous: list[Any], successor: list[Any]) -> None:
    _require(
        _bytes(previous) == _bytes(successor[: len(previous)]),
        "D1 migrations must preserve existing source declarations in order",
    )


def _assert_head(guard: str, head: str) -> str:
    # The normal case conflicts with the one known row and changes nothing.
    # A failed guard attempts NULL, which violates the ledger's NOT NULL
    # constraint even when the ledger is empty.
    return (
        'INSERT INTO "umf_d1_history" ("head") '
        f"VALUES (CASE WHEN EXISTS ({guard}) THEN {_literal(head)} ELSE NULL END) "
        'ON CONFLICT ("head") DO NOTHING'
    )


def prepare_d1_migration(
    previous_source: bytes,
    successor_source: bytes,
    *,
    policy: str,
    column_changes: Mapping[str, Any] | None = None,
) -> bytes:
    """Issue fixed SQL for table additions, physical renames and approved column changes."""
    previous = json.loads(prepare_d1_read(previous_source, policy=policy))
    successor = json.loads(prepare_d1_read(successor_source, policy=policy))
    old_head, new_head = previous["head"], successor["head"]
    old_guard, new_guard = previous["guard"], successor["guard"]
    if column_changes is None:
        changes, old_names, new_names = _migration_changes(
            previous_source, successor_source, previous, successor
        )
        if old_names:
            old_guard = _closed_catalog_guard(old_guard, old_names)
            new_guard = _closed_catalog_guard(new_guard, new_names)
    else:
        rebuild, checks, drops, names = prepare_column_rebuild(
            previous_source, successor_source, successor["schema"], column_changes
        )
        old_guard = _closed_catalog_guard(old_guard, names)
        new_guard = _closed_catalog_guard(new_guard, names)
        proof = 'SELECT "head" FROM "umf_d1_history" WHERE ' + " AND ".join(checks)
        changes = [*rebuild, _assert_head(proof, old_head), *drops]
    statements = [
        _assert_head(old_guard, old_head),
        *changes,
        (
            f'UPDATE "umf_d1_history" SET "head" = {_literal(new_head)} '
            f'WHERE "head" = {_literal(old_head)}'
        ),
        _assert_head(new_guard, new_head),
    ]
    _require(
        all(
            len(sql.encode("utf-8")) <= 100_000
            for sql in (*statements, successor["guard"])
        ),
        "D1 migration exceeds statement limit",
    )
    artifact = _bytes(
        {
            "version": "umf.d1-migration/1",
            "policy": policy,
            "module": successor["module"],
            "previousSourceSha256": previous["sourceSha256"],
            "sourceSha256": successor["sourceSha256"],
            "previousHead": old_head,
            "head": new_head,
            "statements": statements,
            "guard": successor["guard"],
        }
    )
    _require(len(statements) <= 100, "D1 migration exceeds batch statement limit")
    _require(len(artifact) <= 256 * 1024, "D1 migration exceeds deployment bound")
    return artifact


def _migration_changes(
    previous_source: bytes,
    successor_source: bytes,
    previous: dict[str, Any],
    successor: dict[str, Any],
) -> tuple[list[str], list[str], list[str]]:
    renames, old_names, new_names = _verify_source_changes(
        previous_source, successor_source
    )
    old_schema, new_schema = previous["schema"], successor["schema"]
    if not renames:
        _require_prefix(old_schema[:-2], new_schema[:-2])
    _require(old_schema[-2] == new_schema[-2], "D1 migration changes the ledger")
    additions = new_schema[len(old_schema) - 2 : -2]
    _require(
        bool(additions or renames),
        "D1 migration requires a table addition or physical rename",
    )
    return [*renames, *additions], old_names if renames else [], new_names


def main() -> None:
    import argparse
    from pathlib import Path

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("previous", type=Path)
    parser.add_argument("successor", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--column-changes", type=Path)
    parser.add_argument("--policy", required=True, choices=["worker-owner/1"])
    args = parser.parse_args()
    args.output.write_bytes(
        prepare_d1_migration(
            args.previous.read_bytes(),
            args.successor.read_bytes(),
            policy=args.policy,
            column_changes=(
                json.loads(
                    args.column_changes.read_bytes(), object_pairs_hook=_unique_object
                )
                if args.column_changes
                else None
            ),
        )
    )


if __name__ == "__main__":
    main()
