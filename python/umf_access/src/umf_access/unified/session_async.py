# SPDX-License-Identifier: MIT OR Apache-2.0
"""Psycopg 3 async leases with cancellation-safe transaction and pool cleanup."""

from __future__ import annotations

import asyncio
import os
import sys
from collections.abc import AsyncIterator, Awaitable, Callable
from contextlib import AbstractAsyncContextManager, asynccontextmanager
from typing import Any, Literal

from .session_policy import (
    GET_SETTING,
    GET_SETTINGS,
    ROLE_SETTINGS_CHECK,
    SET_SETTINGS,
    SETTING_NAMES,
    SessionError,
    SessionIdentity,
    SessionPolicy,
    _effective_settings,
    _setting_values,
    _tuple_row,
)
from .shared_session import SharedRolePolicy, TransactionIdentities, finish, refused, start


async def _drive(cursor, steps):
    """Run a shared lease's steps; the session function's refusal becomes a session error."""
    try:
        step = next(steps)
        while True:
            try:
                await cursor.execute(*step)
            except Exception as error:
                if refused(error):
                    raise SessionError("signed identity refused") from error
                raise
            step = steps.send(await cursor.fetchone())
    except StopIteration as done:
        return done.value


async def _finish(operation: Awaitable[None]) -> None:
    """Finish cleanup before cancellation reaches the pool or caller."""
    task = asyncio.create_task(operation)
    cancellation = None
    while True:
        try:
            await asyncio.shield(task)
            break
        except asyncio.CancelledError as error:
            if task.done():
                # Cleanup itself being cancelled is a failure, not successful cleanup.
                task.result()
                cancellation = error
                break
            cancellation = error
    if cancellation is not None:
        raise cancellation


class AsyncSession:
    """Per-call factory counterpart to SyncSession; no global pool or event loop."""

    def __init__(
        self,
        factory: Callable[[Any], AbstractAsyncContextManager[Any]],
        policy: SessionPolicy | SharedRolePolicy,
        *,
        transaction_owner: Literal["adapter", "caller"] = "adapter",
    ):
        if transaction_owner not in ("adapter", "caller"):
            raise ValueError("transaction_owner must be adapter or caller")
        self.transaction_owner = transaction_owner
        self.factory = factory
        self.policy = policy
        self._pid = os.getpid()
        self._active: set[int] = set()
        self._identities = TransactionIdentities()

    def _prepare_connection(self, connection):
        return connection

    def _control_cursor(self, connection):
        return connection.cursor(row_factory=_tuple_row)

    def control_cursor(self, native):
        """Async control cursor on the current lease, without creating a pool."""
        return self._control_cursor(self._prepare_connection(native))

    @asynccontextmanager
    async def open(
        self,
        identity: Any,
        *,
        read_only: bool = True,
        _isolation: Literal["read committed", "repeatable read"] = "read committed",
    ) -> AsyncIterator[Any]:
        if os.getpid() != self._pid:
            raise SessionError(
                "create session factories and pools after process creation"
            )
        if type(read_only) is not bool:
            raise ValueError("read_only must be bool")
        if _isolation not in ("read committed", "repeatable read"):
            raise ValueError("unsupported transaction isolation")
        if _isolation == "repeatable read" and (
            not read_only or self.transaction_owner != "adapter"
        ):
            raise SessionError(
                "repeatable-read snapshot requires an adapter-owned read-only lease"
            )
        settings = self.policy.settings(identity)
        lease = self.factory(identity)
        connection = await lease.__aenter__()
        key = id(connection)
        transaction = None
        entered = False
        owned = False
        previous = {}
        shared = isinstance(self.policy, SharedRolePolicy)
        shared_lease = None
        failure = (None, None, None)
        registered = False
        try:
            if key in self._active:
                raise SessionError("connection already leased by this adapter")
            self._active.add(key)
            registered = True
            native = connection
            connection = self._prepare_connection(native)
            status = int(connection.info.transaction_status)
            if status not in (0, 2):
                raise SessionError(
                    "connection is not idle or in a healthy caller transaction"
                )
            owned = self.transaction_owner == "adapter"
            if status != (0 if owned else 2):
                raise SessionError(
                    "connection state differs from explicit transaction ownership"
                )
            transaction = connection.transaction()
            try:
                await transaction.__aenter__()
                entered = True
            except BaseException:
                await _finish(connection.close())
                raise
            async with self._control_cursor(connection) as cursor:
                if shared:
                    if _isolation == "repeatable read":
                        await cursor.execute(
                            "SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY"
                        )
                    shared_lease = await _drive(cursor, start(
                        self.policy, identity, owned=owned, read_only=read_only,
                        set_read_only=owned and read_only and _isolation != "repeatable read",
                        identities=self._identities, connection_key=key))
                elif owned:
                    if read_only:
                        if _isolation == "repeatable read":
                            await cursor.execute(
                                "SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY"
                            )
                        else:
                            await cursor.execute("SET TRANSACTION READ ONLY")
                elif read_only:
                    await cursor.execute(GET_SETTING, ("transaction_read_only",))
                    if await cursor.fetchone() != ("on",):
                        raise SessionError(
                            "caller transaction must already be read-only"
                        )
                if not shared:
                    if not owned:
                        await cursor.execute(GET_SETTINGS)
                        previous = dict(
                            zip(SETTING_NAMES, await cursor.fetchone(), strict=True)
                        )
                    await cursor.execute(SET_SETTINGS, _setting_values(settings))
                    await cursor.execute(ROLE_SETTINGS_CHECK)
                    session_user, effective = _effective_settings(
                        await cursor.fetchone(), settings["role"]
                    )
            yield native
        except BaseException:
            failure = sys.exc_info()
            raise
        finally:
            body_failed = failure[0] is not None

            async def cleanup() -> None:
                nonlocal failure
                try:
                    if entered:
                        if failure[0] is None:
                            try:
                                async with self._control_cursor(connection) as cursor:
                                    if shared:
                                        await _drive(cursor, finish(self.policy, identity, shared_lease))
                                    else:
                                        await cursor.execute(ROLE_SETTINGS_CHECK)
                                        _, observed = _effective_settings(
                                            await cursor.fetchone(),
                                            settings["role"],
                                            session_user,
                                        )
                                        if observed != effective:
                                            raise SessionError(
                                                "session settings changed during execution"
                                            )
                                        if not owned:
                                            await cursor.execute(
                                                SET_SETTINGS, _setting_values(previous)
                                            )
                            except BaseException:  # noqa: BLE001 -- cleanup must roll back even cancellation
                                failure = sys.exc_info()
                        try:
                            await transaction.__aexit__(*failure)
                        except BaseException:
                            failure = sys.exc_info()
                            await connection.close()
                            raise
                        if failure[0] is not None and not body_failed:
                            # A failure first detected during cleanup must reach the caller.
                            raise failure[1].with_traceback(failure[2])
                except BaseException:
                    failure = sys.exc_info()
                    raise
                finally:
                    try:
                        await lease.__aexit__(*failure)
                    except BaseException:
                        await connection.close()
                        raise
                    finally:
                        if registered:
                            self._active.remove(key)

            await _finish(cleanup())

    @asynccontextmanager
    async def _open_snapshot(self, identity: SessionIdentity) -> AsyncIterator[Any]:
        """Open an adapter-owned read-only repeatable-read lease.

        This is a private lifecycle seam for generated request contexts. It is
        deliberately unavailable to caller-owned transactions and leaves the
        ordinary ``open`` contract at read committed.
        """
        async with self.open(
            identity, read_only=True, _isolation="repeatable read"
        ) as native:
            yield native
