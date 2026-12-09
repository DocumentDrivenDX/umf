# SPDX-License-Identifier: MIT OR Apache-2.0
"""Issue complete compiler-verified migrations for compiler-free administration."""
from __future__ import annotations

import importlib.metadata
import json
from collections.abc import Sequence

from umf_access.lifecycle.ledger import _verified_plan
from umf_access.lifecycle.prepared import _load
from umf_access.lifecycle.seeds import _compile_seeds


def prepare_table_migrations(plans: Sequence[dict[str, object]]) -> bytes:
    """Reverify every source plan and emit all SQL/seed programs at build time.

    Persist the payload digest in independent deployment custody. Applying this
    artifact still requires explicit plan approval and externally retained heads.
    """
    import hashlib

    if not 1 <= len(plans) <= 128:
        raise ValueError("a complete chain of one to 128 migrations is required")
    verified = [_verified_plan(plan) for plan in plans]
    payload = json.dumps({
        "version": "umf.prepared-table-migrations/1",
        "issuer": "umf-access-build",
        "buildVersion": importlib.metadata.version("umf-access-build"),
        "target": {"profile": "postgresql18", "major": 18},
        "plans": verified,
        "seedPrograms": [_compile_seeds(plan) for plan in verified],
    }, sort_keys=True, ensure_ascii=False, allow_nan=False, separators=(",", ":")).encode("utf-8")
    _load(payload, hashlib.sha256(payload).hexdigest())
    return payload


__all__ = ["prepare_table_migrations"]
