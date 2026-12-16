# SPDX-License-Identifier: MIT OR Apache-2.0
"""Shape of the `toleratedFunctions`, `toleratedGrantees` and `toleratedExtensions` lists for the Python checks (CONTRACT-081).

The generated-access executor has no dependency on this package, so it carries
a byte-identical copy of this file; a test keeps the two equal. The rules are
those of the compiler and of `deployment.schema.json`.
"""
from __future__ import annotations

import re

_IDENTIFIER = r'(?:[a-z_][a-z0-9_]*|"(?:[^"]|"")+")'
_NAME = re.compile(_IDENTIFIER + r'\.' + _IDENTIFIER + r'\(.*\)', re.DOTALL)
_FORBIDDEN = re.compile(r'[*%\x00-\x1f\x7f-\x9f]')


def valid_tolerated_names(names: object) -> bool:
    """True for 1 to 64 strictly ascending `schema.function(argument types)` names."""
    if not isinstance(names, (list, tuple)) or not 0 < len(names) <= 64:
        return False
    if any(type(name) is not str or len(name) > 512 or _FORBIDDEN.search(name)
           or _NAME.fullmatch(name) is None for name in names):
        return False
    return list(names) == sorted(set(names))


def valid_tolerated_extensions(names: object) -> bool:
    """True for 1 to 32 strictly ascending exact names of at most 63 UTF-8 bytes."""
    if not isinstance(names, (list, tuple)) or not 0 < len(names) <= 32:
        return False
    if any(type(name) is not str or not name or len(name.encode("utf-8", "replace")) > 63 or _FORBIDDEN.search(name)
           for name in names):
        return False
    return list(names) == sorted(set(names))


def valid_tolerated_grantees(names: object) -> bool:
    """The same shape for role names; never PUBLIC or a pg_ role."""
    return valid_tolerated_extensions(names) and not any(
        name.lower() == "public" or name.lower().startswith("pg_") for name in names)  # type: ignore[attr-defined]
