# SPDX-License-Identifier: MIT OR Apache-2.0
"""Build-time lowering for guarded D1 column migrations."""

from __future__ import annotations

import json
import re
from collections.abc import Mapping
from graphlib import CycleError, TopologicalSorter
from typing import Any

from .d1 import _bytes, _literal, _quote, _require, _table


def _inventory(source: bytes) -> tuple[dict[str, Any], dict[str, Any]]:
    document = json.loads(source)
    module = document["modules"][0]
    physical = module["extensions"]["umf.tables"]
    access = module["extensions"]["umf.access"]
    elements = {item["id"]: item for item in module["elements"]}
    tables = dict(_table(item, elements, module["id"]) for item in physical["tables"])
    module["elements"] = [
        {key: value for key, value in item.items() if key != "members"}
        for item in module["elements"]
        if item["kind"] == "record"
    ]
    physical["tables"] = [
        {key: value for key, value in item.items() if key != "columns"}
        for item in physical["tables"]
    ]
    access["views"] = [
        {key: value for key, value in item.items() if key != "fields"}
        for item in access["views"]
    ]
    return document, tables


def _constant(value: object, codec: str) -> str:
    if codec == "string" and type(value) is str and "\x00" not in value:
        return _literal(value)
    if codec == "boolean" and type(value) is bool:
        return str(int(value))
    if (
        codec == "decimal2"
        and type(value) is str
        and value != "-0.00"
        and re.fullmatch(r"-?(?:0|[1-9][0-9]{0,5})\.[0-9]{2}", value)
    ):
        return str(int(value.replace(".", "")))
    raise ValueError("D1 addition requires an exact backfill for its target carrier")


def _decimal_text(cents: str) -> str:
    return (
        f"(CASE WHEN {cents} < 0 THEN '-' ELSE '' END || "
        f"printf('%d.%02d', abs({cents}) / 100, abs({cents}) % 100))"
    )


def _convert(column: str, before: str, after: str) -> str:
    if (before, after) == ("boolean", "string"):
        return f"CAST({column} AS TEXT)"
    if (before, after) == ("decimal2", "string"):
        return _decimal_text(column)
    if (before, after) == ("string", "boolean"):
        return f"CASE WHEN {column} IN ('0', '1') THEN CAST({column} AS INTEGER) END"
    if (before, after) == ("string", "decimal2"):
        cents = f"CAST(replace({column}, '.', '') AS INTEGER)"
        return (
            f"CASE WHEN {cents} BETWEEN -99999999 AND 99999999 THEN "
            f"CASE WHEN {column} = {_decimal_text(cents)} THEN {cents} END END"
        )
    raise ValueError("unsupported exact D1 type conversion")


def _projection(
    record: str, old: Any, new: Any, approvals: Mapping[str, Any], used: set[str]
) -> str:
    before, after = set(old.columns), set(new.columns)
    _require(
        all(old.columns[field] == new.columns[field] for field in before & after),
        "D1 column changes preserve retained physical column names",
    )
    protected = {old.key, old.owner}
    protected.update(fk["fields"][0]["element"] for fk in old.foreign_keys)
    expressions = ["_rowid_"]
    for field in new.columns:
        name = f"{record}.{field}"
        if field not in before:
            _require(
                name in approvals["add"],
                "D1 column addition requires an explicit backfill",
            )
            expressions.append(_constant(approvals["add"][name], new.codecs[field]))
            used.add(name)
        elif old.codecs[field] != new.codecs[field]:
            _require(
                field not in protected and name in approvals["convert"],
                "D1 type change is protected or unapproved",
            )
            expressions.append(
                _convert(
                    _quote(old.columns[field]), old.codecs[field], new.codecs[field]
                )
            )
            used.add(name)
        else:
            expressions.append(_quote(old.columns[field]))
    for field in before - after:
        name = f"{record}.{field}"
        _require(
            field not in protected and name in approvals["drop"],
            "D1 column removal is protected or unapproved",
        )
        used.add(name)
    return ", ".join(expressions)


def _approved(changes: Mapping[str, Any]) -> set[str]:
    _require(
        isinstance(changes, Mapping)
        and set(changes) == {"add", "drop", "convert"}
        and type(changes["add"]) is dict,
        "D1 column changes require add, drop and convert approvals",
    )
    approved = set(changes["add"])
    for kind in ("drop", "convert"):
        items = changes[kind]
        _require(
            type(items) is list and all(type(item) is str for item in items),
            "invalid D1 field approvals",
        )
        _require(
            len(set(items)) == len(items) and not approved.intersection(items),
            "duplicate D1 field approvals",
        )
        approved.update(items)
    _require(bool(approved), "D1 column migration requires a change")
    return approved


def prepare_column_rebuild(
    previous: bytes,
    successor: bytes,
    successor_schema: list[str],
    approvals: Mapping[str, Any],
) -> tuple[list[str], list[str], list[str], list[str]]:
    """Rebuild a closed acyclic catalog with all retained values asserted."""
    old_source, old = _inventory(previous)
    new_source, new = _inventory(successor)
    _require(
        _bytes(old_source) == _bytes(new_source),
        "D1 column migrations preserve tables, policies and relationships",
    )
    approved = _approved(approvals)
    used: set[str] = set()
    projections = {
        record: _projection(record, old[record], table, approvals, used)
        for record, table in new.items()
    }
    _require(used == approved, "D1 field approvals differ from the source changes")
    names = [table.name for table in old.values()]
    temporary = {record: f"umf_d1_rebuild_{index}" for index, record in enumerate(old)}
    _require(
        not set(temporary.values()).intersection(name.lower() for name in names),
        "D1 rebuild staging name collides with the model",
    )
    dependencies = {
        record: tuple(fk["target"]["record"]["element"] for fk in table.foreign_keys)
        for record, table in old.items()
    }
    try:
        ordered = tuple(TopologicalSorter(dependencies).static_order())
    except CycleError as error:
        raise ValueError("D1 column migrations require acyclic foreign keys") from error
    statements = [
        f"ALTER TABLE {_quote(table.name)} RENAME TO {_quote(temporary[record])}"
        for record, table in old.items()
    ]
    statements.extend(successor_schema[:-2])
    checks = []
    for record in ordered:
        table, temp = _quote(new[record].name), _quote(temporary[record])
        columns = ", ".join(["_rowid_", *map(_quote, new[record].columns.values())])
        expected = f"SELECT {projections[record]} FROM {temp}"
        actual = f"SELECT {columns} FROM {table}"
        statements.append(f"INSERT INTO {table} ({columns}) {expected}")
        checks.extend(
            (
                f"NOT EXISTS ({expected} EXCEPT {actual})",
                f"NOT EXISTS ({actual} EXCEPT {expected})",
            )
        )
    drops = [f"DROP TABLE {_quote(temporary[record])}" for record in reversed(ordered)]
    return statements, checks, drops, names
