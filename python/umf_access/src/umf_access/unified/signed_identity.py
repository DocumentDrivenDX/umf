# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

import hashlib
import hmac
import json
import re
from collections.abc import Iterable
from dataclasses import dataclass, field
from decimal import ROUND_CEILING, Decimal, InvalidOperation
from typing import Any, Literal

from ..lifecycle.identity_profile import (
    DEFAULT_LIFETIME_SECONDS,
    MAX_LIFETIME_SECONDS,
    MAX_VALUE_BYTES,
    MEMBERS,
    MIN_KEY_BYTES,
    PROFILE,
    SETTING,
    TRANSACTION_MEMBERS,
    SignedIdentityError,
    key_pads,
)

MAX_SUBJECT_BYTES = 256
MAX_ROLES = 64
MAX_ROLE_BYTES = 63
MAX_GROUPS = 1024
MAX_GROUP_BYTES = 256

_KEY_ID = re.compile(r"[a-z0-9_-]{1,32}")
_CONTROL = re.compile(r"[\x00-\x1f\x7f-\x9f]")
_PID = re.compile(r"[1-9][0-9]{0,9}")
_STARTED = re.compile(r"[0-9]{1,12}(\.[0-9]{1,6})?")
_VXID = re.compile(r"-?[0-9]{1,10}/[0-9]{1,20}")


@dataclass(frozen=True)
class IdentityStatement:
    kind: Literal["person", "batch"]
    subject: str
    roles: tuple[str, ...] = ()
    groups: tuple[str, ...] = ()


@dataclass(frozen=True)
class TransactionFacts:
    pid: str
    started: str
    vxid: str


def _text(value: object, name: str, limit: int) -> str:
    if type(value) is not str or not value:
        raise SignedIdentityError(f"{name} must be nonempty text")
    try:
        size = len(value.encode("utf-8"))
    except UnicodeEncodeError:
        raise SignedIdentityError(f"{name} must be valid Unicode") from None
    if size > limit or _CONTROL.search(value):
        raise SignedIdentityError(f"{name} must be 1 to {limit} UTF-8 bytes without control characters")
    return value


def _names(values: Iterable[str], name: str, count: int, limit: int) -> list[str]:
    if isinstance(values, (str, bytes)):
        raise SignedIdentityError(f"{name} must be a collection of names")
    items = [_text(value, name, limit) for value in values]
    if len(items) > count:
        raise SignedIdentityError(f"at most {count} {name}")
    ordered = sorted(items, key=lambda item: item.encode("utf-8"))
    if len(set(ordered)) != len(ordered):
        raise SignedIdentityError(f"{name} repeat a name")
    return ordered


def statement_members(statement: IdentityStatement) -> dict[str, Any]:
    if not isinstance(statement, IdentityStatement) or statement.kind not in ("person", "batch"):
        raise SignedIdentityError("an explicit person or batch statement is required")
    roles = _names(statement.roles, "roles", MAX_ROLES, MAX_ROLE_BYTES)
    groups = _names(statement.groups, "groups", MAX_GROUPS, MAX_GROUP_BYTES)
    if statement.kind == "batch" and (roles or groups):
        raise SignedIdentityError("a batch statement has no roles or groups")
    return {"kind": statement.kind, "subject": _text(statement.subject, "subject", MAX_SUBJECT_BYTES),
            "roles": roles, "groups": groups}


def body(statement: IdentityStatement, schema: str, facts: TransactionFacts, expires: str) -> str:
    stated = statement_members(statement)
    if not isinstance(facts, TransactionFacts):
        raise SignedIdentityError("transaction facts from the database are required")
    for name, pattern in (("pid", _PID), ("started", _STARTED), ("vxid", _VXID)):
        if type(getattr(facts, name)) is not str or not pattern.fullmatch(getattr(facts, name)):
            raise SignedIdentityError(f"{name} is not a value the database returns")
    members = {
        **stated,
        "schema": _text(schema, "schema", 63),
        "pid": facts.pid,
        "started": facts.started,
        "vxid": facts.vxid,
        "expires": expires,
    }
    members = {name: members[name] for name in MEMBERS}
    return json.dumps(members, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def expires_at(started: str, lifetime_seconds: int) -> str:
    if type(lifetime_seconds) is not int or not 1 <= lifetime_seconds <= MAX_LIFETIME_SECONDS:
        raise SignedIdentityError(f"the lifetime must be 1 to {MAX_LIFETIME_SECONDS} seconds")
    try:
        start = Decimal(started)
    except (InvalidOperation, TypeError):
        raise SignedIdentityError("started is not a value the database returns") from None
    return str((start + lifetime_seconds).to_integral_value(rounding=ROUND_CEILING))


def message(key_id: str, text: str) -> bytes:
    return PROFILE.encode("ascii") + b"\n" + key_id.encode("ascii") + b"\n" + text.encode("utf-8")


def _signature(key: bytes, data: bytes) -> str:
    return hmac.new(key, data, hashlib.sha256).hexdigest()


def sign_identity(key_id: str, key: bytes, statement: IdentityStatement, *, schema: str,
                  facts: TransactionFacts, lifetime_seconds: int = DEFAULT_LIFETIME_SECONDS) -> str:
    if type(key_id) is not str or not _KEY_ID.fullmatch(key_id):
        raise SignedIdentityError("the key name must match [a-z0-9_-]{1,32}")
    if type(key) is not bytes or len(key) < MIN_KEY_BYTES:
        raise SignedIdentityError(f"the key must be at least {MIN_KEY_BYTES} bytes")
    text = body(statement, schema, facts, expires_at(facts.started, lifetime_seconds))
    value = f"{key_id}.{_signature(key, message(key_id, text))}.{text}"
    if len(value.encode("utf-8")) > MAX_VALUE_BYTES:
        raise SignedIdentityError(f"the value exceeds {MAX_VALUE_BYTES} bytes")
    return value


@dataclass(frozen=True)
class IdentitySigner:
    key_id: str
    key: bytes = field(repr=False)
    lifetime_seconds: int = DEFAULT_LIFETIME_SECONDS

    def __post_init__(self) -> None:
        if type(self.key_id) is not str or not _KEY_ID.fullmatch(self.key_id):
            raise SignedIdentityError("the key name must match [a-z0-9_-]{1,32}")
        if type(self.key) is not bytes or len(self.key) < MIN_KEY_BYTES:
            raise SignedIdentityError(f"the key must be at least {MIN_KEY_BYTES} bytes")
        if type(self.lifetime_seconds) is not int or not 1 <= self.lifetime_seconds <= MAX_LIFETIME_SECONDS:
            raise SignedIdentityError(f"the lifetime must be 1 to {MAX_LIFETIME_SECONDS} seconds")

    def __reduce__(self):
        raise TypeError("an identity signer holds a key and is not serialized")

    def sign(self, statement: IdentityStatement, *, schema: str, facts: TransactionFacts) -> str:
        return sign_identity(self.key_id, self.key, statement, schema=schema, facts=facts,
                             lifetime_seconds=self.lifetime_seconds)
