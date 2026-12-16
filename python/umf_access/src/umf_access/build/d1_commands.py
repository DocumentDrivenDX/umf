# SPDX-License-Identifier: MIT OR Apache-2.0
"""Recognize declared owner-scoped single-field updates that D1 can issue."""

from collections.abc import Mapping
from typing import Any


def declared_updates(
    commands: list[Any], tables: Mapping[str, tuple[str, Any]], module: str
) -> dict[str, tuple[str, str]]:
    """Return each updated record's command and field, refusing any other command."""
    updates: dict[str, tuple[str, str]] = {}
    ids: set[str] = set()
    for command in commands:
        try:
            name = command["id"]
            body = command["body"]
            record, table = tables[body["table"]]
            field = body["values"][0]["field"]["element"]
            ref = lambda element: {"module": module, "element": element}
            param = lambda parameter: {"kind": "parameter", "parameter": parameter}
            expected = {
                "id": name,
                "version": "umf.table-operation/0.1",
                "consistency": "transaction",
                "replay": "caller-key-required",
                "parameters": [
                    {"id": name, "field": ref(name)} for name in (table.key, field)
                ],
                "body": {
                    "kind": "update",
                    "table": body["table"],
                    "maxRows": 1,
                    "where": {
                        "op": "eq",
                        "field": ref(table.key),
                        "value": param(table.key),
                    },
                    "values": [{"field": ref(field), "value": param(field)}],
                    "returning": [ref(table.key)],
                },
            }
            if (
                type(name) is not str
                or not name
                or name in ids
                or record in updates
                or command != expected
                or field in {table.key, table.owner}
                or table.codecs[field] != "string"
                or any(
                    f["element"] == field
                    for fk in table.foreign_keys
                    for f in fk["fields"]
                )
            ):
                raise ValueError
        except (ValueError, KeyError, TypeError, IndexError):
            raise ValueError("unsupported declared D1 update") from None
        updates[record] = (name, field)
        ids.add(name)
    return updates
