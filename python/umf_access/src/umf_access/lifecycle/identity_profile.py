# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

import hashlib

PROFILE = "umf.signed-identity/0.1"
SETTING = "umf.identity"

TRANSACTION_MEMBERS = ("pid", "started", "vxid")
DEFAULT_LIFETIME_SECONDS = 60
MAX_LIFETIME_SECONDS = 300

MAX_VALUE_BYTES = 65536
MIN_KEY_BYTES = 32

MEMBERS = ("kind", "subject", "roles", "groups", "schema", *TRANSACTION_MEMBERS, "expires")


class SignedIdentityError(ValueError):
    pass


def key_pads(key: bytes) -> tuple[bytes, bytes]:
    if type(key) is not bytes or len(key) < MIN_KEY_BYTES:
        raise SignedIdentityError(f"the key must be at least {MIN_KEY_BYTES} bytes")
    block = (hashlib.sha256(key).digest() if len(key) > 64 else key).ljust(64, b"\0")
    return bytes(b ^ 0x36 for b in block), bytes(b ^ 0x5C for b in block)
