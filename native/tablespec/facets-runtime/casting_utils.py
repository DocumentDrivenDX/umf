"""Shared utilities for format-aware Spark type casting."""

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
    """Build a prioritized list of flexible formats for date/timestamp parsing."""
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

    >>> convert_umf_format_to_spark("MM/DD/YYYY")
    'MM/dd/yyyy'
    >>> convert_umf_format_to_spark("YYYY-MM-DD HH:MM:SS")
    'yyyy-MM-dd HH:mm:ss'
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
    """SQL for an EPOCH_MS-declared column, parity with the runtime epoch caster."""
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
    """SQL for an EXCEL_SERIAL-declared DATE column, parity with the runtime caster."""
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
    """Max fractional-second digits Spark accepts for *umf_format* (the ``S`` run)."""
    if not umf_format:
        return 6
    match = re.search(r"\.(S+)", umf_format)
    return len(match.group(1)) if match else 6


def _duckdb_padding_prefilter_regex(
    strftime_format: str, *, fractional_cap: int = 6
) -> str:
    """Build a structural regex mirroring Spark's zero-padding strictness."""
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

    >>> cast_column_sql("birth_date", "DATE", "MM/DD/YYYY")
    "cast(try_to_timestamp(birth_date, 'MM/dd/yyyy') as date)"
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
    """Cast a Spark column to target type with optional format support."""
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
    """Check if a string column contains Excel serial dates."""
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for Excel serial date detection"
        raise ImportError(msg)

    excel_serial_pattern = r"^[0-9]{4,6}$"

    return column.rlike(excel_serial_pattern)


def convert_excel_serial_to_date(column: Column) -> Column:
    """Convert Excel serial date to Spark date."""
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for Excel serial date conversion"
        raise ImportError(msg)

    excel_epoch = F.lit("1899-12-30").cast("date")
    return F.date_add(excel_epoch, column.cast("int"))


def convert_excel_serial_to_timestamp(column: Column) -> Column:
    """Convert Excel serial date/time to Spark timestamp."""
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
    """Check if a string column contains epoch milliseconds (including scientific notation)."""
    if not SPARK_AVAILABLE:
        msg = "PySpark is required for epoch detection"
        raise ImportError(msg)

    scientific_pattern = r"^[0-9]+\.?[0-9]*[Ee][+\-]?[0-9]+$"

    large_number_pattern = r"^[0-9]{12,}$"

    return column.rlike(scientific_pattern) | column.rlike(large_number_pattern)


def convert_epoch_ms_to_timestamp(column: Column) -> Column:
    """Convert epoch milliseconds (including scientific notation) to timestamp."""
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
    """Try multiple timestamp formats, returning first successful parse."""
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
    """Cast to timestamp with automatic epoch millisecond detection and fallback."""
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
    """Cast to date with automatic multi-format fallback."""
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
    """Cast to timestamp with automatic multi-format, epoch, and Excel serial fallback."""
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
