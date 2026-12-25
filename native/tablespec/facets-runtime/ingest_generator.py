"""Generate a committed raw->ingest SQL artifact from a UMF spec."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any

from tablespec.casting_utils import cast_column_sql
from tablespec.dialects import normalize_cast_dialect
from tablespec.models.umf import TYPED_RAW_SOURCE_KINDS
from tablespec.schemas.generators import _resolve_nullable

_SPARK_TYPE: dict[str, str] = {
    "VARCHAR": "STRING",
    "TEXT": "STRING",
    "CHAR": "STRING",
    "STRING": "STRING",
    "INTEGER": "INT",
    "FLOAT": "FLOAT",
    "DOUBLE": "DOUBLE",
    "BOOLEAN": "BOOLEAN",
    "DATE": "DATE",
    "DATETIME": "TIMESTAMP",
    "TIMESTAMP": "TIMESTAMP",
    "EMBEDDING": "ARRAY<FLOAT>",
}

_META_COLUMNS: list[tuple[str, str]] = [
    ("_source_file", "STRING"),
    ("_load_ts", "TIMESTAMP"),
]
_DEFAULT_ORDER_BY: list[str] = ["_load_ts"]


def _typed_type(col: dict[str, Any]) -> str:
    dt = col.get("data_type", "VARCHAR").upper()
    if dt == "DECIMAL":
        precision = col.get("precision") or 10
        scale = col["scale"] if col.get("scale") is not None else 2
        return f"DECIMAL({precision},{scale})"
    if dt == "VARCHAR" and col.get("max_length"):
        return f"VARCHAR({col['max_length']})"
    return _SPARK_TYPE.get(dt, "STRING")


def _cast_for(
    col: dict[str, Any], *, dialect: str = "spark", source_kind: str | None = None
) -> str:
    return cast_column_sql(
        col["name"],
        col.get("data_type", "VARCHAR"),
        col.get("format"),
        precision=col.get("precision"),
        scale=col.get("scale"),
        dialect=dialect,
        source_kind=source_kind,
    )


def _declared_source_kind(umf_data: dict[str, Any]) -> str | None:
    source = umf_data.get("source")
    if isinstance(source, dict):
        kind = source.get("kind")
    else:
        kind = getattr(source, "kind", None)
    return kind.lower() if isinstance(kind, str) else kind


@dataclass(frozen=True)
class IngestSelect:
    """The dialect-agnostic core of a raw->ingest transform."""

    columns: list[str]
    mode: str
    primary_key: list[str]
    order_by: list[str]
    dialect: str
    select_block: str

    @property
    def has_dedup(self) -> bool:
        return self.mode == "incremental" and bool(self.primary_key)

    def dedup_window_sql(self, source: str) -> str:
        """Return a ``SELECT * ... WHERE _rn = 1`` dedup-latest subquery over *source*."""
        partition = ", ".join(self.primary_key)
        order_clause = ", ".join(f"{c} DESC" for c in self.order_by)
        return (
            "        SELECT * FROM (\n"
            "            SELECT *, row_number() OVER "
            f"(PARTITION BY {partition} ORDER BY {order_clause}) AS _rn\n"
            f"            FROM {source}\n"
            "        ) WHERE _rn = 1"
        )


def build_ingest_select(
    umf_data: dict[str, Any],
    *,
    dialect: str = "spark",
) -> IngestSelect:
    """Build the shared cast SELECT + dedup metadata for a UMF table."""
    cols: list[dict[str, Any]] = umf_data["columns"]
    pk: list[str] = umf_data.get("primary_key") or []
    ingestion = umf_data.get("ingestion") or {}
    mode = ingestion.get("mode", "incremental")
    order_by = ingestion.get("order_by") or _DEFAULT_ORDER_BY
    render_dialect = normalize_cast_dialect(dialect)
    source_kind = _declared_source_kind(umf_data)

    cast_pad = max(
        (
            len(_cast_for(c, dialect=render_dialect, source_kind=source_kind))
            for c in cols
        ),
        default=0,
    )
    select_block = ",\n".join(
        f"        {_cast_for(c, dialect=render_dialect, source_kind=source_kind):<{cast_pad}} AS {c['name']}"
        for c in cols
    )

    return IngestSelect(
        columns=[c["name"] for c in cols],
        mode=mode,
        primary_key=pk,
        order_by=order_by,
        dialect=dialect,
        select_block=select_block,
    )


def _create_table(name: str, body_lines: list[str], comment: str | None = None) -> str:
    lines = [
        f"CREATE TABLE IF NOT EXISTS {name} (",
        ",\n".join(body_lines),
        ") USING DELTA",
    ]
    if comment:
        lines.append(f"COMMENT '{comment.replace(chr(39), chr(39) * 2)[:255]}'")
    return "\n".join(lines) + ";"


def generate_ingest_sql(
    umf_data: dict[str, Any],
    *,
    raw_table: str | None = None,
    ingested_table: str | None = None,
    dialect: str = "spark",
) -> str:
    """Generate the raw->ingest SQL artifact for a UMF table."""
    name = umf_data["table_name"]
    raw = raw_table or f"raw_{name}"
    ingested = ingested_table or f"ingested_{name}"
    cols: list[dict[str, Any]] = umf_data["columns"]
    source_kind = _declared_source_kind(umf_data)
    typed_raw = source_kind in TYPED_RAW_SOURCE_KINDS

    ingest = build_ingest_select(umf_data, dialect=dialect)
    pk = ingest.primary_key
    mode = ingest.mode
    order_by = ingest.order_by

    pad = max((len(c["name"]) for c in cols), default=0)

    raw_body = [
        f"    {c['name']:<{pad}} {_typed_type(c) if typed_raw else 'STRING'}"
        for c in cols
    ]
    raw_body += [f"    {n:<{pad}} {t}" for n, t in _META_COLUMNS]
    raw_comment = (
        "Raw landing zone -- native typed, as received"
        if typed_raw
        else "Raw landing zone -- untyped, as received"
    )
    raw_ddl = _create_table(raw, raw_body, raw_comment)

    ing_body = []
    for c in cols:
        not_null = "" if _resolve_nullable(c.get("nullable")) else " NOT NULL"
        ing_body.append(f"    {c['name']:<{pad}} {_typed_type(c)}{not_null}")
    ing_ddl = _create_table(ingested, ing_body, umf_data.get("description"))

    transform = _build_transform(raw, ingested, ingest)

    header = (
        "-- ============================================================================\n"
        f"-- Ingest plan: {raw} -> {ingested}\n"
        "-- ============================================================================\n"
        "-- Generated from UMF. Casts mirror casting_utils.cast_column_sql.\n"
        f"-- Mode: {mode}    Primary key: {pk or '(none)'}    Order by: {', '.join(order_by)}\n"
        "-- ============================================================================"
    )
    return "\n\n".join(
        [
            header,
            "-- 1. Raw landing table\n" + raw_ddl,
            "-- 2. Typed target table\n" + ing_ddl,
            "-- 3. Raw -> ingested transform\n" + transform,
        ]
    )


def _build_transform(raw: str, ingested: str, ingest: IngestSelect) -> str:
    select_block = ingest.select_block
    mode = ingest.mode
    pk = ingest.primary_key
    order_by = ingest.order_by

    if mode == "incremental" and pk:
        on = " AND ".join(f"tgt.{k} = src.{k}" for k in pk)
        source = ingest.dedup_window_sql(raw)
        return (
            f"MERGE INTO {ingested} AS tgt\n"
            "USING (\n"
            f"    SELECT\n{select_block}\n"
            f"    FROM (\n{source}\n    ) src_raw\n"
            ") AS src\n"
            f"ON {on}\n"
            "WHEN MATCHED THEN UPDATE SET *\n"
            "WHEN NOT MATCHED THEN INSERT *;"
        )

    if mode == "incremental":
        return (
            "-- WARNING: no primary_key + incremental mode -> cannot dedup/upsert.\n"
            "-- WARNING: appending blindly; duplicate rows are possible on re-ingest.\n"
            f"INSERT INTO {ingested}\n"
            f"    SELECT\n{select_block}\n"
            f"    FROM {raw};"
        )

    if pk:
        return (
            f"-- snapshot mode: full drop/reload (order_by: {', '.join(order_by)})\n"
            f"INSERT OVERWRITE {ingested}\n"
            f"    SELECT\n{select_block}\n"
            f"    FROM {raw};"
        )

    return (
        "-- WARNING: no primary_key + snapshot mode -> blind drop/reload.\n"
        "-- WARNING: entire table is overwritten; no key-level reconciliation.\n"
        f"INSERT OVERWRITE {ingested}\n"
        f"    SELECT\n{select_block}\n"
        f"    FROM {raw};"
    )
