# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

import re

_IDENTIFIER = r'(?:[a-z_][a-z0-9_]*|"(?:[^"]|"")+")'
_NAME = re.compile(_IDENTIFIER + r'\.' + _IDENTIFIER + r'\(.*\)', re.DOTALL)
_FORBIDDEN = re.compile(r'[*%\x00-\x1f\x7f-\x9f]')


def valid_tolerated_names(names: object) -> bool:
    if not isinstance(names, (list, tuple)) or not 0 < len(names) <= 64:
        return False
    if any(type(name) is not str or len(name) > 512 or _FORBIDDEN.search(name)
           or _NAME.fullmatch(name) is None for name in names):
        return False
    return list(names) == sorted(set(names))


def valid_tolerated_extensions(names: object) -> bool:
    if not isinstance(names, (list, tuple)) or not 0 < len(names) <= 32:
        return False
    if any(type(name) is not str or not name or len(name.encode("utf-8", "replace")) > 63 or _FORBIDDEN.search(name)
           for name in names):
        return False
    return list(names) == sorted(set(names))


def valid_tolerated_grantees(names: object) -> bool:
    return valid_tolerated_extensions(names) and not any(
        name.lower() == "public" or name.lower().startswith("pg_") for name in names)  # type: ignore[attr-defined]
