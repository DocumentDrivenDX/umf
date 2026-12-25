"""Format conversion utilities for UMF metadata."""

from __future__ import annotations

import re


def convert_umf_format_to_strftime(umf_format: str) -> str:
    """Convert a UMF date format string to Python strftime format.

    >>> convert_umf_format_to_strftime("YYYY-MM-DD")
    '%Y-%m-%d'
    >>> convert_umf_format_to_strftime("YYYY-MM-DD HH:MM:SS")
    '%Y-%m-%d %H:%M:%S'
    >>> convert_umf_format_to_strftime("MM/DD/YYYY")
    '%m/%d/%Y'
    >>> convert_umf_format_to_strftime("DD/MM/YYYY")
    '%d/%m/%Y'
    >>> convert_umf_format_to_strftime("M/D/YYYY")
    '%-m/%-d/%Y'
    """
    result = umf_format
    result = result.replace("YYYY", "%Y")
    result = result.replace("YY", "%y")
    result = result.replace("DD", "%d")
    result = result.replace("HH", "%H")
    result = result.replace("SS", "%S")
    result = re.sub(r"%H:MM", "%H:%M", result)
    result = result.replace("MM", "%m")
    result = re.sub(r"(?<!%)(?<![A-Za-z])D(?![A-Za-z])", "%-d", result)
    return re.sub(r"(?<!%)(?<![A-Za-z])M(?![A-Za-z])", "%-m", result)
