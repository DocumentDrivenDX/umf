# SPDX-License-Identifier: MIT OR Apache-2.0
"""Build-time projection of a bounded UMF native table model to D1."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from umf import validate_document

from .d1_commands import declared_updates


def _require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def _quote(identifier: str) -> str:
    _require(
        type(identifier) is str
        and re.fullmatch(r"[A-Za-z][A-Za-z0-9_]*", identifier) is not None,
        "unsupported D1 identifier",
    )
    return '"' + identifier + '"'


def _literal(value: str) -> str:
    return "'" + value.replace("'", "''") + "'"


def _bytes(value: object) -> bytes:
    return (
        json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False) + "\n"
    ).encode()


def _ref(reference: dict[str, Any], module: str) -> str:
    element = reference["element"]
    _quote(element)
    _require(
        reference == {"module": module, "element": element},
        "unsupported field/record reference",
    )
    return element


@dataclass(frozen=True)
class _Table:
    name: str
    columns: dict[str, str]
    codecs: dict[str, str]
    definitions: list[str]
    key: str
    owner: str
    foreign_keys: list[dict[str, Any]]

    def column(self, alias: str, field: str) -> str:
        return f"{alias}.{_quote(self.columns[field])}"

    def projection(self, alias: str, prefix: str = "") -> str:
        return ", ".join(
            f"{self.column(alias, field)} AS {_quote(prefix + field)}"
            for field in self.columns
        )

    def order(self, alias: str) -> str:
        key = self.column(alias, self.key)
        return f"AND (? IS NULL OR {key} > ?) ORDER BY {key} LIMIT ?"

    def read(self) -> dict[str, object]:
        prefix = (
            f"SELECT {self.projection('r')} FROM {_quote(self.name)} AS r "
            f"WHERE {self.column('r', self.owner)} = ? "
        )
        return {
            "key": self.key,
            "fields": self.codecs,
            "get": prefix + f"AND {self.column('r', self.key)} = ?",
            "page": prefix + self.order("r"),
        }


def _codec(field: dict[str, Any], column: dict[str, Any]) -> tuple[str, str]:
    name = _quote(column["name"])
    _require(
        set(column) == {"field", "name", "nativeType"}, "unsupported column behavior"
    )
    _require(
        field["kind"] == "field"
        and field["cardinality"] == "one"
        and field["nullability"] == "required"
        and not field["extensions"]
        and set(field)
        <= {
            "id",
            "kind",
            "cardinality",
            "nullability",
            "extensions",
            "scalarType",
            "facets",
        },
        "unsupported field semantics",
    )
    native = column["nativeType"]
    scalar = field["scalarType"]
    facets = field.get("facets", {})
    if scalar == "string" and not facets and native == {"kind": "text"}:
        return (
            "string",
            f"{name} TEXT COLLATE BINARY NOT NULL CHECK (instr({name}, char(0)) = 0)",
        )
    if scalar == "boolean" and not facets and native == {"kind": "boolean"}:
        # SQLite STRICT INTEGER converts 1.0 and text '1'/'0' to 1/0 before CHECK.
        # An ANY column with a typeof() CHECK would refuse them, but changes the
        # installed DDL and so needs a table rebuild on every existing database.
        return "boolean", f"{name} INTEGER NOT NULL CHECK ({name} IN (0, 1))"
    if (
        scalar == "decimal"
        and facets == {"precision": 8, "scale": 2}
        and native == {"kind": "numeric", **facets}
    ):
        return (
            "decimal2",
            f"{name} INTEGER NOT NULL CHECK ({name} BETWEEN -99999999 AND 99999999)",
        )
    raise ValueError("unsupported native scalar mapping")


def _refuse_where_rules(table_id: str, policy: dict[str, Any]) -> None:
    for audience in ("person", "batch"):
        for command, rule in policy.get(audience, {}).items():
            pending = [(rule, f"policy/{audience}/{command}")]
            while pending:
                node, path = pending.pop()
                _require(
                    node.get("kind") != "where",
                    f"unsupported D1 row rule 'where' at table {table_id}, {path}",
                )
                pending.extend(
                    (child, f"{path}/rules/{i}")
                    for i, child in enumerate(node.get("rules", []))
                )
                if "rule" in node:
                    pending.append((node["rule"], f"{path}/rule"))


def _table(
    source: dict[str, Any],
    elements: dict[str, Any],
    module: str,
) -> tuple[str, _Table]:
    _require(
        set(source)
        == {
            "id",
            "name",
            "record",
            "columns",
            "policy",
            "foreignKeys",
            "indexes",
            "checks",
        }
        and source["indexes"] == []
        and source["checks"] == []
        and 1 <= len(source["columns"]) <= 100,
        "unsupported D1 table declaration",
    )
    record = _ref(source["record"], module)
    model = elements[record]
    _require(
        model["kind"] == "record"
        and not model["extensions"]
        and set(model) == {"id", "kind", "extensions", "keys", "members"}
        and len(model["keys"]) == 1,
        "D1 requires one unextended record key",
    )
    key = model["keys"][0]
    _require(
        set(key) == {"id", "name", "primary", "fields"}
        and key["id"] == "primary"
        and key["primary"] is True
        and len(key["fields"]) == 1,
        "D1 requires one single-column primary key",
    )
    key_field = _ref(key["fields"][0], module)
    columns, codecs, definitions = {}, {}, []
    for column in source["columns"]:
        field = _ref(column["field"], module)
        _require(
            field not in columns
            and not field.lower().startswith("target_")
            and field.lower() not in {name.lower() for name in columns},
            "ambiguous field alias",
        )
        codec, definition = _codec(elements[field], column)
        columns[field] = column["name"]
        codecs[field] = codec
        definitions.append(definition)
    members = [_ref(member, module) for member in model["members"]]
    _require(
        len(members) == len(columns) and set(members) == set(columns),
        "incomplete D1 column mapping",
    )
    _require(
        len({name.lower() for name in columns.values()}) == len(columns),
        "duplicate D1 column",
    )
    policy = source["policy"]
    _refuse_where_rules(source["id"], policy)
    owner_rule = policy["person"]["select"]
    owner = _ref(owner_rule["field"], module)
    operations = ("select", "insert", "update", "delete")
    _require(
        owner_rule == {"kind": "owner", "field": {"module": module, "element": owner}}
        and policy
        == {
            "mode": "native-rls",
            "person": dict.fromkeys(operations, owner_rule),
            "batch": {
                op: {"kind": "allow" if op == "select" else "deny"} for op in operations
            },
        }
        and codecs[key_field] == codecs[owner] == "string",
        "unsupported D1 ownership or key semantics",
    )
    definitions.append(f"PRIMARY KEY ({_quote(columns[key_field])})")
    return record, _Table(
        source["name"],
        columns,
        codecs,
        definitions,
        key_field,
        owner,
        source["foreignKeys"],
    )


def _joins(
    tables: dict[str, _Table], relationships: list[dict[str, Any]], module: str
) -> dict[str, Any]:
    by_id = {rel["id"]: rel for rel in relationships}
    joins = {}
    for record, root in tables.items():
        for fk in root.foreign_keys:
            target_id = _ref(fk["target"]["record"], module)
            target = tables[target_id]
            rel_id = fk["relationship"]["id"]
            _quote(rel_id)
            rel = by_id[rel_id]
            _require(
                set(fk)
                == {
                    "id",
                    "name",
                    "fields",
                    "target",
                    "onDelete",
                    "onUpdate",
                    "deferrable",
                    "relationship",
                }
                and fk["relationship"] == {"module": module, "id": rel_id}
                and fk["target"]
                == {
                    "record": {"module": module, "element": target_id},
                    "key": "primary",
                }
                and len(fk["fields"]) == 1
                and fk["deferrable"] is False
                and fk["onDelete"] == "restrict"
                and fk["onUpdate"] == "noAction"
                and set(rel)
                == {
                    "id",
                    "name",
                    "source",
                    "target",
                    "sourceMultiplicity",
                    "targetMultiplicity",
                    "directed",
                    "targetLifecycle",
                }
                and rel["directed"] is True
                and rel["targetLifecycle"] == "independent"
                and rel["source"] == [{"module": module, "element": record}]
                and rel["target"]
                == [{"module": module, "element": target_id, "key": "primary"}]
                and _bytes(rel["sourceMultiplicity"]) == _bytes({"min": 0, "max": "*"})
                and _bytes(rel["targetMultiplicity"]) == _bytes({"min": 1, "max": 1})
                and rel_id not in joins,
                "unsupported D1 relationship",
            )
            field = _ref(fk["fields"][0], module)
            _require(
                root.codecs[field] == "string",
                "D1 foreign key must use an exact string",
            )
            root.definitions.append(
                f"CONSTRAINT {_quote(fk['name'])} FOREIGN KEY ({_quote(root.columns[field])}) "
                f"REFERENCES {_quote(target.name)} ({_quote(target.columns[target.key])}) ON DELETE RESTRICT"
            )
            joins[rel_id] = {
                "root": record,
                "target": target_id,
                "page": f"SELECT {root.projection('r')}, {target.projection('t', 'target_')} "
                f"FROM {_quote(root.name)} AS r JOIN {_quote(target.name)} AS t "
                f"ON {root.column('r', field)} = {target.column('t', target.key)} "
                f"WHERE {root.column('r', root.owner)} = ? AND {target.column('t', target.owner)} = ? "
                + root.order("r"),
            }
    _require(len(joins) == len(relationships), "unmapped D1 relationship")
    return joins


def _unique_object(items: list[tuple[str, Any]]) -> dict[str, Any]:
    value = dict(items)
    _require(len(items) == len(value), "duplicate key in UMF source")
    return value


def prepare_d1_read(source_bytes: bytes, *, policy: str) -> bytes:
    """Emit a read-only D1 target with explicit Worker-enforced person ownership."""
    _require(policy == "worker-owner/1", "D1 requires explicit Worker ownership policy")
    source = json.loads(source_bytes, object_pairs_hook=_unique_object)
    _require(validate_document(source).valid, "invalid UMF source")
    try:
        return _prepare(source, source_bytes, policy)
    except (AttributeError, IndexError, KeyError, TypeError):
        # Extension content is outside core validation. An absent or differently
        # shaped member is an unsupported declaration, never a default.
        raise ValueError("unsupported D1 source shape") from None


def _prepare(source: dict[str, Any], source_bytes: bytes, policy: str) -> bytes:
    _require(
        set(source) == {"id", "umf", "vocabularies", "modules"}
        and type(source["id"]) is str
        and bool(source["id"])
        and len(source["modules"]) == 1,
        "unsupported D1 source envelope",
    )
    _require(
        source["umf"] == "0.10.0"
        and source["vocabularies"]
        == {
            "umf.access": {"version": "0.1.0"},
            "umf.tables": {"version": "0.1.0"},
        },
        "unsupported UMF source version",
    )
    document = source["modules"][0]
    _require(
        set(document) == {"id", "namespace", "extensions", "elements", "relationships"}
        and document["namespace"] == document["id"],
        "unsupported D1 module declaration",
    )
    module = document["id"]
    _quote(module)
    extensions = document["extensions"]
    _require(
        set(extensions) == {"umf.tables", "umf.access"}, "unsupported D1 extensions"
    )
    physical = extensions["umf.tables"]
    _require(
        set(physical) == {"profile", "tables", "commands", "seedSets"}
        and physical["profile"] == "postgresql18/0.1"
        and type(physical["commands"]) is list
        and physical["seedSets"] == []
        and 1 <= len(physical["tables"]) <= 98,
        "unsupported D1 storage projection",
    )
    access = extensions["umf.access"]
    _require(
        set(access) == {"columns", "search", "searchBindings", "views"}
        and access["columns"] == access["search"] == access["searchBindings"] == [],
        "unsupported D1 access features",
    )
    elements = {element["id"]: element for element in document["elements"]}
    _require(len(elements) == len(document["elements"]), "ambiguous D1 element")
    declared_tables = physical["tables"]
    table_ids = [table["id"] for table in declared_tables]
    for table_id in table_ids:
        _quote(table_id)
    _require(len(set(table_ids)) == len(table_ids), "duplicate D1 table id")
    tables = dict(_table(table, elements, module) for table in declared_tables)
    _require(len(tables) == len(physical["tables"]) and tables, "ambiguous D1 table")
    declared_updates(
        physical["commands"], dict(zip(table_ids, tables.items(), strict=True)), module
    )
    mapped_elements = set(tables).union(*(table.columns for table in tables.values()))
    _require(set(elements) == mapped_elements, "unmapped D1 model element")
    names = [table.name for table in tables.values()]
    _require(
        len({name.lower() for name in names}) == len(names)
        and not any(name.lower().startswith(("sqlite_", "umf_d1_")) for name in names),
        "duplicate or reserved D1 table name",
    )
    views = {}
    for view in access["views"]:
        record = _ref(view["record"], module)
        _require(
            record not in views and set(view) == {"record", "selectedKey", "fields"},
            "unsupported D1 access view",
        )
        _require(
            view["selectedKey"]
            == {"module": module, "element": record, "key": "primary"},
            "D1 view key differs",
        )
        fields = view["fields"]
        _require(
            len(fields) == len(tables[record].columns),
            "D1 view must expose declared fields",
        )
        expected_fields = [
            {
                "field": {"module": module, "element": field},
                "generated": False,
                "mutable": False,
                "create": {"missing": False, "null": False},
                "row": {"missing": False, "null": False},
            }
            for field in tables[record].columns
        ]
        _require(
            _bytes(fields) == _bytes(expected_fields),
            "unsupported D1 view field behavior",
        )
        views[record] = view
    _require(set(views) == set(tables), "unmapped D1 view")
    joins = _joins(tables, document["relationships"], module)
    catalog = {
        table.name: f"CREATE TABLE {_quote(table.name)} ({', '.join(table.definitions)}) STRICT"
        for table in tables.values()
    }
    ledger = "umf_d1_history"
    catalog[ledger] = (
        f'CREATE TABLE "{ledger}" ("head" TEXT NOT NULL PRIMARY KEY) STRICT'
    )
    source_digest = hashlib.sha256(source_bytes).hexdigest()
    head = hashlib.sha256(
        _bytes({"sourceSha256": source_digest, "policy": policy, "catalog": catalog})
    ).hexdigest()
    catalog_checks = " AND ".join(
        f"EXISTS (SELECT 1 FROM sqlite_schema WHERE name = {_literal(name)} AND type = 'table' AND sql = {_literal(ddl)})"
        for name, ddl in catalog.items()
    )
    tracked = ", ".join(map(_literal, catalog))
    # All tracked objects are created unconditionally in the same initial batch.
    # A preexisting tracked table or ledger aborts before the head can be written.
    schema = [
        *catalog.values(),
        (
            f'INSERT INTO "{ledger}" ("head") SELECT CASE WHEN {catalog_checks} '
            f"THEN {_literal(head)} ELSE NULL END"
        ),
    ]
    guard = (
        f'SELECT "head" FROM "{ledger}" WHERE "head" = {_literal(head)} '
        f'AND (SELECT count(*) FROM "{ledger}") = 1 AND {catalog_checks} '
        f"AND NOT EXISTS (SELECT 1 FROM sqlite_schema WHERE tbl_name IN ({tracked}) "
        "AND type IN ('index', 'trigger') AND sql IS NOT NULL)"
    )
    _require(
        all(len(sql.encode("utf-8")) <= 100_000 for sql in (*schema, guard)),
        "D1 migration or guard exceeds statement limit",
    )
    artifact = _bytes(
        {
            "version": "umf.d1-read/1",
            "policy": policy,
            "module": module,
            "sourceSha256": source_digest,
            "head": head,
            "guard": guard,
            "schema": schema,
            "tables": {record: table.read() for record, table in tables.items()},
            "joins": joins,
        }
    )

    _require(len(artifact) <= 256 * 1024, "D1 artifact exceeds deployment bound")
    return artifact


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--policy", required=True, choices=["worker-owner/1"])
    args = parser.parse_args()
    args.output.write_bytes(
        prepare_d1_read(args.source.read_bytes(), policy=args.policy)
    )


if __name__ == "__main__":
    main()
