# SPDX-License-Identifier: MIT OR Apache-2.0
"""Sessions on the `umf.signed-identity/0.1` profile: many people, one role (CONTRACT-087 Session).

`SharedRolePolicy` names the person role, the batch role and a signer, and has no list of
people. Each lease reads the transaction's facts in the statement that sets the role, signs the
host's statement for that transaction, has the database verify it before any operation, and
checks at the end that the role, the settings and the value are unchanged.

The lease is a generator of `(statement, parameters)` pairs that receives each statement's one
row, so the synchronous and asynchronous adapters run the same steps.
"""
from __future__ import annotations

import hashlib
import hmac
import json
from collections.abc import Generator
from dataclasses import dataclass
from typing import Any, Literal

from .session_policy import SETTING_NAMES, SessionError, _effective_settings, _identifier, _setting_values
from .signed_identity import (
    PROFILE,
    SETTING,
    IdentitySigner,
    IdentityStatement,
    SignedIdentityError,
    TransactionFacts,
    statement_members,
)

_SETTINGS = ",".join("pg_catalog.current_setting('" + name + "')" for name in SETTING_NAMES)
_SET = ",".join("pg_catalog.set_config('" + name + "',%s,true)" for name in SETTING_NAMES)
_IDENTITY = "pg_catalog.current_setting('" + SETTING + "',true)"
_ROLE = "current_user,session_user,r.rolsuper,r.rolbypassrls,"
_FROM_ROLE = " FROM pg_catalog.pg_roles AS r WHERE r.rolname=current_user"

PREVIOUS_SQL = "SELECT " + _SETTINGS + "," + _IDENTITY + ",pg_catalog.current_setting('transaction_read_only')"
END_SQL = "SELECT " + _ROLE + _SETTINGS + "," + _IDENTITY + _FROM_ROLE
RESTORE_SQL = "SELECT " + _SET + ",pg_catalog.set_config('" + SETTING + "',%s,true)"
SET_IDENTITY_SQL = "SELECT pg_catalog.set_config('" + SETTING + "',%s,true)"

Step = tuple[str, tuple[Any, ...]]


@dataclass(frozen=True)
class SharedRolePolicy:
    """One person role and one batch role for everybody, the host's logins and signer; no list of people.

    `host_login` and `batch_login` are the installation's `identityHostLogin` and
    `identityBatchLogin`. A lease compares the session user with them before it signs; the
    installed functions refuse a value used on any login other than the installed ones, so a
    policy naming other logins gets no access.
    """

    person_role: str
    batch_role: str
    schema: str
    signer: IdentitySigner
    host_login: str
    batch_login: str | None = None
    statement_timeout_ms: int = 30_000
    lock_timeout_ms: int = 5_000
    catalog_only: bool = False
    table_operation_module_profile: Literal[
        "weft.table-operation-module/0.1",
        "weft.table-operation-module/0.2",
    ] = "weft.table-operation-module/0.1"

    def __post_init__(self) -> None:
        if not (_identifier(self.person_role) and _identifier(self.batch_role)) or self.person_role == self.batch_role:
            raise ValueError("distinct person and batch roles are required")
        if not _identifier(self.schema) or self.schema.startswith("pg_") or "$umf$" in self.schema:
            raise ValueError("a non-system plugin schema is required")
        if not isinstance(self.signer, IdentitySigner):
            raise ValueError("an identity signer is required")
        if not _identifier(self.host_login) or (self.batch_login is not None and (
                not _identifier(self.batch_login) or self.batch_login == self.host_login)):
            raise ValueError("the host login, and a distinct batch login if any, are required")
        if type(self.catalog_only) is not bool:
            raise ValueError("catalog_only must be bool")
        if self.table_operation_module_profile not in ("weft.table-operation-module/0.1",
                                                       "weft.table-operation-module/0.2"):
            raise ValueError("unsupported table operation module profile")
        for value in (self.statement_timeout_ms, self.lock_timeout_ms):
            if type(value) is not int or not 1 <= value <= 300_000:
                raise ValueError("session timeouts must be 1..300000 milliseconds")

    def members(self, identity: IdentityStatement) -> dict[str, Any]:
        try:
            return statement_members(identity)
        except SignedIdentityError as error:
            raise SessionError("trusted signed identity required") from error

    def login(self, identity: IdentityStatement) -> str:
        """The login a lease for this identity must run on."""
        if self.members(identity)["kind"] == "batch" and self.batch_login is not None:
            return self.batch_login
        return self.host_login

    def role(self, identity: IdentityStatement) -> str:
        return self.person_role if self.members(identity)["kind"] == "person" else self.batch_role

    def settings(self, identity: IdentityStatement) -> dict[str, str]:
        return {
            "role": self.role(identity),
            "search_path": 'pg_catalog' if self.catalog_only else 'pg_catalog,"' + self.schema.replace('"', '""') + '"',
            "row_security": "on",
            "statement_timeout": str(self.statement_timeout_ms),
            "lock_timeout": str(self.lock_timeout_ms),
        }

    def cursor_secret(self, identity: IdentityStatement, secret: bytes) -> bytes:
        """Bind page tokens to the kind, subject, roles and groups, as the sorted arrays that are signed."""
        if type(secret) is not bytes or len(secret) < 32:
            raise ValueError("cursor root secret requires at least 256 bits")
        members = self.members(identity)
        scope = json.dumps([PROFILE, self.table_operation_module_profile, members["kind"], members["subject"],
                            members["roles"], members["groups"], self.settings(identity)], sort_keys=True)
        return hmac.new(secret, scope.encode(), hashlib.sha256).digest()


def _start_sql(read_only: bool) -> str:
    # Lazy: `lifecycle` imports `unified` through the signer.
    from ..lifecycle.identity_functions import FACTS_COLUMNS

    only = ",pg_catalog.set_config('transaction_read_only','on',true)" if read_only else ""
    return "SELECT " + _SET + only + ",SESSION_USER::pg_catalog.text," + FACTS_COLUMNS


def _check_sql(schema: str) -> str:
    quoted = '"' + schema.replace('"', '""') + '"'
    return ("SELECT " + quoted + ".umf_identity_session(%s)::pg_catalog.text," + _ROLE + _SETTINGS + ","
            + _IDENTITY + _FROM_ROLE)


@dataclass
class SharedLease:
    """What a shared lease set, so its end can be checked and a caller's transaction restored."""

    session_user: str
    effective: dict[str, str]
    value: str
    previous: tuple[Any, ...] | None


class TransactionIdentities:
    """One identity per transaction for one session object (CONTRACT-087 Session)."""

    def __init__(self) -> None:
        self._seen: dict[int, tuple[str, str, str]] = {}

    def claim(self, connection_key: int, facts: TransactionFacts, members: dict[str, Any]) -> None:
        stated = json.dumps(members, sort_keys=True)
        seen = self._seen.get(connection_key)
        if seen is not None and seen[:2] == (facts.pid, facts.vxid) and seen[2] != stated:
            raise SessionError("one transaction has one identity")
        self._seen[connection_key] = (facts.pid, facts.vxid, stated)

    def release(self, connection_key: int) -> None:
        self._seen.pop(connection_key, None)


def start(policy: SharedRolePolicy, identity: IdentityStatement, *, owned: bool, read_only: bool,
          set_read_only: bool, identities: TransactionIdentities,
          connection_key: int) -> Generator[Step, Any, SharedLease]:
    """Set the role and settings, sign for this transaction, and have the database verify it.

    `set_read_only` makes the transaction read-only in the same statement; an adapter that set a
    repeatable-read snapshot has already made it read-only.
    """
    members = policy.members(identity)
    settings = policy.settings(identity)
    previous = None
    if not owned:
        row = yield PREVIOUS_SQL, ()
        if read_only and row[-1] != "on":
            raise SessionError("caller transaction must already be read-only")
        previous = (*row[:len(SETTING_NAMES)], row[len(SETTING_NAMES)] or "")
    row = yield _start_sql(set_read_only), _setting_values(settings)
    if row[-4] != policy.login(identity):
        raise SessionError("effective role differs or bypasses native row security")
    facts = TransactionFacts(*row[-3:])
    if not owned:
        identities.claim(connection_key, facts, members)
    try:
        value = policy.signer.sign(identity, schema=policy.schema, facts=facts)
    except SignedIdentityError as error:
        raise SessionError("the signer refused this transaction") from error
    yield SET_IDENTITY_SQL, (value,)
    row = yield _check_sql(policy.schema), (members["kind"],)
    if json.loads(row[0]) != members or row[-1] != value:
        raise SessionError("the verified identity differs from the stated one")
    session_user, effective = _effective_settings(row[1:-1], settings["role"], policy.login(identity))
    return SharedLease(session_user, effective, value, previous)


def finish(policy: SharedRolePolicy, identity: IdentityStatement,
           lease: SharedLease) -> Generator[Step, Any, None]:
    """Require the role, settings and value unchanged; restore a caller's previous values."""
    row = yield END_SQL, ()
    _, observed = _effective_settings(row[:-1], policy.settings(identity)["role"], lease.session_user)
    if observed != lease.effective or row[-1] != lease.value:
        raise SessionError("session settings or identity changed during execution")
    if lease.previous is not None:
        yield RESTORE_SQL, lease.previous


def refused(error: BaseException) -> bool:
    """Whether a database error is the session function's refusal (SQLSTATE 28000)."""
    return getattr(error, "sqlstate", None) == "28000"
