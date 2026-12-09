# SPDX-License-Identifier: MIT OR Apache-2.0
"""Digest-pinned administrative migrations issued by the explicit build tool."""
from __future__ import annotations

import hashlib
import json
import re
from typing import Any

from .catalog import CatalogError
from .ledger import _apply, _inspect
from .seeds import _validate_seeds

_VERSION = "umf.prepared-table-migrations/1"
_MAX_BYTES = 32 * 1024 * 1024
_TARGET = {"profile": "postgresql18", "major": 18}


def _unique_object(items: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in items:
        if key in result:
            raise ValueError("duplicate migration artifact member")
        result[key] = value
    return result


def _invalid_number(value: str) -> None:
    raise ValueError("nonfinite migration artifact number")


def _load(payload: bytes, trusted_artifact_digest: str) -> dict[str, Any]:
    if (type(payload) is not bytes or not payload or len(payload) > _MAX_BYTES
            or type(trusted_artifact_digest) is not str
            or not re.fullmatch("[a-f0-9]{64}", trusted_artifact_digest)
            or hashlib.sha256(payload).hexdigest() != trusted_artifact_digest):
        raise CatalogError("migration-artifact-refused")
    try:
        value = json.loads(payload, object_pairs_hook=_unique_object,
                           parse_constant=_invalid_number)
        if (type(value) is not dict
                or set(value) != {"version", "issuer", "buildVersion", "target", "plans", "seedPrograms"}
                or value["version"] != _VERSION
                or value["issuer"] != "umf-access-build"
                or type(value["buildVersion"]) is not str or not value["buildVersion"]
                or value["target"] != _TARGET
                or type(value["plans"]) is not list or not 1 <= len(value["plans"]) <= 128
                or type(value["seedPrograms"]) is not list
                or len(value["seedPrograms"]) != len(value["plans"])):
            raise ValueError("migration artifact shape differs")
        previous = None
        for plan, program in zip(value["plans"], value["seedPrograms"], strict=True):
            if (type(plan) is not dict or plan.get("version") != "umf.table-migration/0.1"
                    or type(plan.get("next")) is not dict
                    or plan["predecessor"] != (
                        {"id": previous["id"], "digest": previous["digest"]} if previous else None
                    )
                    or plan["fromBundleDigest"] != (previous["toBundleDigest"] if previous else None)
                    or plan["toBundleDigest"] != plan["next"]["bundleDigest"]
                    or (previous is not None and
                        plan["next"]["configuration"] != previous["next"]["configuration"])):
                raise ValueError("migration artifact chain differs")
            _validate_seeds(plan, program)
            previous = plan
        return value
    except (ValueError, TypeError, KeyError, RecursionError, OverflowError, UnicodeError):
        raise CatalogError("migration-artifact-refused") from None


def apply_prepared_table_migration(
    connection: Any, payload: bytes, *, trusted_artifact_digest: str,
    approved_digest: str, expected_head: str | None, person_roles: tuple[str, ...],
    expected_replay_head: str | None = None, statement_timeout_ms: int = 30_000,
    lock_timeout_ms: int = 5_000,
) -> dict[str, object]:
    """Apply the last issued plan, with a complete trusted predecessor chain.

    The caller owns the transaction, approval, committed-head custody and commit.
    Replaying a committed plan additionally requires its expected current head.
    The deployment digest must come from independent trusted artifact custody.
    """
    artifact = _load(payload, trusted_artifact_digest)
    return _apply(
        connection, artifact["plans"][-1], approved_digest=approved_digest,
        expected_head=expected_head, person_roles=person_roles,
        statement_timeout_ms=statement_timeout_ms, lock_timeout_ms=lock_timeout_ms,
        trusted_plans=tuple(artifact["plans"]), seed_program=artifact["seedPrograms"][-1],
        expected_replay_head=expected_replay_head,
    )


def inspect_prepared_table_history(
    connection: Any, payload: bytes, *, trusted_artifact_digest: str,
    expected_head: str, person_roles: tuple[str, ...],
    statement_timeout_ms: int = 30_000, lock_timeout_ms: int = 5_000,
) -> dict[str, object]:
    """Reprove a known committed or pending head on a fresh transaction."""
    if type(expected_head) is not str or not re.fullmatch("[a-f0-9]{64}", expected_head):
        raise CatalogError("ledger-head-required")
    artifact = _load(payload, trusted_artifact_digest)
    return _inspect(
        connection, artifact["plans"][-1]["next"], person_roles=person_roles,
        statement_timeout_ms=statement_timeout_ms, lock_timeout_ms=lock_timeout_ms,
        trusted_plans=tuple(artifact["plans"]), expected_head=expected_head,
    )


__all__ = ["apply_prepared_table_migration", "inspect_prepared_table_history"]
