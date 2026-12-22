# SPDX-License-Identifier: MIT OR Apache-2.0
"""`umf.signed-identity/0.1` signer (CONTRACT-087, SD-034 slices 1 and 3).

The host states who a transaction is for and signs it. A PostgreSQL setting carries the
value; only the installation's verifying functions (`lifecycle.identity_functions`) decide
whether it identifies anyone. Nothing in the per-person session model uses this module.

The owner's answers that shape it (SD-034 section 12) each live in one place:

* question 1, tie the value to its transaction: `TRANSACTION_MEMBERS`, shared with the
  verifying functions;
* question 3, the signature primitive: `_signature` here and `_SIGNATURE_SQL` there;
* question 7, the lifetime: `DEFAULT_LIFETIME_SECONDS` and `MAX_LIFETIME_SECONDS`.
"""
from __future__ import annotations

import hashlib
import hmac
import json
import re
from collections.abc import Iterable
from dataclasses import dataclass, field
from decimal import ROUND_CEILING, Decimal, InvalidOperation
from typing import Any, Literal

PROFILE = "umf.signed-identity/0.1"
SETTING = "umf.identity"

# SD-034 question 1 (answered by the owner: tie the value to its transaction). The verifying functions
# render one check per member here and none when it is empty. The "reuse until expiry"
# alternative is not only an empty tuple: `body` and `expires_at` would also need an expiry
# base other than `started` (the host's clock), and the verifier's lifetime ceiling relies
# on `started`, so it would be dropped.
TRANSACTION_MEMBERS = ("pid", "started", "vxid")
# SD-034 question 7 (answered by the owner: 60 seconds by default, never above 300).
DEFAULT_LIFETIME_SECONDS = 60
MAX_LIFETIME_SECONDS = 300

MAX_SUBJECT_BYTES = 256
MAX_ROLES = 64
MAX_ROLE_BYTES = 63
MAX_GROUPS = 1024
MAX_GROUP_BYTES = 256
MAX_VALUE_BYTES = 65536
MIN_KEY_BYTES = 32

MEMBERS = ("kind", "subject", "roles", "groups", "schema", *TRANSACTION_MEMBERS, "expires")
_KEY_ID = re.compile(r"[a-z0-9_-]{1,32}")
_CONTROL = re.compile(r"[\x00-\x1f\x7f-\x9f]")
_PID = re.compile(r"[1-9][0-9]{0,9}")
_STARTED = re.compile(r"[0-9]{1,12}(\.[0-9]{1,6})?")
_VXID = re.compile(r"-?[0-9]{1,10}/[0-9]{1,20}")


class SignedIdentityError(ValueError):
    """The input cannot be signed without changing its meaning; nothing is shortened or dropped."""


@dataclass(frozen=True)
class IdentityStatement:
    """Who a transaction is for, as the host authenticated it. Never taken from a wire request."""

    kind: Literal["person", "batch"]
    subject: str
    roles: tuple[str, ...] = ()
    groups: tuple[str, ...] = ()


@dataclass(frozen=True)
class TransactionFacts:
    """The database's own answers, read inside the transaction (`identity_functions.FACTS_SQL`)."""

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
    """The kind, subject, roles and groups of a statement, checked as the signer checks them."""
    if not isinstance(statement, IdentityStatement) or statement.kind not in ("person", "batch"):
        raise SignedIdentityError("an explicit person or batch statement is required")
    roles = _names(statement.roles, "roles", MAX_ROLES, MAX_ROLE_BYTES)
    groups = _names(statement.groups, "groups", MAX_GROUPS, MAX_GROUP_BYTES)
    if statement.kind == "batch" and (roles or groups):
        raise SignedIdentityError("a batch statement has no roles or groups")
    return {"kind": statement.kind, "subject": _text(statement.subject, "subject", MAX_SUBJECT_BYTES),
            "roles": roles, "groups": groups}


def body(statement: IdentityStatement, schema: str, facts: TransactionFacts, expires: str) -> str:
    """RFC 8785 JSON of the signed members: an object of strings and arrays of strings only."""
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
    # For these ASCII member names and string-only values, sorted keys, no whitespace and
    # literal non-ASCII text are exactly RFC 8785; control characters were refused above.
    return json.dumps(members, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def expires_at(started: str, lifetime_seconds: int) -> str:
    """`started` plus the lifetime, rounded up to a whole second, from the database's clock."""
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
    # SD-034 question 3 (answered by the owner: HMAC-SHA-256, verifiable with PostgreSQL's built-in sha256).
    return hmac.new(key, data, hashlib.sha256).hexdigest()


def sign_identity(key_id: str, key: bytes, statement: IdentityStatement, *, schema: str,
                  facts: TransactionFacts, lifetime_seconds: int = DEFAULT_LIFETIME_SECONDS) -> str:
    """Return the `umf.identity` value `keyId.signature.body` for one transaction."""
    if type(key_id) is not str or not _KEY_ID.fullmatch(key_id):
        raise SignedIdentityError("the key name must match [a-z0-9_-]{1,32}")
    if type(key) is not bytes or len(key) < MIN_KEY_BYTES:
        raise SignedIdentityError(f"the key must be at least {MIN_KEY_BYTES} bytes")
    text = body(statement, schema, facts, expires_at(facts.started, lifetime_seconds))
    value = f"{key_id}.{_signature(key, message(key_id, text))}.{text}"
    if len(value.encode("utf-8")) > MAX_VALUE_BYTES:
        raise SignedIdentityError(f"the value exceeds {MAX_VALUE_BYTES} bytes")
    return value


def key_pads(key: bytes) -> tuple[bytes, bytes]:
    """The verification form stored in the key table: HMAC's inner and outer padded keys.

    It is as secret as the key. Keys longer than the SHA-256 block are hashed first, as HMAC does.
    """
    if type(key) is not bytes or len(key) < MIN_KEY_BYTES:
        raise SignedIdentityError(f"the key must be at least {MIN_KEY_BYTES} bytes")
    block = (hashlib.sha256(key).digest() if len(key) > 64 else key).ljust(64, b"\0")
    return bytes(b ^ 0x36 for b in block), bytes(b ^ 0x5C for b in block)


@dataclass(frozen=True)
class IdentitySigner:
    """The host's signing key under its name, and the lifetime it gives each value.

    A key change adds the new key to the key table, gives the host a signer with it, and
    then removes the old key (CONTRACT-087 Key).
    """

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
