# SPDX-License-Identifier: MIT OR Apache-2.0
"""What the `umf.signed-identity/0.1` signer and the verifying functions share (CONTRACT-087).

Standard library only, so the prepared migration runtime can install and check the profile
without the signer's package.
"""
from __future__ import annotations

import hashlib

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

MAX_VALUE_BYTES = 65536
MIN_KEY_BYTES = 32

MEMBERS = ("kind", "subject", "roles", "groups", "schema", *TRANSACTION_MEMBERS, "expires")


class SignedIdentityError(ValueError):
    """The input cannot be signed without changing its meaning; nothing is shortened or dropped."""


def key_pads(key: bytes) -> tuple[bytes, bytes]:
    """The verification form stored in the key table: HMAC's inner and outer padded keys.

    It is as secret as the key. Keys longer than the SHA-256 block are hashed first, as HMAC does.
    """
    if type(key) is not bytes or len(key) < MIN_KEY_BYTES:
        raise SignedIdentityError(f"the key must be at least {MIN_KEY_BYTES} bytes")
    block = (hashlib.sha256(key).digest() if len(key) > 64 else key).ljust(64, b"\0")
    return bytes(b ^ 0x36 for b in block), bytes(b ^ 0x5C for b in block)
