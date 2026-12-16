# SPDX-License-Identifier: MIT OR Apache-2.0
"""Compiler-free administration for prepared D1 installations and migrations."""

from __future__ import annotations

import hashlib
import json
import re
from collections.abc import Awaitable, Callable, Mapping, Sequence
from dataclasses import dataclass
from hmac import compare_digest

D1Rows = Sequence[Mapping[str, object]]
D1AdminBatch = Callable[[tuple[str, ...]], Awaitable[Sequence[D1Rows]]]
_MAX_ARTIFACT_BYTES = 256 * 1024


class D1InstallationError(ValueError):
    """Prepared artifact or installed D1 state did not match its trusted pin."""


@dataclass(frozen=True)
class _PreparedStatements:
    head: str
    guard: str
    statements: tuple[str, ...]


def _read_pinned(payload: bytes, expected_sha256: str) -> object:
    if (
        type(payload) is not bytes
        or not 0 < len(payload) <= _MAX_ARTIFACT_BYTES
        or not _is_digest(expected_sha256)
        or not compare_digest(hashlib.sha256(payload).hexdigest(), expected_sha256)
    ):
        raise D1InstallationError("D1 artifact differs from its trusted digest")
    try:
        return json.loads(payload)
    except (ValueError, RecursionError):
        raise D1InstallationError("invalid prepared D1 artifact") from None


def _admit(payload: bytes, expected_sha256: str) -> _PreparedStatements:
    data = _read_pinned(payload, expected_sha256)
    if (
        type(data) is not dict
        or set(data)
        != {
            "version",
            "module",
            "sourceSha256",
            "policy",
            "head",
            "guard",
            "schema",
            "tables",
            "joins",
        }
        or data["version"] != "umf.d1-read/1"
        or data["policy"] != "worker-owner/1"
        or not _is_digest(data["sourceSha256"])
        or not _is_digest(data["head"])
        or type(data["guard"]) is not str
        or not data["guard"]
        or type(data["schema"]) is not list
        or not 3 <= len(data["schema"]) <= 100
        or any(
            type(statement) is not str or not statement for statement in data["schema"]
        )
    ):
        raise D1InstallationError("unsupported prepared D1 artifact")
    return _PreparedStatements(data["head"], data["guard"], tuple(data["schema"]))


def _is_digest(value: object) -> bool:
    return type(value) is str and re.fullmatch(r"[0-9a-f]{64}", value) is not None


def _prove(results: Sequence[D1Rows], count: int, head: str) -> str:
    if len(results) != count or list(results[-1]) != [{"head": head}]:
        raise D1InstallationError(
            "D1 installed schema or head differs from its trusted artifact"
        )
    return head


async def install_prepared_d1(
    payload: bytes, *, expected_sha256: str, batch: D1AdminBatch
) -> str:
    """Apply initial DDL once using one dedicated, atomic D1 primary batch.

    The supplied batch must propagate all execution errors and return one row
    sequence for each statement. The installer sends no retries. Inspect using
    a fresh primary after an uncertain response before taking another action.
    """
    artifact = _admit(payload, expected_sha256)
    statements = (*artifact.statements, artifact.guard)
    return _prove(await batch(statements), len(statements), artifact.head)


async def inspect_prepared_d1(
    payload: bytes, *, expected_sha256: str, batch: D1AdminBatch
) -> str:
    """Prove the known initial head and schema on a fresh D1 primary."""
    artifact = _admit(payload, expected_sha256)
    return _prove(await batch((artifact.guard,)), 1, artifact.head)


def _admit_migration(
    payload: bytes, expected_sha256: str, expected_head: str
) -> _PreparedStatements:
    data = _read_pinned(payload, expected_sha256)
    if (
        type(data) is not dict
        or set(data)
        != {
            "version",
            "policy",
            "module",
            "previousSourceSha256",
            "sourceSha256",
            "previousHead",
            "head",
            "statements",
            "guard",
        }
        or data["version"] != "umf.d1-migration/1"
        or data["policy"] != "worker-owner/1"
        or not _is_digest(data["previousSourceSha256"])
        or not _is_digest(data["sourceSha256"])
        or not _is_digest(data["previousHead"])
        or not _is_digest(data["head"])
        or data["previousHead"] == data["head"]
        or type(data["guard"]) is not str
        or not 0 < len(data["guard"].encode("utf-8")) <= 100_000
        or type(data["statements"]) is not list
        or not 4 <= len(data["statements"]) <= 100
        or any(
            type(sql) is not str or not 0 < len(sql.encode("utf-8")) <= 100_000
            for sql in data["statements"]
        )
    ):
        raise D1InstallationError("unsupported prepared D1 migration")
    if not _is_digest(expected_head) or not compare_digest(
        data["previousHead"], expected_head
    ):
        raise D1InstallationError(
            "D1 migration differs from its trusted predecessor head"
        )
    return _PreparedStatements(data["head"], data["guard"], tuple(data["statements"]))


async def apply_prepared_d1_migration(
    payload: bytes, *, expected_sha256: str, expected_head: str, batch: D1AdminBatch
) -> str:
    """Apply a trusted forward migration in one dedicated, atomic primary batch.

    The independently retained predecessor head must match the live state
    inside the batch. After an uncertain response, inspect the expected
    successor or predecessor on the primary before taking another action.
    """
    artifact = _admit_migration(payload, expected_sha256, expected_head)
    statements = (*artifact.statements, artifact.guard)
    return _prove(await batch(statements), len(statements), artifact.head)
