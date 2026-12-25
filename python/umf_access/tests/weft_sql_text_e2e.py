# SPDX-License-Identifier: MIT OR Apache-2.0
"""Which call values reach Weft's SQL text, over every declared table operation in the corpus.

Needs only the pinned Weft wheel and the standard library.
"""

from __future__ import annotations

import hashlib
import json
import re
import sys
from pathlib import Path

import weft

ROOT = Path(__file__).resolve().parents[3]
SOURCES = (
    "tests/unified/table-operation-model.json",
    "fixtures/table-lifecycle/legal/initial.json",
    "fixtures/table-lifecycle/legal/evolved.json",
    "fixtures/table-lifecycle/legal/indexed.json",
    "fixtures/table-lifecycle/legal/owner-via.json",
)
VALUE_MEMBERS = {"nativeInputs", "nativeAfter", "nativeValue", "idempotencyKey"}
SAMPLES = {
    "string": ({"string": "a"}, {"string": "a much longer value, with ' and \" and %s"}),
    "integer": ({"integerToken": "1"}, {"integerToken": "123456789"}),
    "decimal": ({"decimalToken": "1.5"}, {"decimalToken": "123456789.123456789"}),
    "date": ({"date": "2026-01-02"}, {"date": "2031-12-31"}),
}


def canonical(value):
    return json.dumps(value, separators=(",", ":"))


def binding(document, module):
    fields = {f["id"]: f for f in module["elements"] if f["kind"] == "field"}
    records = {r["id"]: r for r in module["elements"] if r["kind"] == "record"}
    tables = []
    for table in module["extensions"]["umf.tables"]["tables"]:
        record = records[table["record"]["element"]]
        key = next((k for k in record["keys"] if k.get("primary")), None) or record["keys"][0]

        def logical(ref):
            return fields[ref["element"]].get("name", ref["element"])

        tables.append({
            "logical": [module["namespace"], record.get("name", record["id"])],
            "native": table["name"],
            "key": [logical(f) for f in key["fields"]],
            "columns": [{
                "logical": logical(c["field"]), "native": c["name"],
                "carrier": fields[c["field"]["element"]]["scalarType"],
                "nullable": fields[c["field"]["element"]]["nullability"] == "absent-allowed",
            } for c in table["columns"]],
        })
    text = canonical(document)
    return {
        "version": "umf.raw-read-binding/0.1", "schema": "corpus", "modelJson": text,
        "modelSha256": hashlib.sha256(text.encode()).hexdigest(), "tables": tables, "relationships": [],
        "nativeLifecycle": {"version": "umf.table-lifecycle/0.1", "module": module["id"],
                            "configurationDigest": "0" * 64, "deploymentDigest": "1" * 64},
    }, fields


def sources():
    for name in SOURCES:
        yield name, json.loads((ROOT / name).read_text())
    nullable = json.loads((ROOT / SOURCES[0]).read_text())
    for element in nullable["modules"][0]["elements"]:
        if element["id"] == "owner":
            element["nullability"] = "absent-allowed"
    yield SOURCES[0] + " (owner absent-allowed)", nullable


def operations():
    for name, document in sources():
        for module in document["modules"]:
            commands = module["extensions"]["umf.tables"]["commands"]
            if not commands:
                continue
            pinned, fields = binding(document, module)
            prepared = weft.prepare_table_operation_module_json(canonical({
                "version": "weft.table-operation-module/0.1", "target": "postgresql18",
                "module": module["id"], "binding": pinned}))
            tables = {t["id"]: t for t in module["extensions"]["umf.tables"]["tables"]}
            for command in commands:
                yield name, module["id"], command, prepared.prepare(command["id"]), fields, tables


def carrier(fields, ref):
    scalar = fields[ref["element"]]["scalarType"]
    assert scalar in SAMPLES, f"the corpus has a {scalar} field: add sample values for it to SAMPLES"
    return scalar


def nullable(fields, ref):
    return fields[ref["element"]]["nullability"] == "absent-allowed"


def inputs(command, fields, variant):
    """Variant 0 and 1 are two sample values; variant 2 is null where the field admits it."""
    return {
        p["id"]: None if variant == 2 and nullable(fields, p["field"])
        else SAMPLES[carrier(fields, p["field"])][min(variant, 1)]
        for p in command["parameters"]
    }


def cursor(command, fields, tables, variant):
    table = tables[command["body"]["table"]]
    by_field = {c["field"]["element"]: c for c in table["columns"]}
    ordered = [o["field"] for o in command["body"]["orderBy"]]
    return [SAMPLES[carrier(fields, f)][variant] for f in ordered if f["element"] in by_field]


def texts(program, path=""):
    """The whole program as {path: leaf}, minus the members that carry the call's own values."""
    found = {}
    items = enumerate(program) if isinstance(program, list) else program.items()
    for key, value in items:
        if key in VALUE_MEMBERS:
            continue
        here = f"{path}[{key}]" if isinstance(program, list) else f"{path}.{key}" if path else key
        if isinstance(value, dict | list):
            found.update(texts(value, here))
        else:
            found[here] = value
    return found


def bind(operation, call, connection=False):
    entry = operation.bind_connection_json if connection else operation.bind_json
    return json.loads(entry(canonical(call)))


def survey():
    """Return {(operation, shape, axis): sorted keys whose text differs between two values}."""
    found = {}
    for source, module, command, operation, fields, tables in operations():
        body, name = command["body"], f'{source}#{module}.{command["id"]}'
        kind, limit = body["kind"], body.get("maxRows")
        reads = kind == "read"
        paged = reads and body["result"] == "page"
        sized = reads and body["result"] in ("many", "page")
        key = {} if reads else {"idempotencyKey": "k"}
        has_null = any(nullable(fields, p["field"]) for p in command["parameters"])

        def record(shape, axis, left, right):
            if left is None or right is None:
                found[(name, shape, axis)] = ["unbound"]
                return
            found[(name, shape, axis)] = sorted(k for k in left.keys() | right.keys() if left.get(k) != right.get(k))

        def compiled(call, connection=False, idempotency=None):
            sent = {"idempotencyKey": idempotency} if idempotency and key else key
            program = bind(operation, {"call": call, **sent}, connection)
            return texts(program) if program.get("status") == "compiled" else None

        shapes = [("single", {"kind": "single"})]
        if "batch" in command:
            shapes.append(("batch", {"kind": "batch"}))
        for shape, base in shapes:
            def make(variant, **extra):
                if shape == "single":
                    return {**base, "inputs": inputs(command, fields, variant), **extra}
                return {**base, "items": [inputs(command, fields, variant)] * extra.pop("count", 1), **extra}

            record(shape, "input-values", compiled(make(0)), compiled(make(1)))
            if has_null:
                record(shape, "null-values", compiled(make(0)), compiled(make(2)))
            if key:
                record(shape, "idempotency-key", compiled(make(0)), compiled(make(0), idempotency="another key"))
            if shape == "batch":
                counts = [compiled(make(0, count=n)) for n in (1, 2, command["batch"]["maxItems"])]
                record(shape, "item-count", counts[0], counts[1])
                record(shape, "item-count-to-maximum", counts[0], counts[2])
            if sized:
                record(shape, "size", compiled(make(0, size=1)), compiled(make(0, size=max(2, limit - 1))))
                record(shape, "size-absent", compiled(make(0)), compiled(make(0, size=limit)))
            if paged:
                after = [compiled(make(0, after=cursor(command, fields, tables, v))) for v in (0, 1)]
                record(shape, "after-values", after[0], after[1])
                record(shape, "after-presence", compiled(make(0)), after[0])
                record(shape, "after-with-size", compiled(make(0, size=1)),
                       compiled(make(0, size=max(2, limit - 1), after=cursor(command, fields, tables, 0))))
                for size in (0, 1, max(2, limit - 1)):
                    record(shape, f"connection-size-{size}-values",
                           compiled(make(0, size=size), True), compiled(make(1, size=size), True))
                record(shape, "connection-size", compiled(make(0, size=0), True), compiled(make(0, size=limit), True))
                record(shape, "connection-after-size",
                       compiled(make(0, size=1, after=cursor(command, fields, tables, 0)), True),
                       compiled(make(0, size=limit, after=cursor(command, fields, tables, 0)), True))
                record(shape, "connection-after-values",
                       compiled(make(0, size=1, after=cursor(command, fields, tables, 0)), True),
                       compiled(make(1, size=1, after=cursor(command, fields, tables, 1)), True))
    return found


SQL = {"dbapiSql", "sql"}
SHAPE = (  # members that follow from which parameters the call shape has, not from a value
    r"dbapiParameterOrder\[\d+\]|parameterOrder\[\d+\]|parameterSources\[\d+\]\..*"
)
# axis -> (differing paths that must all appear, pattern every differing path must match)
VALUE_DEPENDENT = {
    "size": (SQL | {"result.maxRows"}, r"dbapiSql|sql|result\.maxRows"),
    "after-presence": (SQL, rf"dbapiSql|sql|{SHAPE}"),
    "after-with-size": (SQL | {"result.maxRows"}, rf"dbapiSql|sql|result\.maxRows|{SHAPE}"),
    "connection-size": (SQL | {"result.maxRows"}, r"dbapiSql|sql|result\.maxRows"),
    "connection-after-size": (SQL | {"result.maxRows"}, r"dbapiSql|sql|result\.maxRows"),
    "item-count": ({"nativeBatch.dbapiSql", "nativeBatch.sql"}, r"nativeBatch\.(dbapiSql|sql)"),
    "item-count-to-maximum": ({"nativeBatch.dbapiSql", "nativeBatch.sql"}, r"nativeBatch\.(dbapiSql|sql)"),
}


def test_the_value_dependent_sql_text_is_exactly_the_known_set():
    found = survey()
    assert not sorted(k for k, v in found.items() if v == ["unbound"])
    wrong = {}
    for (name, shape, axis), paths in found.items():
        required, allowed = VALUE_DEPENDENT.get(axis, (set(), "(?!)"))
        if not required <= set(paths) or not all(re.fullmatch(allowed, p) for p in paths):
            wrong[(name, shape, axis)] = paths
    assert not wrong
    axes = {axis for _, _, axis in found}
    assert set(VALUE_DEPENDENT) | {"null-values", "idempotency-key"} <= axes
    assert len({name for name, _, _ in found}) >= 30


if __name__ == "__main__":
    json.dump({"|".join(k): v for k, v in sorted(survey().items())}, sys.stdout, indent=1)
