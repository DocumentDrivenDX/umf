# SPDX-License-Identifier: MIT OR Apache-2.0

from __future__ import annotations

from collections.abc import Callable, Sequence
from typing import Any

from . import _rust

_PROFILE = "umf-r5-avro-fields/0.1.0"


def profile_version() -> str:
    return _rust._rust_core.avro_fields_profile_version()


def derive_fields(
    root: dict[str, Any],
    dependencies: Sequence[tuple[str, dict[str, Any]]] = (),
    *,
    max_work: int | None = None,
    meter: Callable[[int], object] | None = None,
    is_cancelled: Callable[[], bool] | None = None,
    now: Callable[[], int | None] | None = None,
    deadline_ms: int | None = None,
) -> list[dict[str, Any]]:
    if profile_version() != _PROFILE:
        raise RuntimeError("umf-core Avro fields capability profile mismatch")
    return _rust._rust_core.avro_fields_derive(
        root,
        dependencies,
        max_work=max_work,
        meter=meter,
        is_cancelled=is_cancelled,
        now=now,
        deadline_ms=deadline_ms,
    )
