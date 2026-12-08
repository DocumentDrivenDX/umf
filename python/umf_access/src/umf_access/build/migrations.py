# SPDX-License-Identifier: MIT OR Apache-2.0
"""Build-time issuance of compiler-free PostgreSQL migration artifacts."""

import json
from collections.abc import Sequence

from umf_access._version import __version__
from umf_access.lifecycle.ledger import _authorize_new_effects, _verified_plan
from umf_access.lifecycle.prepared import (
    _MAX_BYTES,
    _MAX_PLANS,
    _TARGET,
    _VERSION,
    _require_prepared_effects,
    _validate_chain,
)


def prepare_table_migrations(plans: Sequence[dict[str, object]]) -> bytes:
    """Verify historical predecessors and compile-admit the selected final plan."""
    if not 1 <= len(plans) <= _MAX_PLANS:
        raise ValueError("migration plan count differs")
    verified = [_verified_plan(plan) for plan in plans]
    _validate_chain(verified)
    _require_prepared_effects(verified[-1])
    _authorize_new_effects(verified[-1])
    artifact = json.dumps({
        "version": _VERSION,
        "issuer": "umf-access-build",
        "buildVersion": __version__,
        "target": _TARGET,
        "plans": verified,
    }, ensure_ascii=False, separators=(",", ":"), sort_keys=True, allow_nan=False).encode()
    if len(artifact) > _MAX_BYTES:
        raise ValueError("migration artifact exceeds byte limit")
    return artifact


__all__ = ["prepare_table_migrations"]
