"""Shared utilities for format-aware Spark type casting.

This module provides a single source of truth for casting operations used by both:
- TypeConverter (Phase 8 ingestion)
- ExpectColumnValuesToCastToType (validation)

This ensures validation tests exactly what ingestion will do.
"""

from __future__ import annotations

import logging
import re
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from pyspark.sql import Column

from tablespec.date_formats import SUPPORTED_DATE_FORMATS, FormatType
from tablespec.dialects import normalize_cast_dialect

try:
    from pyspark.sql import functions as F
    from pyspark.sql.types import (
        BooleanType,
        DecimalType,
        DoubleType,
        IntegerType,
    )

    _spark_available = True
except ImportError:
    _spark_available = False

SPARK_AVAILABLE = _spark_available


logger = logging.getLogger(__name__)


COMMON_DATE_FORMATS: tuple[str, ...] = tuple(
    f.umf_format for f in SUPPORTED_DATE_FORMATS if f.format_type.value == "date"
)

COMMON_TIMESTAMP_FORMATS: tuple[str, ...] = tuple(
    f.umf_format for f in SUPPORTED_DATE_FORMATS if f.format_type.value == "datetime"
)


def _format_to_prefilter_regex(spark_format: str) -> str:
    """Build a structural regex for a Spark timestamp/date format string.

    The regex is intentionally permissive: it filters out obvious garbage before
    delegating to Spark parsing, but it does not attempt semantic date validation.
    """
    token_patterns = {
        "yyyy": r"\d{4}",
        "yy": r"\d{2}",
        "MM": r"\d{1,2}",
        "dd": r"\d{1,2}",
        "HH": r"\d{1,2}",
        "hh": r"\d{1,2}",
        "mm": r"\d{1,2}",
        "ss": r"\d{1,2}",
        "SSSSSS": r"\d{6}",
        "SSSSS": r"\d{5}",
        "SSSS": r"\d{4}",
        "SSS": r"\d{3}",
        "SS": r"\d{2}",
        "S": r"\d",
        "a": r"(?:AM|PM)",
    }
    tokens = sorted(token_patterns, key=len, reverse=True)

    parts: list[str] = ["^"]
    idx = 0
    while idx < len(spark_format):
        if spark_format[idx] == "'":
            end_idx = spark_format.find("'", idx + 1)
            literal = (
                spark_format[idx + 1 :]
                if end_idx == -1
                else spark_format[idx + 1 : end_idx]
            )
            parts.append(re.escape(literal))
            idx = len(spark_format) if end_idx == -1 else end_idx + 1
            continue

        matched = False
        for token in tokens:
            if spark_format.startswith(token, idx):
                parts.append(token_patterns[token])
                idx += len(token)
                matched = True
                break

        if matched:
            continue

        parts.append(re.escape(spark_format[idx]))
        idx += 1

    parts.append("$")
    return "".join(parts)


def _is_spark_connect_column(column: Column) -> bool:
    """Best-effort fallback for environments without an explicit session handle."""
    return "connect" in type(column).__module__


def safe_to_timestamp(
    column: Column,
    spark_format: str | None = None,
    spark: object | None = None,
) -> Column:
    """Compatibility wrapper for timestamp parsing across classic Spark and Connect."""
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for timestamp casting"
        raise ImportError(msg)

    if spark_format is None:
        return F.try_to_timestamp(column)

    can_use_try_with_format = not _is_spark_connect_column(column)
    if spark is not None:
        from tablespec.session import get_capabilities

        can_use_try_with_format = get_capabilities(spark)[
            "try_to_timestamp_with_format"
        ]

    if can_use_try_with_format:
        return F.try_to_timestamp(column, F.lit(spark_format))

    regex = _format_to_prefilter_regex(spark_format)
    parsed = F.to_timestamp(column, spark_format)
    return F.when(column.rlike(regex), parsed).otherwise(F.lit(None).cast("timestamp"))


def safe_to_date(
    column: Column,
    spark_format: str | None = None,
    spark: object | None = None,
) -> Column:
    """Compatibility wrapper that delegates to ``safe_to_timestamp`` then casts to date."""
    return safe_to_timestamp(column, spark_format=spark_format, spark=spark).cast(
        "date"
    )


def build_flexible_formats(
    target_type: str,
    primary_format: str | None,
    fallback_formats: list[str] | None = None,
) -> list[str]:
    """Build a prioritized list of flexible formats for date/timestamp parsing.

    Formats are ordered as: primary -> fallback -> supported formats -> common fallback formats.
    Time-only formats are excluded for DATE/TIMESTAMP parsing.

    The common fallback formats include additional patterns not in SUPPORTED_DATE_FORMATS,
    such as two-digit year variants (MM/DD/YY, M/D/YY, YY-MM-DD) for DATE columns and
    additional timestamp patterns for TIMESTAMP columns.
    """
    target_type_upper = target_type.upper()
    if target_type_upper == "DATE":
        allowed = {FormatType.DATE}
        common_formats = COMMON_DATE_FORMATS
    elif target_type_upper == "TIMESTAMP":
        allowed = {FormatType.DATE, FormatType.DATETIME}
        common_formats = COMMON_TIMESTAMP_FORMATS
    else:
        return []

    supported = [
        fmt.umf_format for fmt in SUPPORTED_DATE_FORMATS if fmt.format_type in allowed
    ]

    seen: set[str] = set()
    ordered: list[str] = []

    def add_format(fmt: str | None) -> None:
        if fmt and fmt not in seen:
            ordered.append(fmt)
            seen.add(fmt)

    add_format(primary_format)
    for fmt in fallback_formats or []:
        add_format(fmt)
    for fmt in supported:
        add_format(fmt)
    for fmt in common_formats:
        add_format(fmt)

    return ordered


def convert_umf_format_to_spark(umf_format: str) -> str:
    """Convert UMF date/timestamp format to Java SimpleDateFormat pattern.

    This function converts UMF format strings (like YYYY-MM-DD) to Java SimpleDateFormat
    patterns used by Spark's to_date() and to_timestamp() functions.

    Args:
    ----
        umf_format: UMF format string (e.g., "MM/DD/YYYY", "YYYY-MM-DD HH:MM:SS")

    Returns:
    -------
        Java SimpleDateFormat pattern (e.g., "MM/dd/yyyy", "yyyy-MM-dd HH:mm:ss")

    Examples:
    --------
        >>> convert_umf_format_to_spark("MM/DD/YYYY")
        "MM/dd/yyyy"
        >>> convert_umf_format_to_spark("YYYY-MM-DD HH:MM:SS")
        "yyyy-MM-dd HH:mm:ss"

    Note:
    ----
        UMF uses uppercase tokens (YYYY, MM, DD, HH, MM, SS) but Java SimpleDateFormat
        is case-sensitive:
        - yyyy = 4-digit year (not YYYY)
        - MM = month (stays uppercase)
        - dd = day (not DD)
        - HH = 24-hour hour zero-padded (stays uppercase)
        - H = 24-hour hour non-padded (stays uppercase)
        - hh = 12-hour hour zero-padded (stays lowercase)
        - h = 12-hour hour non-padded (stays lowercase)
        - mm = minute (not MM - to avoid conflict with month)
        - ss = second (not SS)
        - SSSSSS = fractional seconds/microseconds (6 digits, stays uppercase)
        - SSS = fractional seconds/milliseconds (3 digits, stays uppercase)

    """
    import re

    result = umf_format

    fractional_seconds_pattern = r"\.S+"
    fractional_matches = re.findall(fractional_seconds_pattern, result)
    for i, match in enumerate(fractional_matches):
        result = result.replace(match, f"__{i}__", 1)

    replacements = [
        ("YYYY", "yyyy"),
        ("YY", "yy"),
        ("DD", "dd"),
        ("HH", "HH"),
        ("hh", "hh"),
        ("SS", "ss"),
        ("A", "a"),
        ("D", "d"),
        ("M", "M"),
        ("H", "H"),
        ("h", "h"),
    ]

    for umf_token, spark_token in replacements:
        result = result.replace(umf_token, spark_token)

    match = re.match(r"^([^T\s]+)([T\s]?)(.*)$", result)
    if match:
        date_part, separator, time_part = match.groups()
        if time_part and ":" in time_part:
            time_part = time_part.replace("MM", "mm")
        result = date_part + separator + time_part

    if "dTH" in result or "dTh" in result:
        result = result.replace("dTH", "d'T'H").replace("dTh", "d'T'h")

    for i, match in enumerate(fractional_matches):
        result = result.replace(f"__{i}__", match)

    return result


def convert_umf_format_to_duckdb(umf_format: str) -> str:
    """Convert a UMF date/timestamp format to a DuckDB strptime ``%``-code string.

    DuckDB's ``try_strptime`` / ``strftime`` use C ``strftime`` format codes
    (``%Y``, ``%m``, ``%d`` ...), which is exactly the ``strftime_format`` already
    recorded for every entry in :data:`SUPPORTED_DATE_FORMATS`. This function is the
    DuckDB sibling of :func:`convert_umf_format_to_spark`: both are driven by the
    SAME registry, so the two engines parse the identical set of UMF formats.

    Args:
    ----
        umf_format: UMF format string (e.g. ``"MM/DD/YYYY"``, ``"YYYYMMDD"``).

    Returns:
    -------
        The DuckDB/strftime ``%``-code pattern (e.g. ``"%m/%d/%Y"``, ``"%Y%m%d"``).

    Raises:
    ------
        ValueError: If *umf_format* is not in the supported registry.

    Examples:
    --------
        >>> convert_umf_format_to_duckdb("MM/DD/YYYY")
        '%m/%d/%Y'
        >>> convert_umf_format_to_duckdb("YYYY-MM-DD HH:MM:SS")
        '%Y-%m-%d %H:%M:%S'

    """
    fmt = _DUCKDB_FORMAT_BY_UMF.get(umf_format)
    if fmt is None:
        supported = ", ".join(sorted(_DUCKDB_FORMAT_BY_UMF))
        msg = (
            f"Unsupported UMF date/timestamp format for DuckDB: '{umf_format}'. "
            f"Supported formats: {supported}"
        )
        raise ValueError(msg)
    return fmt


_DUCKDB_FORMAT_BY_UMF: dict[str, str] = {
    f.umf_format: f.strftime_format for f in SUPPORTED_DATE_FORMATS
}


def _is_registry_format(umf_format: str) -> bool:
    """True iff *umf_format* is in the shared cross-engine date/time registry."""
    return umf_format in _DUCKDB_FORMAT_BY_UMF


EPOCH_MS_FORMAT = "EPOCH_MS"
EXCEL_SERIAL_FORMAT = "EXCEL_SERIAL"

_EPOCH_MS_SCIENTIFIC_PATTERN = r"^[0-9]+\.?[0-9]*[Ee][+\-]?[0-9]+$"
_EPOCH_MS_LARGE_INT_PATTERN = r"^[0-9]{12,}$"

_EXCEL_EPOCH_DATE = "1899-12-30"


def _epoch_ms_cast_sql(column: str, target: str, *, is_duck: bool) -> str:
    """SQL for an EPOCH_MS-declared column, parity with the runtime epoch caster.

    Emits ``CASE WHEN <detected-epoch> THEN <epoch->timestamp> ELSE <default parse>
    END`` so detected epoch rows convert and everything else falls through to the
    plain timestamp parse -- exactly what
    :func:`cast_timestamp_with_epoch_fallback` (with ``format=None``) does at
    runtime. Both dialects truncate to whole seconds (Spark ``from_unixtime`` and
    the DuckDB ``floor(.../1000)`` form drop sub-second ms identically), and both
    gate on the SAME detection regexes, so the epoch-detected branch is byte-equal
    across engines.

    Parity caveat for the ELSE (default-parse) branch: Spark uses
    ``try_to_timestamp`` and DuckDB uses ``try_cast(... as timestamp)``. For
    canonical ISO date/timestamp strings these agree, but they have engine-specific
    leniency at the edges -- e.g. a bare time-only string like ``"15:06:40"`` or a
    whitespace-padded date parses on Spark (yielding a today-relative timestamp) but
    NULLs on DuckDB. Such values are NOT epoch-formatted and only appear as dirty
    rows in an explicitly EPOCH_MS-declared column; clean ISO values, all detected
    epoch values, and all Excel-serial values remain byte-equal across engines. The
    Spark runtime itself produces the same today-relative (non-deterministic) result
    for time-only strings, so the divergence is inherited from the parser leniency,
    not introduced by the epoch-fallback arithmetic.
    """
    if is_duck:
        detect = (
            f"(regexp_full_match({column}, '{_EPOCH_MS_SCIENTIFIC_PATTERN}') "
            f"OR regexp_full_match({column}, '{_EPOCH_MS_LARGE_INT_PATTERN}'))"
        )
        epoch = (
            f"make_timestamp(cast(floor(try_cast({column} as double)/1000) "
            f"as bigint)*1000000)"
        )
        default = f"try_cast({column} as timestamp)"
    else:
        detect = (
            f"({column} rlike '{_EPOCH_MS_SCIENTIFIC_PATTERN}' "
            f"OR {column} rlike '{_EPOCH_MS_LARGE_INT_PATTERN}')"
        )
        epoch = f"cast(from_unixtime(cast({column} as double)/1000) as timestamp)"
        default = f"try_to_timestamp({column})"
    expr = f"case when {detect} then {epoch} else {default} end"
    return f"cast(({expr}) as date)" if target == "DATE" else expr


def _excel_serial_cast_sql(column: str, *, is_duck: bool) -> str:
    """SQL for an EXCEL_SERIAL-declared DATE column, parity with the runtime caster.

    Mirrors :func:`convert_excel_serial_to_date`: ``date'1899-12-30' + N days``.
    A non-integer / unparseable value NULLs in both engines (``try_cast`` /
    ANSI-disabled ``cast`` of a bad int -> NULL), so the date_add yields NULL too.
    """
    if is_duck:
        return (
            f"cast(date '{_EXCEL_EPOCH_DATE}' + try_cast({column} as integer) as date)"
        )
    return f"date_add(cast('{_EXCEL_EPOCH_DATE}' as date), try_cast({column} as int))"


_DUCKDB_DIRECTIVE_REGEX: dict[str, str] = {
    "%Y": r"\d{4}",
    "%y": r"\d{2}",
    "%m": r"\d{2}",
    "%d": r"\d{2}",
    "%H": r"\d{2}",
    "%I": r"\d{2}",
    "%M": r"\d{2}",
    "%S": r"\d{2}",
    "%-m": r"\d{1,2}",
    "%-d": r"\d{1,2}",
    "%-H": r"\d{1,2}",
    "%-I": r"\d{1,2}",
    "%f": r"\d{1,6}",
    "%p": r"[AaPp][Mm]",
}


def _fractional_digit_cap(umf_format: str | None) -> int:
    """Max fractional-second digits Spark accepts for *umf_format* (the ``S`` run).

    Spark's ``to_timestamp`` accepts at most as many fractional digits as the
    pattern declares: ``.SSS`` parses 1-3 digits and NULLs 4+, ``.SSSSSS`` parses
    1-6. DuckDB's portable ``%f`` strftime would otherwise greedily consume up to 6
    regardless, so the pre-filter uses this cap (derived from the UMF ``S``-run,
    since both widths share the ``%f`` directive) to NULL exactly what Spark NULLs.
    Defaults to 6 when no fractional component is present.
    """
    if not umf_format:
        return 6
    match = re.search(r"\.(S+)", umf_format)
    return len(match.group(1)) if match else 6


def _duckdb_padding_prefilter_regex(
    strftime_format: str, *, fractional_cap: int = 6
) -> str:
    """Build a structural regex mirroring Spark's zero-padding strictness.

    Walks a DuckDB/strftime ``%``-code pattern (the value stored in
    :data:`SUPPORTED_DATE_FORMATS`) and replaces each directive with a digit-width
    fragment matching what Spark's ``to_timestamp`` accepts, escaping every literal
    in between. The result is anchored implicitly by DuckDB ``regexp_full_match``.

    ``%f`` is special-cased: both ``.SSS`` and ``.SSSSSS`` map to the portable
    ``%f`` strftime, so the per-format fractional width is supplied separately via
    *fractional_cap* (see :func:`_fractional_digit_cap`) to reproduce Spark's
    narrower millisecond acceptance.

    This is intentionally structural, not semantic: it enforces field widths
    (so "6/3/2026" is rejected against ``%m/%d/%Y``) but leaves value-range checks
    (month 13, day 30) to ``try_strptime`` itself, which NULLs them in both engines.
    """
    directives = sorted(_DUCKDB_DIRECTIVE_REGEX, key=len, reverse=True)
    parts: list[str] = []
    idx = 0
    n = len(strftime_format)
    while idx < n:
        matched = False
        for directive in directives:
            if strftime_format.startswith(directive, idx):
                if directive == "%f":
                    parts.append(rf"\d{{1,{fractional_cap}}}")
                else:
                    parts.append(_DUCKDB_DIRECTIVE_REGEX[directive])
                idx += len(directive)
                matched = True
                break
        if matched:
            continue
        parts.append(re.escape(strftime_format[idx]))
        idx += 1
    return "".join(parts)


def cast_column_sql(
    column: str,
    target_type: str,
    format: str | None = None,
    *,
    precision: int | None = None,
    scale: int | None = None,
    dialect: str = "spark",
    source_kind: str | None = None,
) -> str:
    """Return a SQL expression that casts *column* to *target_type*.

    SQL counterpart of :func:`cast_column_with_format`: it emits the same casting
    logic as a plain SQL string so it can be embedded in a committed,
    independently-runnable ingest artifact -- no PySpark at runtime. The Spark and
    DuckDB dialects share a single registry for date/timestamp formats
    (:func:`convert_umf_format_to_spark` / :func:`convert_umf_format_to_duckdb`),
    and emit identical SQL wherever the two engines agree.

    The cast contract is NULL-on-failure for malformed input, realised as:

    * Spark: ANSI casting disabled, so plain ``cast(...)`` yields NULL; dates use
      ``try_to_timestamp``.
    * DuckDB: there is no session ANSI toggle, so ``try_cast(...)`` is emitted for
      numerics/booleans and ``try_strptime(...)`` for dates -- producing the same
      NULL-on-failure behaviour the Spark baseline relies on.

    Args:
    ----
        column: Raw column reference (assumed to be a valid SQL identifier).
        target_type: UMF/Spark target type (DATE, TIMESTAMP, INTEGER, DECIMAL, ...).
        format: Optional UMF date/timestamp format (e.g. "YYYYMMDD").
        precision: DECIMAL precision (defaults to 10, matching the runtime caster).
        scale: DECIMAL scale (defaults to 2, matching the runtime caster).
        dialect: ``"spark"`` (default), ``"databricks"``, or ``"duckdb"``.
            ``"databricks"`` is an explicit, separately-selectable dialect that
            renders byte-for-byte identical SQL to ``"spark"`` -- Databricks SQL is
            Spark SQL for our casts (``try_to_timestamp`` + Java date tokens), so a
            Databricks dbt target reuses the Spark rendering. It exists as a named
            dialect purely so a Databricks compile/run target can be selected
            explicitly rather than masquerading as plain Spark.
        source_kind: Optional UMF source kind. Typed raw sources such as parquet,
            json and JDBC already carry native scalar/list values, so their
            generated SQL uses direct type casts instead of string cleanup/parsing.

    Returns:
    -------
        A SQL expression string,
        e.g. ``cast(try_to_timestamp(d, 'yyyyMMdd') as date)`` (spark) or
        ``cast(try_strptime(d, '%Y%m%d') as date)`` (duckdb).

    Examples:
    --------
        >>> cast_column_sql("birth_date", "DATE", "MM/DD/YYYY")
        "cast(try_to_timestamp(birth_date, 'MM/dd/yyyy') as date)"
        >>> cast_column_sql("age", "INTEGER")
        "cast(nullif(trim(regexp_replace(age, '^\\\\$', '')), '') as INT)"
        >>> cast_column_sql("age", "INTEGER", dialect="duckdb")
        "try_cast(nullif(trim(regexp_replace(age, '^\\$', '')), '') as INT)"

    """
    render_dialect = normalize_cast_dialect(dialect)
    is_duck = render_dialect == "duckdb"
    t = target_type.upper()
    typed_raw = (source_kind or "").lower() in {"jdbc", "json", "parquet"}

    if t in ("STRING", "VARCHAR", "TEXT", "CHAR"):
        return column

    if typed_raw:
        if t == "INTEGER":
            sql_type = "INT"
        elif t == "DECIMAL":
            sql_type = f"DECIMAL({precision or 10},{scale if scale is not None else 2})"
        elif t in ("FLOAT", "DOUBLE"):
            sql_type = "DOUBLE"
        elif t == "BOOLEAN":
            sql_type = "BOOLEAN"
        elif t == "DATE":
            sql_type = "date"
        elif t in ("DATETIME", "TIMESTAMP"):
            sql_type = "timestamp"
        elif t == "EMBEDDING":
            sql_type = "FLOAT[]" if is_duck else "ARRAY<FLOAT>"
        else:
            msg = f"Unsupported target_type for SQL cast: {target_type}"
            raise ValueError(msg)
        cast_kw = "try_cast" if is_duck else "cast"
        return f"{cast_kw}({column} as {sql_type})"

    if t in ("INTEGER", "DECIMAL", "DOUBLE", "FLOAT"):
        dollar_re = "'^\\$'" if is_duck else "'^\\\\$'"
        cleaned = f"nullif(trim(regexp_replace({column}, {dollar_re}, '')), '')"
        if t == "INTEGER":
            sql_type = "INT"
        elif t == "DECIMAL":
            sql_type = f"DECIMAL({precision or 10},{scale if scale is not None else 2})"
        else:
            sql_type = "DOUBLE"
        cast_kw = "try_cast" if is_duck else "cast"
        return f"{cast_kw}({cleaned} as {sql_type})"

    if t in ("DATE", "DATETIME", "TIMESTAMP"):
        if format == EPOCH_MS_FORMAT:
            return _epoch_ms_cast_sql(
                column, t if t == "DATE" else "TIMESTAMP", is_duck=is_duck
            )
        if format == EXCEL_SERIAL_FORMAT:
            if t != "DATE":
                msg = (
                    f"{EXCEL_SERIAL_FORMAT} is only supported for DATE targets "
                    f"(got {target_type}); use {EPOCH_MS_FORMAT} for timestamps."
                )
                raise ValueError(msg)
            return _excel_serial_cast_sql(column, is_duck=is_duck)
        if format and not _is_registry_format(format):
            supported = ", ".join(sorted(_DUCKDB_FORMAT_BY_UMF))
            msg = (
                f"Unsupported UMF date/timestamp format for cross-engine ingest: "
                f"'{format}'. Only registry formats parse identically in Spark and "
                f"DuckDB. Supported formats: {supported}"
            )
            raise ValueError(msg)
        if is_duck:
            if format:
                duck_format = convert_umf_format_to_duckdb(format)
                prefilter = _duckdb_padding_prefilter_regex(
                    duck_format, fractional_cap=_fractional_digit_cap(format)
                )
                strptime = f"try_strptime({column}, '{duck_format}')"
                expr = (
                    f"case when regexp_full_match({column}, '{prefilter}') "
                    f"then {strptime} end"
                )
            else:
                expr = f"try_cast({column} as timestamp)"
            return f"cast({expr} as date)" if t == "DATE" else expr

        if format:
            spark_format = convert_umf_format_to_spark(format)
            expr = f"try_to_timestamp({column}, '{spark_format}')"
        else:
            expr = f"try_to_timestamp({column})"
        return f"cast({expr} as date)" if t == "DATE" else expr

    if t == "BOOLEAN":
        return (
            f"try_cast({column} as boolean)"
            if is_duck
            else f"cast({column} as boolean)"
        )

    msg = f"Unsupported target_type for SQL cast: {target_type}"
    raise ValueError(msg)


def cast_column_with_format(
    column: Column,
    target_type: str,
    format: str | None = None,
) -> Column:
    """Cast a Spark column to target type with optional format support.

    This is the single source of truth for type casting used by both validation
    and ingestion to ensure consistency.

    Uses try_to_timestamp for graceful handling of invalid formats (Spark 4.0+).
    Returns NULL instead of throwing exceptions for invalid input.

    Args:
    ----
        column: Spark Column expression to cast
        target_type: Target type name (DATE, TIMESTAMP, INTEGER, DOUBLE, etc.)
        format: Optional UMF format string for DATE/TIMESTAMP casting

    Returns:
    -------
        Column expression with appropriate casting applied

    Examples:
    --------
        >>> # Date with custom format
        >>> cast_column_with_format(F.col("birth_date"), "DATE", "MM/DD/YYYY")
        try_to_timestamp(birth_date, "MM/dd/yyyy").cast("date")

        >>> # Timestamp with format
        >>> cast_column_with_format(F.col("created_at"), "TIMESTAMP", "YYYY-MM-DD HH:MM:SS")
        try_to_timestamp(created_at, "yyyy-MM-dd HH:mm:ss")

        >>> # Integer (no format needed)
        >>> cast_column_with_format(F.col("age"), "INTEGER")
        cast(age as int)

        >>> # Currency string to decimal
        >>> cast_column_with_format(F.col("price"), "DECIMAL")
        # "$100.00" -> 100.00

    Raises:
    ------
        ImportError: If PySpark is not available
        ValueError: If target_type is unsupported

    """
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for casting operations"
        raise ImportError(msg)

    target_type_upper = target_type.upper()

    if target_type_upper in ("INTEGER", "DECIMAL", "DOUBLE", "FLOAT"):
        from pyspark.sql.types import StringType

        column = F.regexp_replace(F.trim(column), r"^\$", "")
        column = F.when(F.trim(column) == "", F.lit(None).cast(StringType())).otherwise(
            column
        )

    if target_type_upper == "STRING":
        logger.debug("Column already STRING type, no casting needed")
        return column

    if not SPARK_AVAILABLE:
        msg = "PySpark types required but not available"
        raise ImportError(msg)

    type_mapping = {
        "INTEGER": IntegerType(),
        "DOUBLE": DoubleType(),
        "FLOAT": DoubleType(),
        "BOOLEAN": BooleanType(),
        "DECIMAL": DecimalType(10, 2),
    }

    if target_type_upper == "DATE" and format:
        spark_format = convert_umf_format_to_spark(format)
        logger.debug(f"Casting to DATE with format: {format} -> {spark_format}")
        return F.try_to_timestamp(column, F.lit(spark_format)).cast("date")

    if target_type_upper == "TIMESTAMP" and format:
        spark_format = convert_umf_format_to_spark(format)
        logger.debug(f"Casting to TIMESTAMP with format: {format} -> {spark_format}")
        return F.try_to_timestamp(column, F.lit(spark_format))

    if target_type_upper == "DATE":
        return F.try_to_timestamp(column).cast("date")

    if target_type_upper == "TIMESTAMP":
        return F.try_to_timestamp(column)

    if target_type_upper in type_mapping:
        return column.try_cast(type_mapping[target_type_upper])

    msg = f"Unsupported target_type: {target_type}. Supported types: {[*list(type_mapping.keys()), 'DATE', 'TIMESTAMP', 'STRING']}"
    raise ValueError(msg)


def is_excel_serial_date(column: Column) -> Column:
    """Check if a string column contains Excel serial dates.

    Excel serial dates are integers representing days since 1900-01-01.
    Valid range: 1 (1900-01-01) to ~2958465 (9999-12-31)
    Common range for recent dates: 40000-50000 (2009-2036)

    Detection uses 4-6 digit pattern to cover dates from ~1927 to ~2737,
    which safely covers all realistic healthcare data dates while avoiding
    false positives with other numeric data.

    Args:
    ----
        column: Spark Column to check

    Returns:
    -------
        Boolean Column indicating if value looks like Excel serial date

    """
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for Excel serial date detection"
        raise ImportError(msg)

    excel_serial_pattern = r"^[0-9]{4,6}$"

    return column.rlike(excel_serial_pattern)


def convert_excel_serial_to_date(column: Column) -> Column:
    """Convert Excel serial date to Spark date.

    Excel uses a serial date system where:
    - Serial 1 = January 1, 1900
    - Serial 2 = January 2, 1900
    - etc.

    Note: Excel incorrectly treats 1900 as a leap year (the Lotus 1-2-3 bug).
    For dates >= 60 (March 1, 1900), we subtract 1 extra day to compensate.
    However, for modern healthcare data (dates after 1900), this is handled
    correctly by the standard conversion.

    Conversion approach:
    - Use date_add from Excel epoch (Dec 30, 1899) by serial number of days
    - This avoids timezone issues that occur with Unix timestamp conversion

    Args:
    ----
        column: Spark Column containing Excel serial date as string

    Returns:
    -------
        Column with date values

    """
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for Excel serial date conversion"
        raise ImportError(msg)

    excel_epoch = F.lit("1899-12-30").cast("date")
    return F.date_add(excel_epoch, column.cast("int"))


def convert_excel_serial_to_timestamp(column: Column) -> Column:
    """Convert Excel serial date/time to Spark timestamp.

    Excel uses fractional serial numbers for time:
    - 45131.0 = midnight on July 24, 2023
    - 45131.5 = noon on July 24, 2023
    - 45131.75 = 6:00 PM on July 24, 2023

    Conversion approach:
    - Extract date portion using date_add from Excel epoch
    - Extract time portion from fractional part and add as seconds

    Args:
    ----
        column: Spark Column containing Excel serial date/time as string

    Returns:
    -------
        Column with timestamp values

    """
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for Excel serial timestamp conversion"
        raise ImportError(msg)

    serial_double = column.cast("double")

    date_part = F.floor(serial_double).cast("int")
    time_fraction = serial_double - F.floor(serial_double)

    excel_epoch = F.lit("1899-12-30").cast("date")
    date_value = F.date_add(excel_epoch, date_part)

    seconds_in_day = 86400
    time_seconds = (time_fraction * seconds_in_day).cast("long")

    midnight_ts = date_value.cast("timestamp")
    return midnight_ts + F.expr("INTERVAL 1 SECOND") * time_seconds


def is_epoch_milliseconds(column: Column) -> Column:
    """Check if a string column contains epoch milliseconds (including scientific notation).

    Detects values like:
    - "1750000000000" (numeric epoch ms)
    - "1.75E+12" or "1.75e12" (scientific notation)

    Args:
    ----
        column: Spark Column to check

    Returns:
    -------
        Boolean Column indicating if value looks like epoch milliseconds

    """
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for epoch detection"
        raise ImportError(msg)

    scientific_pattern = r"^[0-9]+\.?[0-9]*[Ee][+\-]?[0-9]+$"

    large_number_pattern = r"^[0-9]{12,}$"

    return column.rlike(scientific_pattern) | column.rlike(large_number_pattern)


def convert_epoch_ms_to_timestamp(column: Column) -> Column:
    """Convert epoch milliseconds (including scientific notation) to timestamp.

    Handles values like:
    - "1750000000000" → 2025-05-25 17:46:40
    - "1.75E+12" → 2025-05-25 17:46:40

    Args:
    ----
        column: Spark Column containing epoch ms as string

    Returns:
    -------
        Column with timestamp values

    """
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for epoch conversion"
        raise ImportError(msg)

    epoch_seconds = column.cast("double") / 1000
    return F.from_unixtime(epoch_seconds).cast("timestamp")


def try_parse_flexible_timestamp(
    column: Column,
    primary_format: str,
    fallback_formats: list[str] | None = None,
) -> Column:
    """Try multiple timestamp formats, returning first successful parse.

    Used for columns where data may have partial components (e.g., date-only
    when expecting full timestamp). Time-only values return NULL.

    Uses try_to_timestamp for graceful handling of invalid formats.

    Args:
    ----
        column: Spark Column to parse
        primary_format: Primary UMF format to try first
        fallback_formats: Additional formats to try if primary fails

    Returns:
    -------
        Column with parsed timestamp, NULL if all formats fail

    """
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for flexible timestamp parsing"
        raise ImportError(msg)

    formats_to_try = [primary_format]
    if fallback_formats:
        formats_to_try.extend(fallback_formats)
    formats_to_try = [fmt for fmt in formats_to_try if fmt]

    result = F.lit(None).cast("timestamp")

    for fmt in reversed(formats_to_try):
        spark_format = convert_umf_format_to_spark(fmt)
        parsed = F.try_to_timestamp(column, F.lit(spark_format))

        result = F.coalesce(parsed, result)

    epoch_timestamp = convert_epoch_ms_to_timestamp(column)
    return F.when(is_epoch_milliseconds(column), epoch_timestamp).otherwise(result)


def cast_timestamp_with_epoch_fallback(
    column: Column,
    format: str | None = None,
) -> Column:
    """Cast to timestamp with automatic epoch millisecond detection and fallback.

    First checks if value looks like epoch ms (numeric or scientific notation).
    If so, converts from epoch. Otherwise, uses format-based parsing.

    Uses try_to_timestamp for graceful NULL handling of invalid values.

    Args:
    ----
        column: Spark Column to cast
        format: Optional UMF format string for non-epoch values

    Returns:
    -------
        Column with timestamp values

    """
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for timestamp casting"
        raise ImportError(msg)

    scientific_pattern = r"^[0-9]+\.?[0-9]*[Ee][+\-]?[0-9]+$"
    large_number_pattern = r"^[0-9]{12,}$"

    is_epoch = column.rlike(scientific_pattern) | column.rlike(large_number_pattern)

    epoch_seconds = column.cast("double") / 1000
    epoch_timestamp = F.from_unixtime(epoch_seconds).cast("timestamp")

    if format:
        spark_format = convert_umf_format_to_spark(format)
        format_timestamp = F.try_to_timestamp(column, F.lit(spark_format))
    else:
        format_timestamp = F.try_to_timestamp(column)

    return F.when(is_epoch, epoch_timestamp).otherwise(format_timestamp)


def cast_date_with_flexible_fallback(
    column: Column,
    format: str | None = None,
) -> Column:
    """Cast to date with automatic multi-format fallback.

    Tries the specified format first (if provided), then falls back to
    common date formats, then common timestamp formats (extracting date portion).
    Also detects and converts Excel serial dates (e.g., 45141 -> 2023-07-24).

    This provides robust date parsing for data sources that may have varying
    date or timestamp formats, including raw Excel exports with serial dates.

    The format parameter (if provided) specifies the EXPECTED format for
    validation purposes, but parsing will still try common alternatives
    to maximize successful conversion.

    Uses try_to_timestamp for graceful NULL handling of invalid values.

    Args:
    ----
        column: Spark Column to cast
        format: Optional UMF format string for primary parsing attempt.
                If provided, this format is tried first.

    Returns:
    -------
        Column with date values

    Examples:
    --------
        >>> # With specified format (tried first, then fallbacks)
        >>> cast_date_with_flexible_fallback(F.col("date_col"), format="YYYY-MM-DD")

        >>> # Without format (tries all common formats)
        >>> cast_date_with_flexible_fallback(F.col("date_col"))

        >>> # Also handles timestamp values by extracting date portion
        >>> cast_date_with_flexible_fallback(F.col("col_with_timestamp"))
        # "2025-01-15 14:30:00" -> 2025-01-15

        >>> # Handles Excel serial dates
        >>> cast_date_with_flexible_fallback(F.col("excel_date"))
        # "45141" -> 2023-07-24

    """
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for date casting"
        raise ImportError(msg)

    normalized_col = F.regexp_replace(F.trim(column), r"\s+", " ")

    is_excel = is_excel_serial_date(F.trim(column))
    excel_date = convert_excel_serial_to_date(F.trim(column))

    formats_to_try: list[str] = []
    if format:
        formats_to_try.append(format)
    for common_fmt in COMMON_DATE_FORMATS:
        if common_fmt not in formats_to_try:
            formats_to_try.append(common_fmt)
    for ts_fmt in COMMON_TIMESTAMP_FORMATS:
        if ts_fmt not in formats_to_try:
            formats_to_try.append(ts_fmt)

    result = F.lit(None).cast("date")

    for fmt in reversed(formats_to_try):
        spark_format = convert_umf_format_to_spark(fmt)
        parsed = F.try_to_timestamp(normalized_col, F.lit(spark_format)).cast("date")

        result = F.coalesce(parsed, result)

    return F.when(is_excel, excel_date).otherwise(result)


def cast_timestamp_with_flexible_fallback(
    column: Column,
    format: str | None = None,
) -> Column:
    """Cast to timestamp with automatic multi-format, epoch, and Excel serial fallback.

    Combines epoch millisecond detection, Excel serial date/time detection, and
    multi-format timestamp parsing. Detection priority:
    1. Epoch milliseconds (12+ digits or scientific notation like 1.75E+12)
    2. Excel serial dates with optional time (4-6 digit numbers like 45141.5)
    3. Format-based parsing (tries specified format, then common formats)

    Uses try_to_timestamp for graceful NULL handling of invalid values.

    Args:
    ----
        column: Spark Column to cast
        format: Optional UMF format string for primary parsing attempt.
                If provided, this format is tried first after special format detection.

    Returns:
    -------
        Column with timestamp values

    Examples:
    --------
        >>> # Handles epoch ms (1.75E+12), standard formats, and date-only
        >>> cast_timestamp_with_flexible_fallback(F.col("ts_col"), format="M/D/YYYY h:mm A")

        >>> # Handles Excel serial dates with time
        >>> cast_timestamp_with_flexible_fallback(F.col("excel_datetime"))
        # "45141.5" -> 2023-07-24 12:00:00 (noon)

    """
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for timestamp casting"
        raise ImportError(msg)

    normalized_col = F.regexp_replace(F.trim(column), r"\s+", " ")
    trimmed_col = F.trim(column)

    scientific_pattern = r"^[0-9]+\.?[0-9]*[Ee][+\-]?[0-9]+$"
    large_number_pattern = r"^[0-9]{12,}$"
    is_epoch = trimmed_col.rlike(scientific_pattern) | trimmed_col.rlike(
        large_number_pattern
    )

    epoch_seconds = trimmed_col.cast("double") / 1000
    epoch_timestamp = F.from_unixtime(epoch_seconds).cast("timestamp")

    excel_serial_pattern = r"^[0-9]{4,6}(\.[0-9]+)?$"
    is_excel = trimmed_col.rlike(excel_serial_pattern)
    excel_timestamp = convert_excel_serial_to_timestamp(trimmed_col)

    formats_to_try: list[str] = []
    if format:
        formats_to_try.append(format)
    for common_fmt in COMMON_TIMESTAMP_FORMATS:
        if common_fmt not in formats_to_try:
            formats_to_try.append(common_fmt)

    format_timestamp = F.lit(None).cast("timestamp")

    for fmt in reversed(formats_to_try):
        spark_format = convert_umf_format_to_spark(fmt)
        parsed = F.try_to_timestamp(normalized_col, F.lit(spark_format))

        format_timestamp = F.coalesce(parsed, format_timestamp)

    return F.when(is_epoch, epoch_timestamp).otherwise(
        F.when(is_excel, excel_timestamp).otherwise(format_timestamp)
    )
