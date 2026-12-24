"""Supported date and datetime formats for UMF specifications."""

from dataclasses import dataclass
from enum import Enum


class FormatType(Enum):
    DATE = "date"
    DATETIME = "datetime"
    TIME = "time"


@dataclass(frozen=True)
class DateFormat:
    umf_format: str
    strftime_format: str
    format_type: FormatType
    description: str


SUPPORTED_DATE_FORMATS: tuple[DateFormat, ...] = (
    DateFormat("YYYY-MM-DD", "%Y-%m-%d", FormatType.DATE, "ISO 8601 date"),
    DateFormat("YYYY/MM/DD", "%Y/%m/%d", FormatType.DATE, "ISO date with slashes"),
    DateFormat("MM/DD/YYYY", "%m/%d/%Y", FormatType.DATE, "US date with slashes"),
    DateFormat("MM-DD-YYYY", "%m-%d-%Y", FormatType.DATE, "US date with dashes"),
    DateFormat(
        "M/D/YYYY", "%-m/%-d/%Y", FormatType.DATE, "US date without zero padding"
    ),
    DateFormat(
        "M/d/YYYY",
        "%-m/%-d/%Y",
        FormatType.DATE,
        "US date without zero padding (mixed case)",
    ),
    DateFormat(
        "M/d/yyyy",
        "%-m/%-d/%Y",
        FormatType.DATE,
        "US date without zero padding (lowercase year)",
    ),
    DateFormat("YYYYMMDD", "%Y%m%d", FormatType.DATE, "Compact date"),
    DateFormat("MMDDYYYY", "%m%d%Y", FormatType.DATE, "Compact US date"),
    DateFormat(
        "YYYY-MM-DD HH:MM:SS",
        "%Y-%m-%d %H:%M:%S",
        FormatType.DATETIME,
        "ISO 8601 datetime",
    ),
    DateFormat(
        "YYYY-MM-DDTHH:MM:SS",
        "%Y-%m-%dT%H:%M:%S",
        FormatType.DATETIME,
        "ISO 8601 datetime with T separator",
    ),
    DateFormat(
        "YYYY-MM-DD HH:MM",
        "%Y-%m-%d %H:%M",
        FormatType.DATETIME,
        "ISO datetime without seconds",
    ),
    DateFormat(
        "MM/DD/YYYY HH:MM:SS",
        "%m/%d/%Y %H:%M:%S",
        FormatType.DATETIME,
        "US datetime 24-hour",
    ),
    DateFormat(
        "MM/DD/YYYY hh:mm:ss A",
        "%m/%d/%Y %I:%M:%S %p",
        FormatType.DATETIME,
        "US datetime 12-hour with AM/PM",
    ),
    DateFormat(
        "M/D/YYYY h:mm A",
        "%-m/%-d/%Y %-I:%M %p",
        FormatType.DATETIME,
        "US datetime 12-hour no padding with AM/PM",
    ),
    DateFormat(
        "M/d/YYYY h:mm A",
        "%-m/%-d/%Y %-I:%M %p",
        FormatType.DATETIME,
        "US datetime 12-hour no padding with AM/PM (mixed case)",
    ),
    DateFormat(
        "M/d/yyyy h:mm a",
        "%-m/%-d/%Y %-I:%M %p",
        FormatType.DATETIME,
        "US datetime 12-hour no padding with am/pm (lowercase)",
    ),
    DateFormat(
        "M/d/yyyy, h:mm a",
        "%-m/%-d/%Y, %-I:%M %p",
        FormatType.DATETIME,
        "US datetime with comma separator",
    ),
    DateFormat(
        "MM/dd/yyyy h:mma",
        "%m/%d/%Y %-I:%M%p",
        FormatType.DATETIME,
        "US datetime 12-hour with attached am/pm",
    ),
    DateFormat(
        "MM/dd/yyyy h:mmA",
        "%m/%d/%Y %-I:%M%p",
        FormatType.DATETIME,
        "US datetime 12-hour with attached AM/PM",
    ),
    DateFormat(
        "MM/DD/YYYY hh:mm A",
        "%m/%d/%Y %I:%M %p",
        FormatType.DATETIME,
        "US datetime 12-hour uppercase with AM/PM",
    ),
    DateFormat(
        "M/D/YYYY, h:mm A",
        "%-m/%-d/%Y, %-I:%M %p",
        FormatType.DATETIME,
        "US datetime with comma separator and AM/PM",
    ),
    DateFormat(
        "M/D/YYYY h:mm:ss A",
        "%-m/%-d/%Y %-I:%M:%S %p",
        FormatType.DATETIME,
        "US datetime 12-hour no padding with seconds and AM/PM",
    ),
    DateFormat(
        "YYYY-MM-DD HH:mm:ss",
        "%Y-%m-%d %H:%M:%S",
        FormatType.DATETIME,
        "ISO 8601 datetime with lowercase minutes/seconds",
    ),
    DateFormat(
        "YYYY-MM-DD HH:MM:SS.SSSSSS",
        "%Y-%m-%d %H:%M:%S.%f",
        FormatType.DATETIME,
        "ISO 8601 datetime with microseconds",
    ),
    DateFormat(
        "YYYY-MM-DD HH:MM:SS.SSS",
        "%Y-%m-%d %H:%M:%S.%f",
        FormatType.DATETIME,
        "ISO 8601 datetime with milliseconds",
    ),
    DateFormat("HH:MM:SS", "%H:%M:%S", FormatType.TIME, "24-hour time with seconds"),
    DateFormat("HH:MM", "%H:%M", FormatType.TIME, "24-hour time without seconds"),
    DateFormat("hh:mm:ss A", "%I:%M:%S %p", FormatType.TIME, "12-hour time with AM/PM"),
    DateFormat("hh:mm A", "%I:%M %p", FormatType.TIME, "12-hour time with AM/PM"),
    DateFormat(
        "h:mm a", "%-I:%M %p", FormatType.TIME, "12-hour time no padding with am/pm"
    ),
)

_FORMAT_BY_UMF: dict[str, DateFormat] = {
    fmt.umf_format: fmt for fmt in SUPPORTED_DATE_FORMATS
}

_FORMAT_BY_UMF_NORMALIZED: dict[str, DateFormat] = {}
for fmt in SUPPORTED_DATE_FORMATS:
    _FORMAT_BY_UMF_NORMALIZED[fmt.umf_format] = fmt


def get_supported_umf_formats() -> list[str]:
    """Get list of all supported UMF format strings."""
    return list(_FORMAT_BY_UMF.keys())


def is_supported_format(umf_format: str | None) -> bool:
    """Check if a UMF format string is supported."""
    if not umf_format:
        return False
    return umf_format in _FORMAT_BY_UMF


def get_strftime_format(umf_format: str) -> str | None:
    """Get the Python strftime format for a UMF format string."""
    fmt = _FORMAT_BY_UMF.get(umf_format)
    return fmt.strftime_format if fmt else None


def get_format_type(umf_format: str) -> FormatType | None:
    """Get the format type (date, datetime, or time) for a UMF format string."""
    fmt = _FORMAT_BY_UMF.get(umf_format)
    return fmt.format_type if fmt else None


def validate_format_for_data_type(umf_format: str, data_type: str) -> str | None:
    """Validate that a format is appropriate for the given data type."""
    if not umf_format:
        return None

    fmt = _FORMAT_BY_UMF.get(umf_format)
    if fmt is None:
        supported = get_supported_umf_formats()
        return (
            f"Unsupported date/datetime format: '{umf_format}'. "
            f"Supported formats: {', '.join(sorted(supported))}"
        )

    data_type_lower = data_type.lower() if data_type else ""

    if "date" in data_type_lower and "time" not in data_type_lower:
        if fmt.format_type != FormatType.DATE:
            return (
                f"Format '{umf_format}' is a {fmt.format_type.value} format, "
                f"but column data_type is {data_type}. Use a date format instead."
            )
    elif "timestamp" in data_type_lower or (
        "date" in data_type_lower and "time" in data_type_lower
    ):
        if fmt.format_type not in (FormatType.DATE, FormatType.DATETIME):
            return (
                f"Format '{umf_format}' is a {fmt.format_type.value} format, "
                f"but column data_type is {data_type}. Use a date or datetime format instead."
            )

    return None


def suggest_format_for_example(example: str) -> str | None:
    """Suggest a format based on an example value."""
    from datetime import datetime

    if not example:
        return None

    for fmt in SUPPORTED_DATE_FORMATS:
        try:
            datetime.strptime(example, fmt.strftime_format)
            return fmt.umf_format
        except ValueError:
            continue

    return None
