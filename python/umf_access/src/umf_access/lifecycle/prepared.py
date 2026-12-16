# SPDX-License-Identifier: MIT OR Apache-2.0
"""Apply independently approved PostgreSQL migration artifacts without a compiler."""

from __future__ import annotations

import hashlib
import json
import math
import re
from typing import Any

from .catalog import CatalogError
from .ledger import TOLERATED_CHANGE, _apply_table_migration, _inspect_table_history
from .tolerated_names import valid_tolerated_extensions, valid_tolerated_grantees, valid_tolerated_names
from .witness import _json_bytes

_VERSION = "umf.prepared-table-migrations/2"
_TARGET = {"profile": "postgresql18", "major": 18}
_MAX_BYTES = 32 * 1024 * 1024
_MAX_PLANS = 128
_TOLERATED_LISTS = {"toleratedFunctions": valid_tolerated_names, "toleratedGrantees": valid_tolerated_grantees,
                    "toleratedExtensions": valid_tolerated_extensions}


def _digest(value: object) -> bool:
    return type(value) is str and re.fullmatch(r"[0-9a-f]{64}", value) is not None


def _unique_object(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, item in pairs:
        if key in result:
            raise ValueError("duplicate migration artifact member")
        result[key] = item
    return result


def _nonfinite(_value: str) -> None:
    raise ValueError("nonfinite migration artifact number")


def _finite_float(value: str) -> float:
    number = float(value)
    if not math.isfinite(number):
        _nonfinite(value)
    return number


def _content_digest(value: object) -> str:
    """SHA-256 of the RFC8785 body. Matches the compiler for admitted JSON."""
    try:
        raw = _json_bytes(value)
    except CatalogError:
        raise ValueError("migration plan digest differs") from None
    return hashlib.sha256(raw).hexdigest()


def _changes_only_tolerated_lists(plan: dict[str, Any]) -> bool:
    """The compiler's rule for a 0.8 plan: one source, no effects, and the exact names added and removed per changed list.

    Every list must be valid, so they are ascending and so are the names added and removed.
    """
    if plan["previous"] is None or any(
            key in bundle["configuration"] and not valid(bundle["configuration"][key])
            for bundle in (plan["previous"], plan["next"]) for key, valid in _TOLERATED_LISTS.items()):
        return False

    def split(bundle: dict[str, Any]) -> tuple[dict[str, Any], dict[str, list[str]]]:
        rest = {key: item for key, item in bundle.items() if key not in ("configurationDigest", "bundleDigest")}
        configuration = dict(rest["configuration"])
        lists = {key: configuration.pop(key, []) for key in _TOLERATED_LISTS}
        return {**rest, "configuration": configuration}, lists

    (before, old), (after, new) = split(plan["previous"]), split(plan["next"])
    changes = {
        key: {"add": [name for name in new[key] if name not in old[key]],
              "remove": [name for name in old[key] if name not in new[key]]}
        for key in old if old[key] != new[key]
    }
    return before == after and changes != {} and plan["steps"] == [] and plan["options"] == {
        "version": "umf.table-migration-options/0.8", **changes}


def _validate_chain(plans: object) -> None:
    if type(plans) is not list or not 1 <= len(plans) <= _MAX_PLANS:
        raise ValueError("migration plan count differs")
    ids: set[str] = set()
    previous = None
    for plan in plans:
        if type(plan) is not dict or type(plan["id"]) is not str or type(plan.get("next")) is not dict:
            raise ValueError("migration plan shape differs")
        next_bundle = plan["next"]
        if (
            plan.get("version") not in ("umf.table-migration/0.1", TOLERATED_CHANGE)
            or plan["id"] in ids
            or not _digest(plan["digest"])
            or not _digest(plan["toBundleDigest"])
            or plan["toBundleDigest"] != next_bundle.get("bundleDigest")
            or plan["fromBundleDigest"] != (previous["toBundleDigest"] if previous else None)
            or plan["predecessor"] != ({"id": previous["id"], "digest": previous["digest"]} if previous else None)
            or plan["previous"] != (previous["next"] if previous else None)
            or (not _changes_only_tolerated_lists(plan) if plan["version"] == TOLERATED_CHANGE
                else previous is not None and next_bundle["configuration"] != previous["next"]["configuration"])
        ):
            raise ValueError("migration artifact chain differs")
        bundle_body = {key: item for key, item in next_bundle.items() if key != "bundleDigest"}
        plan_body = {key: item for key, item in plan.items() if key != "digest"}
        if (
            plan.get("canonicalization") != "RFC8785"
            or next_bundle.get("canonicalization") != "RFC8785"
            or _content_digest(bundle_body) != plan["toBundleDigest"]
            or _content_digest(plan_body) != plan["digest"]
        ):
            raise ValueError("migration plan digest differs")
        ids.add(plan["id"])
        previous = plan


def _require_prepared_effects(plan: dict[str, Any]) -> None:
    steps = plan.get("steps")
    if (
        plan.get("phases")
        or type(steps) is not list
        or plan.get("seedExecution") != "none"
        or any(
            type(step) is not dict
            or step.get("transaction") != "required"
            or step.get("kind") in (None, "backfill")
            or type(step.get("sql")) is not str
            or not step["sql"]
            for step in steps
        )
    ):
        raise CatalogError("prepared-migration-effects-unsupported")


def _load(payload: bytes, trusted_artifact_digest: str) -> tuple[dict[str, Any], ...]:
    if (
        type(payload) is not bytes or not 0 < len(payload) <= _MAX_BYTES
        or not _digest(trusted_artifact_digest)
        or hashlib.sha256(payload).hexdigest() != trusted_artifact_digest
    ):
        raise CatalogError("migration-artifact-refused")
    try:
        value = json.loads(
            payload, object_pairs_hook=_unique_object,
            parse_constant=_nonfinite, parse_float=_finite_float,
        )
        if type(value) is not dict:
            raise ValueError("migration artifact profile differs")
        fields = {"version", "issuer", "buildVersion", "target", "plans"}
        if (
            value.keys() != fields
            or value["version"] != _VERSION
            or value["issuer"] != "umf-access-build"
            or type(value["buildVersion"]) is not str or not value["buildVersion"]
            or value["target"] != _TARGET
        ):
            raise ValueError("migration artifact profile differs")
        plans = value["plans"]
        _validate_chain(plans)
        return tuple(plans)
    except (ValueError, TypeError, KeyError, RecursionError, OverflowError):
        raise CatalogError("migration-artifact-refused") from None


def describe_prepared_table_migration(
    payload: bytes, *, trusted_artifact_digest: str, approved_digest: str,
) -> dict[str, object]:
    """Return the approved target and predecessor without opening a database."""
    selected = _load(payload, trusted_artifact_digest)[-1]
    _require_prepared_effects(selected)
    if not _digest(approved_digest) or selected["digest"] != approved_digest:
        raise CatalogError("approval-digest-mismatch")
    return {
        "migrationId": selected["id"],
        "planDigest": selected["digest"],
        "fromBundleDigest": selected["fromBundleDigest"],
        "bundle": selected["next"],
    }


def apply_prepared_table_migration(
    connection: Any, payload: bytes, *, trusted_artifact_digest: str,
    approved_digest: str, expected_head: str | None, person_roles: tuple[str, ...],
    file_digest: str | None = None, expected_replay_head: str | None = None,
    statement_timeout_ms: int = 30_000, lock_timeout_ms: int = 5_000,
) -> dict[str, object]:
    """Apply the last plan in the approved chain inside the caller's transaction."""
    plans = _load(payload, trusted_artifact_digest)
    _require_prepared_effects(plans[-1])
    if expected_replay_head is not None and not _digest(expected_replay_head):
        raise CatalogError("ledger-head-mismatch")
    return _apply_table_migration(
        connection, plans[-1], approved_digest=approved_digest, expected_head=expected_head,
        person_roles=person_roles, trusted_plans=plans, file_digest=file_digest,
        expected_replay_head=expected_replay_head, statement_timeout_ms=statement_timeout_ms,
        lock_timeout_ms=lock_timeout_ms,
    )


def inspect_prepared_table_history(
    connection: Any, payload: bytes, *, trusted_artifact_digest: str,
    expected_head: str, person_roles: tuple[str, ...],
    statement_timeout_ms: int = 30_000, lock_timeout_ms: int = 5_000,
) -> dict[str, object]:
    """Verify an independently retained committed head on a fresh transaction."""
    if not _digest(expected_head):
        raise CatalogError("ledger-head-required")
    plans = _load(payload, trusted_artifact_digest)
    return _inspect_table_history(
        connection, plans[-1]["next"], expected_head=expected_head, person_roles=person_roles,
        trusted_plans=plans, statement_timeout_ms=statement_timeout_ms, lock_timeout_ms=lock_timeout_ms,
    )


__all__ = [
    "apply_prepared_table_migration",
    "describe_prepared_table_migration",
    "inspect_prepared_table_history",
]
